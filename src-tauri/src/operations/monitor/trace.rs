//! A trace shares the queue's verified request boundary. Never expose raw
//! event payloads or infer other runs from the text of a message.
use crate::{db::AppResult, groups::queue::REQUESTS};
use rusqlite::{params, OptionalExtension, Transaction};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize)]
pub struct Trace {
    linked: bool,
    nodes: Vec<Node>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    id: String,
    member: String,
    status: String,
    role: &'static str,
    parent: Option<String>,
    retry_of: Option<String>,
    created_at: i64,
    started_at: Option<i64>,
    completed_at: Option<i64>,
    phases: Vec<Phase>,
}

#[derive(Serialize)]
struct Phase {
    name: String,
    at: i64,
}

pub(crate) fn trace(tx: &Transaction<'_>, id: &str) -> AppResult<Option<Trace>> {
    load(tx, id).map_err(|_| "执行链暂时无法读取。".into())
}

fn load(tx: &Transaction<'_>, id: &str) -> rusqlite::Result<Option<Trace>> {
    let Some(group) = tx
        .query_row(
            "SELECT t.group_id FROM task_runs t JOIN members a ON a.id=t.agent_member_id
           AND a.group_id=t.group_id AND a.kind IN ('agent','chatbot')
         JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
         WHERE t.id=?1",
            [id],
            |row| row.get::<_, String>(0),
        )
        .optional()?
    else {
        return Ok(None);
    };
    // An unverifiable legacy row can be inspected on its own, never as a
    // gateway to other messages. An ancestor must be present in this result.
    let sql = format!(
        "{REQUESTS}
        SELECT t.id,a.display_name,t.status,t.created_at,t.started_at,t.completed_at,
            r.id IS NOT NULL,CASE WHEN r.depth>0 THEN t.parent_run_id END
        FROM task_runs t JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
        LEFT JOIN requests r ON r.id=t.id
        WHERE t.group_id=?1 AND a.kind IN ('agent','chatbot')
          AND (t.id=?2 OR r.root=(SELECT root FROM requests WHERE id=?2))
        ORDER BY t.created_at,t.rowid"
    );
    let mut stmt = tx.prepare(&sql)?;
    let mut rows = stmt.query(params![group, id])?;
    let mut nodes = Vec::new();
    let mut linked = false;
    let mut index = HashMap::new();
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        let status: String = row.get(2)?;
        if key == id {
            linked = row.get(6)?;
        }
        index.insert(key.clone(), nodes.len());
        nodes.push(Node {
            id: key,
            member: row.get(1)?,
            status: match status.as_str() {
                "queued" | "running" | "completed" | "failed" | "cancelled" | "paused"
                | "awaiting_review" | "rejected" | "interrupted" => status,
                _ => "unknown".into(),
            },
            role: "unknown",
            parent: row.get(7)?,
            retry_of: None,
            created_at: row.get(3)?,
            started_at: row.get(4)?,
            completed_at: row.get(5)?,
            phases: Vec::new(),
        });
    }
    if !index.contains_key(id) {
        return Ok(None);
    }
    let ids =
        serde_json::Value::Array(nodes.iter().map(|n| n.id.clone().into()).collect()).to_string();
    let mut stmt=tx.prepare(
        "SELECT e.run_id,e.kind,e.created_at,CASE WHEN e.kind='phase' AND json_valid(e.payload)
            THEN json_extract(e.payload,'$.phase') END
         FROM run_events e JOIN json_each(?1) j ON j.value=e.run_id
         WHERE e.kind IN ('user_dispatch','goal_round','delegated','delegation_summary','review_request',
                        'review_decision','collab_request','phase')
         ORDER BY COALESCE(e.seq,0),e.created_at,e.id")?;
    let mut events = stmt.query([&ids])?;
    while let Some(row) = events.next()? {
        let key: String = row.get(0)?;
        let Some(&position) = index.get(&key) else {
            continue;
        };
        let node = &mut nodes[position];
        match row.get::<_, String>(1)?.as_str() {
            "phase" => {
                if let Ok(name) = row.get::<_, String>(3) {
                    if matches!(
                        name.as_str(),
                        "starting"
                            | "preparing"
                            | "cli_spawn"
                            | "awaiting_first_token"
                            | "streaming"
                            | "finalizing"
                            | "failed"
                            | "awaiting_review"
                            | "completed"
                    ) {
                        node.phases.push(Phase {
                            name,
                            at: row.get(2)?,
                        });
                    }
                }
            }
            "user_dispatch" if node.role == "unknown" => node.role = "dispatch",
            "goal_round" => node.role = "goal",
            "delegated" => node.role = "delegate",
            "delegation_summary" => node.role = "summary",
            "review_request" => node.role = "review",
            "review_decision" => node.role = "decision",
            "collab_request" => node.role = "collaboration",
            _ => (),
        }
    }
    if linked {
        let mut stmt=tx.prepare(
            "WITH origins AS (
              SELECT e.run_id,MIN(e.payload) AS data FROM run_events e
              JOIN json_each(?1) j ON j.value=e.run_id
              WHERE e.kind='retry_of' GROUP BY e.run_id HAVING COUNT(*)=1
            )
            SELECT t.id,p.id FROM origins o JOIN task_runs t ON t.id=o.run_id
              JOIN task_runs p ON p.id=CASE WHEN json_valid(o.data) THEN json_extract(o.data,'$.runId') END
             AND p.rowid<t.rowid AND p.group_id=t.group_id AND p.root_message_id=t.root_message_id
             AND p.depth=t.depth AND p.parent_run_id IS t.parent_run_id")?;
        let mut edges = stmt.query([ids])?;
        while let Some(row) = edges.next()? {
            let key: String = row.get(0)?;
            let original: String = row.get(1)?;
            if let Some(&position) = index.get(&key) {
                if index.contains_key(&original) {
                    nodes[position].retry_of = Some(original);
                }
            }
        }
    }
    for node in &mut nodes {
        node.parent = node.parent.take().filter(|id| index.contains_key(id));
    }
    Ok(Some(Trace { linked, nodes }))
}
