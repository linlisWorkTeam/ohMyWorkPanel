//! Public links between an execution, its review, and later corrections.
//! Never expose the underlying context snapshot or decision protocol.
use crate::{
    db::AppResult,
    models::{Message, TaskRun},
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    original_run_id: String,
    requester_member_id: String,
    round: u8,
    feedback: String,
    decision: bool,
}

pub(crate) fn conceal(conn: &Connection, messages: &mut [Message]) -> AppResult<()> {
    let ids: Vec<_> = messages
        .iter()
        .filter_map(|m| m.parent_run_id.as_ref())
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let mut stmt=conn.prepare("SELECT run_id FROM run_events WHERE kind='review_decision' AND run_id IN (SELECT value FROM json_each(?1))").map_err(|e|e.to_string())?;
    let decisions = stmt
        .query_map(
            [serde_json::to_string(&ids).map_err(|e| e.to_string())?],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?
        .collect::<Result<HashSet<String>, _>>()
        .map_err(|e| e.to_string())?;
    for m in messages {
        if m.parent_run_id
            .as_ref()
            .is_some_and(|id| decisions.contains(id))
        {
            m.content = match m.status.as_str() {
                "completed" => "管理员已提交审查处理决定。",
                "streaming" => "管理员正在处理审查意见。",
                _ => "管理员决策未完成。",
            }
            .into();
            m.has_thinking = false;
            m.has_artifact = false;
        }
    }
    Ok(())
}

// Follow verified retries within each assignment. A replacement agent does not
// inherit the previous assignee's private context or administrator instructions.
pub(crate) fn cards(
    conn: &Connection,
    group: &str,
    runs: &[TaskRun],
) -> AppResult<HashMap<String, Card>> {
    let mut result = HashMap::new();
    let ids: Vec<_> = runs.iter().map(|r| &r.id).collect();
    let ids = serde_json::to_string(&ids).map_err(|e| e.to_string())?;
    let mut membership = conn
        .prepare(&format!(
            "{} SELECT id,sender FROM requests WHERE id IN (SELECT value FROM json_each(?2))",
            super::queue::REQUESTS
        ))
        .map_err(|e| e.to_string())?;
    let requesters = membership
        .query_map(params![group, ids], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<HashMap<_, _>, _>>()
        .map_err(|e| e.to_string())?;
    let mut stmt=conn.prepare(
        "WITH RECURSIVE ancestors(current,id,pos,same) AS (
          SELECT id,id,rowid,1 FROM task_runs WHERE group_id=?1 AND id IN (SELECT value FROM json_each(?2))
          UNION
          SELECT a.current,p.id,p.rowid,a.same AND p.agent_member_id=t.agent_member_id FROM ancestors a JOIN task_runs t ON t.id=a.id
          JOIN run_events e ON e.run_id=t.id AND e.kind='retry_of'
          JOIN task_runs p ON p.id=CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.runId') END
          WHERE p.group_id=t.group_id AND p.root_message_id=t.root_message_id
            AND p.parent_run_id IS t.parent_run_id AND p.rowid<a.pos
        )
        SELECT a.current,e.kind='review_decision',e.payload,a.same FROM ancestors a
          JOIN run_events e ON e.run_id=a.id AND e.kind IN ('review_rework','review_decision')
          ORDER BY a.pos DESC").map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map(params![group, ids], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, bool>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, bool>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (id, decision, raw, same) = row.map_err(|e| e.to_string())?;
        if result.contains_key(&id) {
            continue;
        }
        let Ok(data) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        let (Some(original), Some(round @ 1..=3)) =
            (data["originalRunId"].as_str(), data["attempt"].as_u64())
        else {
            continue;
        };
        let feedback = ["reviewFeedback", "feedback"]
            .into_iter()
            .filter(|_| same)
            .filter_map(|key| data[key].as_str())
            .map(super::handoff::visible_text)
            .collect::<Vec<_>>()
            .join("\n");
        let requester_member_id = requesters.get(&id).cloned().unwrap_or_default();
        result.insert(
            id,
            Card {
                original_run_id: original.to_owned(),
                requester_member_id,
                round: round as u8,
                feedback,
                decision,
            },
        );
    }
    for run in runs.iter().filter(|r| r.review_status.is_some()) {
        if !result.contains_key(&run.id) {
            if let Some(requester_member_id) = requesters.get(&run.id).cloned() {
                result.insert(
                    run.id.clone(),
                    Card {
                        original_run_id: run.id.clone(),
                        requester_member_id,
                        round: 0,
                        feedback: String::new(),
                        decision: false,
                    },
                );
            }
        }
    }
    Ok(result)
}
