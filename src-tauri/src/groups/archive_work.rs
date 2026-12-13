//! One snapshot covers the work an archive or restore request may retire.
//! The caller owns the IMMEDIATE transaction, authorization and post-commit signals.
use super::{collaboration, git_actions, review_context};
use crate::{
    db::{self, AppResult},
    goals, workflow,
};
use rusqlite::{params, Transaction};
use sha2::{Digest, Sha256};

mod related;
#[cfg(test)]
mod tests;

const STALE: &str = "当前工作已变更，请刷新并重新确认。";
const REASON: &str = "群归档操作已终止本次任务。";

#[derive(serde::Serialize, Default, Debug, PartialEq, Eq)]
pub(crate) struct Work {
    pub running: Vec<String>,
    pub queued: Vec<String>,
    pub waiting: Vec<String>,
    pub goals: Vec<String>,
    pub blocked_reason: Option<String>,
    group: String,
    tasks: Vec<Task>,
    revisions: Vec<(String, String)>,
}

#[derive(serde::Serialize, Debug, PartialEq, Eq)]
struct Task {
    id: String,
    status: String,
    revision: String,
    wave: bool,
    isolated: bool,
}

// Do not include streamed text, heartbeat or phase updates. A long-running
// task must still be confirmable while the user reads the dialog.
impl Work {
    pub(super) fn watch(&mut self, key: String, value: &impl serde::Serialize) -> AppResult<()> {
        let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
        self.revisions
            .push((key, format!("{:x}", Sha256::digest(bytes))));
        Ok(())
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.tasks
            .binary_search_by(|t| t.id.as_str().cmp(id))
            .is_ok()
    }
}

fn snapshot(tx: &Transaction<'_>, group: &str, work: &mut Work) -> rusqlite::Result<()> {
    let mut stmt=tx.prepare(
        "WITH marks AS (
           SELECT e.run_id, MAX(e.kind='queue_pending') pending,
             MAX(e.kind IN ('queue_terminated','queue_resolved')) resolved,
             MAX(e.kind='wave_step') wave,
             MAX(e.kind IN ('collab_request','collab_result')) isolated,
             MAX(e.rowid) revision
           FROM run_events e WHERE e.kind IN ('queue_pending','queue_terminated','queue_resolved',
             'queue_instruction','run_append','rule_revised','wave_step','collab_request','collab_result',
             'review_request','review_decision','goal_round','version_precheck','started')
             AND e.run_id IN (SELECT id FROM task_runs WHERE group_id=?1)
           GROUP BY e.run_id
         )
         SELECT t.id,t.status,
                json_array(t.agent_member_id,t.root_message_id,t.output_message_id,t.parent_run_id,
                           t.created_at,t.started_at,t.review_status,t.reviewer_member_id,m.revision),
                COALESCE(m.wave,0),COALESCE(m.isolated,0)
         FROM task_runs t LEFT JOIN marks m ON m.run_id=t.id
         WHERE t.group_id=?1 AND (t.status IN ('queued','running','awaiting_review')
           OR (t.status IN ('failed','interrupted','cancelled') AND m.pending AND NOT m.resolved))
         ORDER BY t.id")?;
    let mut rows = stmt.query([group])?;
    while let Some(row) = rows.next()? {
        let task = Task {
            id: row.get(0)?,
            status: row.get(1)?,
            revision: row.get(2)?,
            wave: row.get(3)?,
            isolated: row.get(4)?,
        };
        match task.status.as_str() {
            "running" => work.running.push(task.id.clone()),
            "queued" => work.queued.push(task.id.clone()),
            _ => work.waiting.push(task.id.clone()),
        }
        work.tasks.push(task);
    }
    Ok(())
}

pub(crate) fn inspect(tx: &Transaction<'_>, group: &str) -> AppResult<Work> {
    let mut work = Work {
        group: group.into(),
        ..Default::default()
    };
    snapshot(tx, group, &mut work).map_err(|e| e.to_string())?;
    related::inspect(tx, group, &mut work)?;
    collaboration::archive::inspect(tx, group, &mut work)?;
    git_actions::archive::inspect(tx, group, &mut work)?;
    work.waiting.sort_unstable();
    work.revisions.sort_unstable();
    Ok(work)
}

/// Keep all queued tasks and historical records. Neither pending Git
/// approvals nor preview tokens may silently follow a different directory.
pub(crate) fn before_workspace_switch(c: &rusqlite::Connection, group: &str) -> AppResult<()> {
    let running: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task_runs WHERE group_id=?1 AND status='running')",
            [group],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if running {
        return Err("有任务正在执行，请等待完成后再切换工作目录。".into());
    }
    let mut work = Work::default();
    git_actions::archive::inspect(c, group, &mut work)?;
    if work.blocked_reason.is_some() || !work.waiting.is_empty() {
        return Err("请先处理未完成的 Git 操作，再切换工作目录。".into());
    }
    for id in related::versions(c, group)? {
        if !workflow::git_release::archive_safe(c, group, &id)? {
            return Err("Git 发布尚未完成，请先核对原发布记录。".into());
        }
        workflow::git_release::expire_previews(c, &id)?;
    }
    Ok(())
}

fn close_task(tx: &Transaction<'_>, group: &str, task: &Task, now: i64) -> AppResult<()> {
    let id = &task.id;
    if matches!(
        task.status.as_str(),
        "queued" | "running" | "awaiting_review"
    ) {
        let updated=tx.execute("UPDATE task_runs SET status='cancelled',phase='cancelled',phase_updated_at=?1,
          completed_at=?1,review_status=CASE WHEN review_status='pending' THEN 'rejected' ELSE review_status END
          WHERE id=?2 AND group_id=?3 AND status=?4",params![now,id,group,task.status]).map_err(|e|e.to_string())?;
        if updated != 1 {
            return Err(STALE.into());
        }
        tx.execute(
            "UPDATE messages SET status='cancelled',
             content=CASE WHEN ?3 THEN '跨群协作未完成。' ELSE content END
             WHERE parent_run_id=?1 AND group_id=?2 AND status='streaming'",
            params![id, group, task.isolated],
        )
        .map_err(|e| e.to_string())?;
        db::insert_run_event(tx, id, "cancelled", r#"{"reason":"group_archive"}"#)?;
    }
    // An ordinary user stop opens queue_pending. Archiving is the decision:
    // preserve the historical failure and leave no retry or review to release.
    db::insert_run_event(tx, id, "queue_terminated", r#"{"reason":"group_archive"}"#)?;
    review_context::release(tx, id)?;
    if task.wave {
        workflow::wave::abandon(tx, id, REASON)?;
    }
    Ok(())
}

pub(crate) fn terminate(tx: &Transaction<'_>, group: &str, work: &Work) -> AppResult<()> {
    if let Some(reason) = &work.blocked_reason {
        return Err(reason.clone());
    }
    if *work != inspect(tx, group)? {
        return Err(STALE.into());
    }
    let now = db::now();
    collaboration::archive::close(tx, group, work)?;
    git_actions::archive::close(tx, group)?;
    for task in &work.tasks {
        close_task(tx, group, task, now)?;
    }
    goals::service::archive(tx, group, &work.goals)?;
    related::close(tx, group, now)?;
    super::retirement::settle(tx, group)
}
