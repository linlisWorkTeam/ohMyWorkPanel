//! Personal inbox. Build entries from current access and trusted receipts.
//! The only persisted UI state is a bounded set of opaque read markers.
use crate::{
    db::{self, AppResult},
    groups::personal_runs,
};
use rusqlite::{params, Transaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[cfg(any(test, all(feature = "gui", any(windows, target_os = "linux"))))]
pub(crate) mod desktop;
mod goals;
mod questions;
mod versions;

const MAX_ITEMS: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    ids: Vec<String>,
}

impl Mark {
    pub(crate) fn valid(&self) -> bool {
        self.ids.len() <= MAX_ITEMS
            && self
                .ids
                .iter()
                .all(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    id: String,
    kind: String,
    group_id: String,
    group_name: String,
    run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    object_id: Option<String>,
    message_id: Option<String>,
    created_at: i64,
    read: bool,
}

fn slot(user: Option<&str>) -> String {
    let owner = user
        .map(|v| format!("web:{v}"))
        .unwrap_or_else(|| "desktop".into());
    format!(
        "notifications:read:v1:{:x}",
        Sha256::digest(owner.as_bytes())
    )
}

pub(crate) fn forget(tx: &Transaction<'_>, user: &str) -> AppResult<()> {
    tx.execute("DELETE FROM app_settings WHERE key=?1", [slot(Some(user))])
        .map_err(|e| e.to_string())?;
    if db::get_setting_str(tx, &slot(Some(user)))?.is_some() {
        return Err("无法清理通知状态。".into());
    }
    Ok(())
}

fn marker(key: &str, kind: &str, group: &str, target: &str, event: &str) -> String {
    let bytes = serde_json::json!([key, kind, group, target, event]).to_string();
    format!("{:x}", Sha256::digest(bytes.as_bytes()))
}

pub(crate) fn feed(
    tx: &Transaction<'_>,
    user: Option<&str>,
    mark: Option<Mark>,
) -> AppResult<Vec<Item>> {
    let key = slot(user);
    let mut items = tasks(tx, user, &key)?;
    items.extend(mentions(tx, user, &key)?);
    items.extend(reviews(tx, user, &key)?);
    items.extend(goals::list(tx, user, &key)?);
    items.extend(questions::list(tx, user, &key)?);
    items.extend(versions::list(tx, user, &key)?);
    items.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    items.truncate(MAX_ITEMS);
    let mut read: BTreeSet<String> = db::get_setting_str(tx, &key)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if let Some(mark) = mark {
        if !mark.valid() {
            return Err("请重新打开通知中心。".into());
        }
        let visible: BTreeSet<_> = items.iter().map(|i| i.id.as_str()).collect();
        read.retain(|id| visible.contains(id.as_str()));
        read.extend(
            mark.ids
                .into_iter()
                .filter(|id| visible.contains(id.as_str())),
        );
        let value = serde_json::to_string(&read).map_err(|e| e.to_string())?;
        db::set_setting_str(tx, &key, &value)?;
        if db::get_setting_str(tx, &key)?.as_deref() != Some(&value) {
            return Err("已读状态保存失败。".into());
        }
    }
    for item in &mut items {
        item.read = read.contains(&item.id);
    }
    Ok(items)
}

// The desktop can represent an unlinked local seat. Follow only a local
// dispatch with matching message, member, group and agent. Replayed attempts
// must retain the original request; independent Web dispatches stay separate.
fn desktop_ids(tx: &Transaction<'_>) -> rusqlite::Result<Vec<String>> {
    let mut stmt=tx.prepare(
        "WITH RECURSIVE local(id) AS (
          SELECT t.id FROM task_runs t
          JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
          JOIN members u ON u.id=m.sender_member_id AND u.group_id=t.group_id
          JOIN run_events e ON e.run_id=t.id AND e.kind='monitor_desktop'
          WHERE u.kind='user' AND u.is_active=1 AND u.roster_hidden=0 AND m.status='completed'
            AND t.parent_run_id IS NULL AND t.depth=0 AND m.parent_run_id IS NULL
            AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='personal_dispatch')
            AND CASE WHEN json_valid(e.payload) THEN
              json_extract(e.payload,'$.run')=t.id AND json_extract(e.payload,'$.root')=m.id
              AND json_extract(e.payload,'$.group')=t.group_id AND json_extract(e.payload,'$.sender')=u.id
              AND json_extract(e.payload,'$.agent')=t.agent_member_id END
          UNION
          SELECT t.id FROM local l JOIN task_runs p ON p.id=l.id
          JOIN task_runs t ON t.group_id=p.group_id AND t.rowid>p.rowid
          JOIN run_events e ON e.run_id=t.id AND e.kind='retry_of'
          WHERE t.root_message_id=p.root_message_id AND t.parent_run_id IS p.parent_run_id AND t.depth=p.depth
            AND CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.runId')=p.id END
        ) SELECT id FROM local")?;
    let ids = stmt.query_map([], |r| r.get(0))?.collect();
    ids
}

fn tasks(tx: &Transaction<'_>, user: Option<&str>, key: &str) -> AppResult<Vec<Item>> {
    let ids = match user {
        Some(user) => personal_runs::owned(tx, user)?,
        None => desktop_ids(tx).map_err(|e| e.to_string())?,
    };
    let ids = serde_json::to_string(&ids).map_err(|e| e.to_string())?;
    let mut stmt=tx.prepare(
        "SELECT t.id,t.group_id,g.name,t.status,COALESCE(t.completed_at,t.created_at),
            w.id,w.created_at,
            CASE WHEN t.status='failed' AND a.kind='agent' THEN EXISTS(
                SELECT 1 FROM run_events e JOIN messages m ON m.id=t.output_message_id
                  AND m.group_id=t.group_id AND m.parent_run_id=t.id AND m.sender_member_id=t.agent_member_id
                WHERE e.run_id=t.id AND e.kind='cli_login_expired'
                  AND CASE WHEN json_valid(e.payload) THEN
                    json_extract(e.payload,'$.groupId')=t.group_id
                    AND json_extract(e.payload,'$.agentMemberId')=t.agent_member_id
                    AND json_extract(e.payload,'$.outputMessageId')=m.id
                  ELSE 0 END
            ) ELSE 0 END
         FROM json_each(?1) j JOIN task_runs t ON t.id=j.value
         JOIN groups g ON g.id=t.group_id AND g.archived=0
         JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id AND a.kind IN ('agent','chatbot')
         LEFT JOIN run_events w ON t.status='running' AND w.kind='silence_warning' AND w.rowid=(
            SELECT rowid FROM run_events WHERE run_id=t.id AND kind IN ('delta','continue_waiting','silence_warning')
            ORDER BY rowid DESC LIMIT 1)
         WHERE (t.status IN ('completed','failed') OR (w.id IS NOT NULL
              AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind IN ('queue_terminated','queue_resolved'))))
           AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='collab_request')
         ORDER BY COALESCE(w.created_at,t.completed_at,t.created_at) DESC,t.id LIMIT ?2"
    ).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map(params![ids, MAX_ITEMS], |row| {
            let run_id: String = row.get(0)?;
            let group_id: String = row.get(1)?;
            let warning: Option<String> = row.get(5)?;
            let kind = if warning.is_some() {
                "silence".to_string()
            } else if row.get::<_, bool>(7)? {
                "login_expired".to_string()
            } else {
                row.get(3)?
            };
            let id = marker(
                key,
                &kind,
                &group_id,
                &run_id,
                warning.as_deref().unwrap_or(""),
            );
            Ok(Item {
                id,
                kind,
                group_id,
                group_name: row.get(2)?,
                run_id: Some(run_id),
                object_id: None,
                message_id: None,
                created_at: if warning.is_some() {
                    row.get(6)?
                } else {
                    row.get(4)?
                },
                read: false,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

fn mentions(tx: &Transaction<'_>, user: Option<&str>, key: &str) -> AppResult<Vec<Item>> {
    let sql = "
        SELECT DISTINCT m.message_id, msg.group_id, g.name, msg.created_at
         FROM mentions m
         JOIN messages msg ON msg.id = m.message_id
         JOIN groups g ON g.id = msg.group_id
         JOIN members recip ON recip.id = m.member_id AND recip.group_id = msg.group_id
         JOIN members sender ON sender.id = msg.sender_member_id AND sender.group_id = msg.group_id
         WHERE msg.status = 'completed' AND g.archived = 0
         AND recip.kind = 'user' AND recip.is_active = 1 AND recip.roster_hidden = 0
         AND sender.id <> recip.id
         AND (NULLIF(sender.auth_user_id, '') IS NULL
           OR NULLIF(recip.auth_user_id, '') IS NULL OR sender.auth_user_id <> recip.auth_user_id)
         AND (
             (NULLIF(?1, '') IS NOT NULL AND recip.auth_user_id = ?1 AND (
                 SELECT count(*) FROM members w
                 WHERE w.group_id = msg.group_id AND w.auth_user_id = ?1
                   AND w.kind = 'user' AND w.is_active = 1 AND w.roster_hidden = 0
             ) = 1)
             OR (?1 IS NULL AND (
                 recip.auth_user_id = 'seed-user-root'
                 OR (g.owner_member_id = recip.id AND NULLIF(recip.auth_user_id, '') IS NULL)
             ))
         )
         ORDER BY msg.created_at DESC, m.message_id DESC LIMIT ?2";
    let mut stmt = tx.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![user, MAX_ITEMS], |row| {
            let message_id: String = row.get(0)?;
            let group_id: String = row.get(1)?;
            Ok(Item {
                id: marker(key, "mention", &group_id, &message_id, ""),
                kind: "mention".to_string(),
                group_id,
                group_name: row.get(2)?,
                run_id: None,
                object_id: None,
                message_id: Some(message_id),
                created_at: row.get(3)?,
                read: false,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<Box<versions::Decision>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    decision_id: Option<String>,
    id: String,
    group_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    object_id: Option<String>,
    message_id: Option<String>,
    run_id: Option<String>,
    actor: String,
    body: String,
    status: String,
    created_at: i64,
}

// Resolve the opaque notice inside the same read snapshot as authorization.
// A caller cannot choose a different group, message, run or channel.
pub(crate) fn target(
    tx: &Transaction<'_>,
    user: Option<&str>,
    id: &str,
) -> AppResult<Option<Target>> {
    use rusqlite::OptionalExtension;
    let Some(item) = feed(tx, user, None)?.into_iter().find(|v| v.id == id) else {
        return Ok(None);
    };
    db::require_group_access(tx, user.unwrap_or("seed-user-root"), &item.group_id)?;
    crate::groups::guide_access::require_visible(tx, &item.group_id)?;
    if item.kind == "question" {
        return questions::detail(tx, user, item);
    }
    if item.kind == "version_acceptance" {
        return versions::detail(tx, user, item);
    }
    if item.kind.starts_with("goal_") {
        return goals::detail(tx, item);
    }
    let (actor, status, output) = if let Some(run) = &item.run_id {
        tx.query_row(
            "SELECT a.display_name,t.status,m.id FROM task_runs t
             JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
             LEFT JOIN messages m ON m.id=t.output_message_id AND m.group_id=t.group_id
               AND m.sender_member_id=a.id AND m.parent_run_id=t.id AND m.status='completed' AND t.status IN ('completed','awaiting_review')
             WHERE t.id=?1 AND t.group_id=?2",
            params![run,item.group_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?))
        ).map_err(|e|e.to_string())?
    } else if let Some(message) = &item.message_id {
        let actor=tx.query_row(
            "SELECT a.display_name FROM messages m JOIN members a ON a.id=m.sender_member_id AND a.group_id=m.group_id
             WHERE m.id=?1 AND m.group_id=?2",
             params![message,item.group_id],|r|r.get(0)).map_err(|e|e.to_string())?;
        (actor, "completed".into(), Some(message.clone()))
    } else {
        return Ok(None);
    };
    let mut body = String::new();
    if let Some(output) = output {
        let message = tx
            .query_row(
                "SELECT id,group_id,sender_member_id,parent_run_id,content,status,created_at
             FROM messages WHERE id=?1 AND group_id=?2 AND status='completed'",
                params![output, item.group_id],
                db::message_from_row,
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(message) = message else {
            return Ok(None);
        };
        if let Some(visible) = db::project_messages_for_client(tx, vec![message])?.pop() {
            body = crate::message_content::extract_channel_text(&visible.content, "final");
        }
    }
    Ok(Some(Target {
        version: None,
        object_id: None,
        decision_id: None,
        id: item.id,
        group_id: item.group_id,
        message_id: item.message_id,
        run_id: item.run_id,
        actor,
        body,
        status,
        created_at: item.created_at,
    }))
}

fn reviews(tx: &Transaction<'_>, user: Option<&str>, key: &str) -> AppResult<Vec<Item>> {
    use crate::groups::queue_access;
    let mut stmt=tx.prepare(
        "SELECT t.id,g.id,g.name,COALESCE((
            SELECT e.created_at FROM run_events e WHERE e.run_id=t.id AND e.kind='awaiting_review'
            ORDER BY e.rowid DESC LIMIT 1
         ),t.completed_at,t.created_at) AS at
         FROM task_runs t JOIN groups g ON g.id=t.group_id AND g.archived=0
         JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
         WHERE t.status='awaiting_review' AND t.review_status='pending' AND t.reviewer_member_id IS NULL
         ORDER BY at DESC,t.id"
    ).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            let run: String = r.get(0)?;
            let group_id: String = r.get(1)?;
            Ok(Item {
                id: marker(key, "review", &group_id, &run, ""),
                kind: "review".into(),
                group_id,
                group_name: r.get(2)?,
                run_id: Some(run),
                object_id: None,
                message_id: None,
                created_at: r.get(3)?,
                read: false,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    for row in rows {
        let item = row.map_err(|e| e.to_string())?;
        let Some(run) = item.run_id.as_deref() else {
            continue;
        };
        match queue_access::authorize_run(tx, &item.group_id, user, run) {
            Ok(_) => items.push(item),
            Err(queue_access::Error::Storage(e)) => return Err(e),
            Err(_) => continue,
        }
        if items.len() >= MAX_ITEMS {
            break;
        }
    }
    Ok(items)
}
