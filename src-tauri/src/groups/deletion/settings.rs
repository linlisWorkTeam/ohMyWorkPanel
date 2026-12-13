//! Resolve ownership while the project and all of its relational IDs still
//! exist. Never match names, directories, free text, or patterns built from IDs.
use crate::db::AppResult;
use rusqlite::{params, Transaction};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

mod exchanges;
#[cfg(test)]
mod tests;

const OWNED: &str = "
WITH versions AS (
    SELECT id,length(CAST(id AS BLOB)) AS bytes FROM project_versions WHERE group_id=?1
), local_keys(key) AS (
    VALUES('group.scene.v1.'||?1),('group_avatar:'||?1),('project_rules:'||?1),('rule_files.notice.'||?1),
          ('queue.order.'||?1),('group.git.activity.'||?1),('version.manager.'||?1)
    UNION ALL SELECT 'member.retiring.'||id FROM members WHERE group_id=?1
    UNION ALL SELECT 'worker.prompt.'||id FROM members WHERE group_id=?1
    UNION ALL SELECT 'worker.avatar.'||id FROM members WHERE group_id=?1
    UNION ALL SELECT 'worker.effort.'||id FROM members WHERE group_id=?1
    UNION ALL SELECT 'worker.tools.'||id FROM members WHERE group_id=?1
    UNION ALL SELECT 'worker.limits.'||id FROM members WHERE group_id=?1
    UNION ALL SELECT 'waiting.requests.'||id FROM members WHERE group_id=?1
    UNION ALL SELECT 'review.context.v1.'||id FROM task_runs WHERE group_id=?1
    UNION ALL SELECT 'group.git.result.'||id FROM task_runs WHERE group_id=?1
    UNION ALL SELECT p.column1||g.id FROM goals g CROSS JOIN
      (VALUES('goal.state.'),('goal.inflight.'),('goal.change.offer.'),('goal.change.revision.')) p
      WHERE g.group_id=?1
    UNION ALL SELECT p.column1||v.id FROM versions v CROSS JOIN
      (VALUES('version.approved.'),('version.roadmap.reviewed.'),('version.readonly.'),
       ('version.inheritance.'),('version.acceptance.'),('version.clarification.'),
       ('version.git-release.operation.')) p
)
SELECT key FROM app_settings WHERE key IN (SELECT key FROM local_keys)
UNION ALL SELECT key FROM app_settings WHERE instr(key,?2)=1 OR instr(key,?3)=1 OR instr(key,?4)=1 OR instr(key,?5)=1
UNION ALL SELECT s.key FROM app_settings s WHERE
  (s.key GLOB 'version.git.preview.*' OR s.key GLOB 'version.git-release.preview.*')
  AND EXISTS (SELECT 1 FROM versions v
    WHERE instr(s.key,'version.git.preview.'||v.bytes||'.'||v.id||'.')=1
       OR instr(s.key,'version.git-release.preview.'||v.bytes||'.'||v.id||'.')=1)
";

// Journal IDs are independent of project IDs. A live link can identify a
// damaged record, or an old publication whose knowledge row has since gone.
// If two independent ownership proofs disagree, fail before deleting either.
const JOURNALS:&str="
WITH docs(key,data) AS (
    SELECT key,CASE WHEN json_valid(value) THEN value END FROM app_settings
    WHERE key GLOB 'version.report.*' OR key GLOB 'version.git-release.audit.*'
       OR key GLOB 'goal.decision.*' OR key GLOB 'group.git.op.*' OR key GLOB 'version.wave.*'
), owners(key,owner) AS (
    SELECT key, CASE WHEN key GLOB 'group.git.op.*' THEN json_extract(data,'$.grant.group')
                     WHEN key GLOB 'goal.decision.*' THEN json_extract(data,'$.groupId')
                     ELSE json_extract(data,'$.group') END FROM docs
    UNION ALL SELECT d.key,v.group_id FROM docs d JOIN project_versions v ON v.id=CASE
       WHEN d.key GLOB 'version.report.*' THEN json_extract(d.data,'$.result.versionId')
       WHEN d.key GLOB 'version.git-release.audit.*' THEN json_extract(d.data,'$.versionId') END
    UNION ALL SELECT 'version.report.'||s.value,v.group_id FROM project_versions v
       JOIN app_settings s ON s.key='version.acceptance.'||v.id
    UNION ALL SELECT d.key,g.group_id FROM docs d JOIN goals g ON g.id=json_extract(d.data,'$.goalId')
       WHERE d.key GLOB 'goal.decision.*'
    UNION ALL SELECT d.key,t.group_id FROM docs d JOIN task_runs t ON t.id=json_extract(d.data,'$.grant.run')
       WHERE d.key GLOB 'group.git.op.*'
    UNION ALL SELECT 'group.git.op.'||e.payload,t.group_id FROM run_events e JOIN task_runs t ON t.id=e.run_id
       WHERE e.kind='git_request'
    UNION ALL SELECT 'version.wave.'||id,group_id FROM waves
    UNION ALL SELECT 'knowledge.publisher.'||id,group_id FROM experiences
    UNION ALL SELECT s.key,t.group_id FROM app_settings s JOIN task_runs t ON t.id=s.value
       WHERE s.key GLOB 'knowledge.publisher.*'
)
SELECT o.key,count(DISTINCT owner) FROM owners o JOIN app_settings s ON s.key=o.key
WHERE owner IS NOT NULL GROUP BY o.key HAVING max(owner=?1)";

pub(super) fn purge(tx: &Transaction<'_>, id: &str) -> AppResult<Vec<String>> {
    // Git keys carry UTF-8 byte lengths. CLI cache slots have a group hash;
    // their issuing run receipts will be removed with the group, not reissued.
    let binding = format!("version.git.bound.{}.{id}.", id.len());
    let cli = format!("cli.v3.{:x}.", Sha256::digest(id.as_bytes()));
    let legacy = crate::groups::conversation::session::legacy_prefix(id);
    let managers = crate::groups::admin::transfer::prefix(id);
    let mut remove = tx
        .prepare(OWNED)
        .and_then(|mut stmt| {
            stmt.query_map(params![id, binding, cli, legacy, managers], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<BTreeSet<_>>>()
        })
        .map_err(|e| e.to_string())?;
    let mut journals = tx.prepare(JOURNALS).map_err(|e| e.to_string())?;
    let mut rows = journals.query([id]).map_err(|e| e.to_string())?;
    while let Some(r) = rows.next().map_err(|e| e.to_string())? {
        if r.get::<_, i64>(1).map_err(|e| e.to_string())? != 1 {
            return Err("项目记录归属不一致，删除已取消。".into());
        }
        remove.insert(r.get::<_, String>(0).map_err(|e| e.to_string())?);
    }
    let peers = exchanges::collect(tx, id, &mut remove)?;
    let mut delete = tx
        .prepare("DELETE FROM app_settings WHERE key=?1")
        .map_err(|e| e.to_string())?;
    for key in remove {
        if delete.execute([key]).map_err(|e| e.to_string())? != 1 {
            return Err("项目配置清理失败。".into());
        }
    }
    Ok(peers)
}
