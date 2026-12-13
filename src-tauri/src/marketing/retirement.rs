//! Compatibility with work left by the retired campaign service. Never parse a
//! user message as evidence of registration, or deserialize the stored snapshot.
use crate::db::{self, AppResult};
use rusqlite::{params, Connection, Transaction};

/// A retry can have a different assignee. Only follow actual retry receipts or
/// a child referencing its parent's output, never siblings with the same root.
pub(crate) fn registered(c: &Connection, id: &str) -> AppResult<bool> {
    // The historical event table has no run_id index. Reach the retry
    // lookup only for roots shared with a registered job in this group.
    // Drive the last lookup from that tiny set, never all historic task_runs.
    c.prepare_cached(
        "WITH RECURSIVE ancestry(id) AS (
            SELECT t.id FROM task_runs t WHERE t.id=?1
              AND EXISTS(SELECT 1 FROM content_campaigns WHERE group_id=t.group_id)
            UNION
            SELECT p.id FROM ancestry a JOIN task_runs t ON t.id=a.id
              JOIN task_runs p ON p.id=t.parent_run_id AND p.group_id=t.group_id
              JOIN messages m ON m.id=p.output_message_id AND m.group_id=p.group_id
            WHERE t.root_message_id=m.id AND m.parent_run_id=p.id AND m.sender_member_id=p.agent_member_id
              AND p.depth+1=t.depth AND p.rowid<t.rowid
        ), attempts(id) AS (
            SELECT t.id FROM ancestry a JOIN task_runs t ON t.id=a.id
            WHERE t.depth=0 AND t.parent_run_id IS NULL AND EXISTS (
               SELECT 1 FROM content_campaigns j JOIN task_runs bound
                 ON bound.id IN (j.planner_run_id,j.writer_run_id)
               WHERE j.group_id=t.group_id AND bound.group_id=j.group_id
                 AND bound.root_message_id=t.root_message_id)
            UNION
            SELECT p.id FROM attempts a JOIN task_runs t ON t.id=a.id
              CROSS JOIN run_events e ON e.run_id=t.id AND e.kind='retry_of'
              CROSS JOIN task_runs p ON p.id=CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.runId') END
            WHERE p.group_id=t.group_id AND p.root_message_id=t.root_message_id
              AND p.parent_run_id IS t.parent_run_id AND p.depth=t.depth AND p.rowid<t.rowid
        ) SELECT EXISTS(
            SELECT 1 FROM attempts a CROSS JOIN task_runs t ON t.id=a.id
              CROSS JOIN content_campaigns j ON j.group_id=t.group_id
            WHERE t.depth=0 AND t.parent_run_id IS NULL
              AND ((j.planner_run_id=t.id AND j.planner_agent_id=t.agent_member_id)
                OR (j.writer_run_id=t.id AND j.writer_agent_id=t.agent_member_id))
        )",
    ).and_then(|mut stmt|stmt.query_row([id], |r| r.get(0))).map_err(|e|e.to_string())
}

/// Reconcile even previously failed jobs with unconsumed retries on restart.
pub(crate) fn recover(tx: &Transaction<'_>) -> AppResult<()> {
    let groups = tx
        .prepare(
            "SELECT DISTINCT j.group_id FROM content_campaigns j JOIN groups g ON g.id=j.group_id
          WHERE g.archived=0",
        )
        .and_then(|mut stmt| {
            stmt.query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|e| e.to_string())?;
    for group in groups {
        retire_group(tx, &group)?;
    }
    Ok(())
}

/// Close active jobs before checking group occupancy and pending decisions.
/// Do not scan the event log on every wakeup after the last job has closed.
pub(crate) fn close_active(tx: &Transaction<'_>, group: &str) -> AppResult<bool> {
    let active: bool=tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM content_campaigns WHERE group_id=?1 AND status IN ('planning','writing'))",
        [group],|r|r.get(0)
    ).map_err(|e|e.to_string())?;
    if !active || db::group_archived(tx, group)? {
        return Ok(false);
    }
    retire_group(tx, group)
}

/// A late retry or callback can outlive its campaign's status. Consume it
/// before issuing any output, dispatching a child or offering another retry.
pub(crate) fn intercept(tx: &Transaction<'_>, group: &str, id: &str) -> AppResult<bool> {
    if !registered(tx, id)? {
        return Ok(false);
    }
    if !db::group_archived(tx, group)? {
        retire_group(tx, group)?;
    }
    Ok(true)
}

fn retire_group(tx: &Transaction<'_>, group: &str) -> AppResult<bool> {
    let mut changed = false;
    let ids = tx.prepare(
            "SELECT id FROM task_runs WHERE group_id=?1 AND status IN ('queued','running','awaiting_review')
             UNION
             SELECT t.id FROM task_runs t JOIN run_events e ON e.run_id=t.id
             WHERE t.group_id=?1 AND t.status IN ('failed','interrupted','cancelled')
               AND e.kind IN ('queue_pending','queue_terminated','queue_resolved')
             GROUP BY t.id HAVING max(e.kind='queue_pending') AND NOT max(e.kind IN ('queue_terminated','queue_resolved'))"
        ).and_then(|mut stmt|stmt.query_map([group],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|e|e.to_string())?;
    for id in ids {
        if !registered(tx, &id)? {
            continue;
        }
        let cancelled=tx.execute(
                "UPDATE task_runs SET status='cancelled',phase='cancelled',phase_updated_at=?1,
                  completed_at=?1,error_message=?2,
                  review_status=CASE WHEN review_status='pending' THEN 'rejected' ELSE review_status END
                 WHERE id=?3 AND group_id=?4 AND status IN ('queued','running','awaiting_review')",
                params![db::now(),super::RETIRED,id,group],
            ).map_err(|e|e.to_string())?;
        const REASON: &str = r#"{"reason":"campaign_retired"}"#;
        if cancelled == 1 {
            tx.execute(
                    "UPDATE messages SET status='cancelled' WHERE parent_run_id=?1 AND group_id=?2 AND status='streaming'",
                    params![id,group],
                ).map_err(|e|e.to_string())?;
            db::insert_run_event(tx, &id, "cancelled", REASON)?;
        }
        db::insert_run_event(tx, &id, "queue_terminated", REASON)?;
        crate::groups::review_context::release(tx, &id)?;
        changed = true;
    }
    changed |= tx
        .execute(
            "UPDATE content_campaigns SET status='failed',updated_at=?1,error_message=?2
             WHERE group_id=?3 AND status IN ('planning','writing')",
            params![db::now(), super::RETIRED, group],
        )
        .map_err(|e| e.to_string())?
        > 0;
    Ok(changed)
}
