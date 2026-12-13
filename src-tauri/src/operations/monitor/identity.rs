//! Historical dimensions must follow the original run, even after a rename,
//! a new release, a login transfer or an edit to the Agent's profile.
use super::Dimension;
use crate::{db, models::TaskRun};
use rusqlite::Connection;
use std::collections::HashMap;

pub(super) type Labels = HashMap<String, (String, String)>;

fn public_model(raw: &str) -> bool {
    // Only model identifiers belong on a global dashboard. Free-form flags,
    // URLs, credentials and provider request bodies must never be copied here.
    let s = raw.to_ascii_lowercase();
    !s.is_empty()
        && s.len() <= 160
        && s != "default"
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-+#".contains(&b))
        && !["://", "sk-", "sk_", "ghp_", "github_pat_", "bearer"]
            .iter()
            .any(|part| s.contains(part))
}

pub(crate) fn capture_model(c: &Connection, run: &TaskRun, model: Option<&str>) {
    let Some(name) = model.map(str::trim).filter(|s| public_model(s)) else {
        return;
    };
    let Some(output) = run.output_message_id.as_ref() else {
        return;
    };
    let payload = serde_json::json!({"group":run.group_id,"agent":run.agent_member_id,"output":output,"model":name});
    // Monitoring is advisory. A missing receipt makes this dimension unknown,
    // and must not turn a successful invocation into a failed user task.
    let _ = db::insert_run_event(c, &run.id, "monitor_model", &payload.to_string());
}

const MODELS:&str="
SELECT t.id,MIN(x.model),MIN(x.model)
FROM task_runs t JOIN (
    SELECT run_id,json_extract(payload,'$.group') AS gid,
        json_extract(payload,'$.agent') AS agent,json_extract(payload,'$.output') AS output,
        json_extract(payload,'$.model') AS model
    FROM (SELECT run_id,CASE WHEN json_valid(payload) THEN payload END AS payload
          FROM run_events WHERE kind='monitor_model')
) x ON x.run_id=t.id AND x.gid=t.group_id AND x.agent=t.agent_member_id AND x.output=t.output_message_id
JOIN messages m ON m.id=t.output_message_id AND m.group_id=t.group_id
    AND m.parent_run_id=t.id AND m.sender_member_id=t.agent_member_id
WHERE t.id IN (SELECT value FROM json_each(?1))
GROUP BY t.id HAVING COUNT(DISTINCT x.model)=1 AND MIN(typeof(x.model)='text')=1";

const VERSIONS: &str = "
SELECT t.id,v.id,v.name
FROM task_runs t JOIN run_events e ON e.run_id=t.id AND e.kind='version_binding'
JOIN project_versions v ON v.group_id=t.group_id AND v.id=CASE WHEN json_valid(e.payload)
    THEN json_extract(e.payload,'$.versionId') END
WHERE t.id IN (SELECT value FROM json_each(?1))
AND (SELECT count(*) FROM run_events b WHERE b.run_id=t.id AND b.kind='version_binding')=1";

// Follow only verified parent output or retry edges. Walking backwards by
// rowid rules out cycles, including damaged legacy links. A later retry may
// have a different Agent; the group, original request and depth must match.
const LINEAGE:&str="
WITH RECURSIVE selected AS (
 SELECT value AS id FROM json_each(?1)
), markers AS (
 SELECT run_id,COUNT(*) AS n,MIN(kind) AS kind,MIN(payload) AS payload
 FROM run_events WHERE kind IN ('personal_dispatch','monitor_desktop','goal_round','retry_of',
    'delegated','delegation_summary','review_request','review_decision')
 GROUP BY run_id
), chain(origin,id,expected_root) AS (
 SELECT id,id,NULL FROM selected
 UNION ALL
 SELECT chain.origin,p.id,CASE WHEN x.kind='delegated' THEN
        CASE WHEN json_valid(x.payload) THEN json_extract(x.payload,'$.userRunId') END
        ELSE chain.expected_root END
 FROM chain JOIN task_runs t ON t.id=chain.id JOIN markers x ON x.run_id=t.id AND x.n=1
 JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id AND m.status='completed'
 JOIN task_runs p ON p.group_id=t.group_id AND p.rowid<t.rowid AND p.id=CASE
    WHEN x.kind='retry_of' AND json_valid(x.payload) THEN json_extract(x.payload,'$.runId')
    WHEN x.kind IN ('delegated','delegation_summary','review_request','review_decision') THEN t.parent_run_id END
 WHERE (x.kind='retry_of' AND p.root_message_id=m.id AND p.depth=t.depth AND p.parent_run_id IS t.parent_run_id)
    OR (x.kind!='retry_of' AND p.depth+1=t.depth AND p.output_message_id=m.id
        AND p.agent_member_id=m.sender_member_id AND m.parent_run_id=p.id
        AND (x.kind!='delegated' OR CASE WHEN json_valid(x.payload) THEN
          json_type(x.payload,'$.userRunId')='text' AND
          (chain.expected_root IS NULL OR chain.expected_root=json_extract(x.payload,'$.userRunId')) END))
), sources AS (
 SELECT c.origin,t.id,t.group_id,t.agent_member_id,t.root_message_id,m.sender_member_id,x.kind,
    CASE WHEN json_valid(x.payload) THEN x.payload END AS data
 FROM chain c JOIN task_runs t ON t.id=c.id JOIN markers x ON x.run_id=t.id AND x.n=1
 JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
 WHERE t.parent_run_id IS NULL AND t.depth=0 AND m.parent_run_id IS NULL
 AND (c.expected_root IS NULL OR c.expected_root=t.id)
) ";

const USERS:&str="
SELECT s.origin,u.id,u.username FROM sources s JOIN users u ON u.id=json_extract(data,'$.user')
WHERE s.kind IN ('personal_dispatch','monitor_desktop')
 AND json_extract(data,'$.run')=s.id AND json_extract(data,'$.group')=s.group_id
 AND json_extract(data,'$.agent')=s.agent_member_id AND json_extract(data,'$.root')=s.root_message_id
 AND json_extract(data,'$.sender')=s.sender_member_id";

const GOALS:&str="
SELECT s.origin,g.id,'Goal' FROM sources s JOIN goals g ON g.group_id=s.group_id AND g.id=json_extract(data,'$.goal')
WHERE s.kind='goal_round' AND json_extract(data,'$.run')=s.id AND json_extract(data,'$.group')=s.group_id
 AND json_extract(data,'$.root')=s.root_message_id AND json_extract(data,'$.sender')=s.sender_member_id";

pub(super) fn labels(c: &Connection, by: Dimension, ids: &[String]) -> db::AppResult<Labels> {
    let query = match by {
        Dimension::Model => MODELS.to_owned(),
        Dimension::Version => VERSIONS.to_owned(),
        Dimension::User => format!("{LINEAGE}{USERS}"),
        Dimension::Goal => format!("{LINEAGE}{GOALS}"),
        _ => return Ok(Labels::new()),
    };
    let ids = serde_json::to_string(ids).map_err(|e| e.to_string())?;
    let mut stmt = c.prepare(&query).map_err(|e| e.to_string())?;
    let mut rows = stmt.query([ids]).map_err(|e| e.to_string())?;
    let mut result = Labels::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        if let (Ok(run), Ok(id), Ok(label)) = (
            row.get::<_, String>(0),
            row.get::<_, String>(1),
            row.get::<_, String>(2),
        ) {
            if !id.is_empty() && (!matches!(by, Dimension::Model) || public_model(&id)) {
                result.insert(run, (id, label));
            }
        }
    }
    Ok(result)
}
