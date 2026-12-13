//! Project only confirmed assignment edges from the current group snapshot.
//! A review, retry, or summary can also have a parent. Its mere presence
//! does not grant an edge, and no ticket or instruction is sent to the UI.
use crate::{db::AppResult, models::TaskRun};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    run_id: String,
    from_member_id: String,
    kind: String,
}

pub(crate) fn assignments(
    c: &Connection,
    group: &str,
    runs: &[TaskRun],
) -> AppResult<Vec<Assignment>> {
    if !runs.iter().any(|r| r.group_id == group) {
        return Ok(Vec::new());
    }
    let ids: Vec<_> = runs
        .iter()
        .filter(|r| r.group_id == group)
        .map(|r| &r.id)
        .collect();
    // Walk outwards from authenticated user messages. Depth and the exact
    // parent output must both match. A gap in the hot window ends the path.
    let mut q = c.prepare(
        "WITH RECURSIVE visible AS (
            SELECT j.key AS seq,t.id,t.agent_member_id AS agent,t.parent_run_id AS parent,
                   t.root_message_id AS root,t.output_message_id AS output,t.depth,
                   m.sender_member_id AS sender,m.parent_run_id AS source,
                   e.kind,CASE WHEN json_valid(e.payload) THEN e.payload END AS data
            FROM json_each(?2) j JOIN task_runs t ON t.id=j.value AND t.group_id=?1
            JOIN members a ON a.id=t.agent_member_id AND a.group_id=?1
              AND a.kind IN ('agent','chatbot') AND a.roster_hidden=0
            JOIN messages m ON m.id=t.root_message_id AND m.group_id=?1 AND m.status='completed'
            JOIN run_events e ON e.run_id=t.id
             AND e.kind IN ('user_dispatch','delegated','goal_round','review_request','review_decision','delegation_summary')
            GROUP BY j.key HAVING count(*)=1
        ), branch(id,agent,output,depth,origin,manager,seq) AS (
            SELECT v.id,v.agent,v.output,0,v.id,NULL,v.seq FROM visible v
            JOIN members u ON u.id=v.sender AND u.group_id=?1 AND u.kind='user'
            WHERE v.depth=0 AND v.parent IS NULL AND v.source IS NULL AND v.kind='user_dispatch'
            UNION ALL
            SELECT v.id,v.agent,v.output,v.depth,b.origin,b.agent,v.seq
            FROM branch b JOIN visible v ON v.parent=b.id AND v.root=b.output
              AND v.source=b.id AND v.sender=b.agent AND v.depth=b.depth+1
            WHERE v.kind='delegated' AND json_extract(v.data,'$.userRunId')=b.origin
        )
        SELECT id,manager,'task',seq FROM branch WHERE depth>0
        UNION ALL
        SELECT v.id,a.id,'goal',v.seq FROM visible v
          JOIN members a ON a.id=json_extract(v.data,'$.admin') AND a.group_id=?1
            AND a.roster_hidden=0 AND a.kind='agent'
          JOIN goals g ON g.id=json_extract(v.data,'$.goal') AND g.group_id=?1
          WHERE v.kind='goal_round' AND v.depth=0 AND v.parent IS NULL AND v.source IS NULL
            AND json_extract(v.data,'$.stage')='worker' AND json_extract(v.data,'$.group')=?1
            AND json_extract(v.data,'$.run')=v.id AND json_extract(v.data,'$.root')=v.root
            AND json_extract(v.data,'$.sender')=v.sender AND v.agent<>a.id
        ORDER BY 4"
    ).map_err(|e| e.to_string())?;
    let rows = q
        .query_map(params![group, serde_json::json!(ids).to_string()], |r| {
            Ok(Assignment {
                run_id: r.get(0)?,
                from_member_id: r.get(1)?,
                kind: r.get(2)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}
