//! A normal chat turn can propose a Goal change, never authorize one.
//! Bind the permission to the original user dispatch and give the review
//! and presentation layers a safe summary instead of the protocol.
use super::{changes, ticket};
use crate::db::{self, AppResult};
use crate::models::TaskRun;
use rusqlite::{params, Connection, OptionalExtension};

const IGNORED: &str = "没有生成有效的目标调整建议。";

pub(crate) fn eligible(text: &str) -> bool {
    !text.trim_start().starts_with('/')
        && ![
            "[引用消息 ",
            "[转发消息 ",
            "[转述消息 ",
            "[GOAL_CHANGE]",
            "!goal-change",
        ]
        .iter()
        .any(|s| text.contains(s))
        && !text.lines().any(|l| l.trim_start().starts_with('>'))
}

pub(crate) fn granted(c: &Connection, id: &str) -> AppResult<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='goal_change_grant')",
        [id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

// An automatic task can already be queued behind the administrator's
// message when a proposal is accepted for human review. Leave that task
// in place without occupying a worker or holding back unrelated work.
pub(crate) fn deferred(c: &Connection, group: &str) -> AppResult<Option<String>> {
    let id = c
        .query_row(
            "SELECT t.id FROM task_runs t WHERE t.group_id=?1 AND t.status='queued'
        AND EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='goal_auto') LIMIT 1",
            [group],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(id) = id {
        if let Some(attempt) = ticket::read(c, &id)? {
            if let Ok(g) = attempt.validate(c) {
                if changes::pending(c, &g)? {
                    return Ok(Some(id));
                }
            }
        }
    }
    Ok(None)
}

fn references(c: &Connection, id: &str, text: &str) -> AppResult<bool> {
    if text.contains("[GOAL_CHANGE]")
        || (text.contains("!goal-change")
            && (changes::control(text) || text.contains("requestId") || text.contains("goalId")))
    {
        return Ok(true);
    }
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='goal_change_grant' AND
       CASE WHEN json_valid(payload) THEN
         instr(?2,json_extract(payload,'$.requestId'))>0 OR
         EXISTS(SELECT 1 FROM json_each(payload,'$.candidates') AS g WHERE instr(?2,g.key)>0)
       ELSE 1 END)",
        params![id, text],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn publish(c: &Connection, run: &TaskRun, text: &str) -> AppResult<bool> {
    let control = changes::control(text);
    if !control && !references(c, &run.id, text)? {
        return Ok(false);
    }
    let visible = if control && granted(c, &run.id)? {
        changes::publish(c, run, text)?
    } else {
        None
    };
    let message = if let Some(body) = visible {
        db::insert_run_event(c, &run.id, "goal_change_published", "{}")?;
        format!("{body}\n到目标页确认。")
    } else {
        IGNORED.into()
    };
    // Keep the original user message intact. The proposal has its own
    // snapshot; a later quote/session may consume only this public receipt.
    c.execute("UPDATE messages SET content=?1 WHERE id=?2 AND group_id=?3 AND parent_run_id=?4 AND status='completed'",
        params![message,run.output_message_id,run.group_id,run.id]).map_err(|e|e.to_string())?;
    Ok(true)
}

pub(crate) fn public(c: &Connection, id: &str, text: &str) -> AppResult<Option<String>> {
    let grant = granted(c, id)?;
    if !grant && !text.contains("!goal-change") && !text.contains("[GOAL_CHANGE]") {
        return Ok(None);
    }
    let status = c
        .query_row("SELECT status FROM task_runs WHERE id=?1", [id], |r| {
            r.get::<_, String>(0)
        })
        .map_err(|e| e.to_string())?;
    if matches!(status.as_str(), "running" | "queued") {
        return Ok(Some("管理员正在处理消息。".into()));
    }
    if !references(c, id, text)? {
        return Ok(None);
    }
    Ok(Some(
        if grant && status == "awaiting_review" && changes::control(text) {
            changes::preview(text)
        } else {
            IGNORED.into()
        },
    ))
}

// A copied control on an ineligible turn cannot bind to an old request,
// even when the agent reproduces the wire format across several deltas.
pub(crate) fn fragment(text: &str) -> bool {
    ["!goal-change", "[GOAL_CHANGE]"].iter().any(|marker| {
        text.contains(marker)
            || text.lines().next_back().is_some_and(|s| {
                let tail = s.trim_start();
                tail.len() >= 2 && marker.starts_with(tail)
            })
    })
}
