use super::*;
use std::collections::BTreeSet;

pub(super) fn entries(c: &Connection, group: &str) -> AppResult<Vec<Record>> {
    let mut stmt=c.prepare("SELECT CASE WHEN e.kind='collab_sent' THEN e.payload
    WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.sessionId') END,r.id FROM task_runs r JOIN run_events e ON r.id=e.run_id
 WHERE r.group_id=?1 AND e.kind IN ('collab_sent','collab_request')
 ORDER BY e.rowid").map_err(|e|e.to_string())?;
    let mut records = Vec::new();
    let rows = stmt
        .query_map([group], |r| {
            Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (Some(id), source) = row.map_err(|e| e.to_string())? else {
            continue;
        };
        if let Some(r) = load(c, &id)? {
            if (r.grant.run == source && r.grant.source.group == group)
                || (r.target_run == source && r.target.group == group)
            {
                records.push(r);
            }
        }
    }
    Ok(records)
}

pub(crate) fn cards(c: &Connection, group: &str) -> AppResult<Vec<Card>> {
    let mut result = Vec::new();
    let mut stmt = c
        .prepare(
            "SELECT s.payload,r.output_message_id,e.payload FROM task_runs r
    JOIN run_events e ON e.run_id=r.id AND e.kind='collab_blocked'
    JOIN run_events s ON s.run_id=r.id AND s.kind='collab_sent'
    WHERE r.group_id=?1 AND r.status='completed' AND r.output_message_id IS NOT NULL",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([group], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (id, message_id, raw) = row.map_err(|e| e.to_string())?;
        if let Ok(q) = serde_json::from_str::<protocol::Request>(&raw) {
            result.push(Card {
                id,
                message_id,
                direction: "outgoing".into(),
                peer_name: "未授权目标".into(),
                scope: q.scope,
                question: q.question,
                summary: None,
                status: "unavailable".into(),
                wait_mode: q.wait,
                holding: false,
                priority: timing::normal(),
                attempt: timing::first(),
                depth: 1,
                next_retry_at: None,
                run_id: None,
                requester_member_id: None,
                decision_id: None,
            });
        }
    }
    for mut r in entries(c, group)? {
        let outgoing = group == r.grant.source.group;
        if !r.valid(c).unwrap_or(false) {
            r.status = "unavailable".into();
        }
        let manual = outgoing && r.status == "manual";
        result.push(Card {
            holding: r.holds_slot(c)?,
            id: r.id,
            message_id: if outgoing { r.output } else { r.question_id },
            direction: if outgoing { "outgoing" } else { "incoming" }.into(),
            peer_name: if outgoing {
                r.target.name
            } else {
                r.grant.source.name
            },
            scope: r.request.scope,
            question: r.request.question,
            summary: if r.status == "accepted" {
                r.summary
            } else {
                None
            },
            wait_mode: r.request.wait,
            priority: r.timing.priority.unwrap_or_else(timing::normal),
            attempt: r.timing.attempt,
            depth: r.route.depth,
            next_retry_at: if r.status == "retrying" {
                r.timing.next_retry_at
            } else {
                None
            },
            run_id: manual.then_some(r.grant.run),
            requester_member_id: if manual { r.grant.source.member } else { None },
            decision_id: if manual { r.timing.decision_id } else { None },
            status: r.status,
        });
    }
    Ok(result)
}

pub(crate) fn wakeups(c: &Connection, group: &str, web: bool) -> AppResult<Vec<String>> {
    let mut groups = BTreeSet::new();
    for r in entries(c, group)? {
        if r.grant.web != web {
            continue;
        }
        let parent = if r.target.group == group && r.status == "accepted" {
            r.parent_record(c)?
        } else {
            None
        };
        let (peer, id) = if let Some(p) = &parent {
            (&p.target.group, Some(&p.target_run))
        } else if r.grant.source.group == group {
            (&r.target.group, Some(&r.target_run))
        } else {
            (&r.grant.source.group, r.followup.as_ref())
        };
        let Some(id) = id else { continue };
        if !c.query_row("SELECT EXISTS(SELECT 1 FROM task_runs WHERE id=?1 AND group_id=?2 AND status='queued')",params![id,peer],|r|r.get::<_,bool>(0)).map_err(|e|e.to_string())?{continue;}
        groups.insert(peer.clone());
    }
    Ok(groups.into_iter().collect())
}
pub(super) fn refresh_prefix(group: &str, web: bool) -> String {
    format!("collab.refresh.{web}.{}.{group}.", group.len())
}
pub(crate) fn peers(c: &Connection, group: &str, web: bool) -> AppResult<Vec<String>> {
    let mut stmt = c
        .prepare("DELETE FROM app_settings WHERE instr(key,?1)=1 RETURNING value")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([refresh_prefix(group, web)], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let ids = rows
        .collect::<rusqlite::Result<BTreeSet<String>>>()
        .map_err(|e| e.to_string())?;
    Ok(ids.into_iter().collect())
}

pub(crate) fn review_text(c: &Connection, id: &str, text: &str) -> AppResult<Option<String>> {
    if let Some(record) = lifecycle::direct(c, id)? {
        if !record.valid(c).unwrap_or(false) {
            return Ok(Some("跨群协作已失效。".into()));
        }
        if record.target_run == id {
            return Ok(Some(match protocol::decision(text, &record.id) {
                Some(protocol::Decision::Share(body)) => format!("拟向请求群分享以下摘要\n{body}"),
                Some(protocol::Decision::Reject) => "管理员决定不共享。".into(),
                Some(protocol::Decision::Forward) if record.can_forward() => {
                    "拟向已获准的下一群转询相同问题。".into()
                }
                Some(protocol::Decision::Forward) => "不允许继续转询。".into(),
                Some(protocol::Decision::Busy) => "管理员暂时忙碌，暂不共享。".into(),
                Some(protocol::Decision::Schedule(p)) => {
                    format!("管理员申请调整协作顺序，优先级为 {p}。")
                }
                None => "管理员未给出合规的协作答复。".into(),
            }));
        }
    }
    Ok(None)
}

pub(crate) fn public(c: &Connection, id: &str, text: &str) -> AppResult<Option<String>> {
    if text.contains("!collab") && event(c, id, "collab_sent")?.is_some() {
        return Ok(Some("跨群协作请求已处理，请查看协作卡片。".into()));
    }
    if !isolated(c, id)? {
        return Ok(None);
    }
    let r = completion::run_by_id(c, id)?;
    if r.status == "awaiting_review" && r.review_status.as_deref() == Some("pending") {
        if let Some(visible) = review_text(c, id, text)? {
            return Ok(Some(visible));
        }
    }
    if event(c, id, "collab_result")?.is_some()
        && approved(c, &r)?
        && !super::control(text)
        && lifecycle::direct(c, id)?
            .is_some_and(|r| r.status == "accepted" && r.valid(c).unwrap_or(false))
    {
        return Ok(Some(super::super::handoff::visible_text(text)));
    }
    Ok(Some("跨群协作处理状态请查看协作卡片。".into()))
}
