//! Ordinary user tasks need a decision before the scheduler can keep going.
//! The terminal state and the reason for the pause share a commit point.
use crate::db::{self, insert_run_event, is_ordinary_run, now, AppResult};
use crate::models::TaskRun;
use rusqlite::{params, Connection, TransactionBehavior};

pub(crate) fn fail(
    conn: &mut Connection,
    run_id: &str,
    error: &str,
) -> AppResult<Option<(TaskRun, bool)>> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let run = tx
        .query_row(
            &format!("{} WHERE id=?1", db::RUN_SELECT),
            [run_id],
            db::run_from_row,
        )
        .map_err(|e| e.to_string())?;
    if run.status != "running" {
        return Ok(None);
    }
    if crate::marketing::retirement::intercept(&tx, &run.group_id, run_id)? {
        super::retirement::settle(&tx, &run.group_id)?;
        tx.commit().map_err(|e| e.to_string())?;
        return Ok(None);
    }
    let ordinary = record_failure(&tx, &run, error)?;
    super::retirement::settle(&tx, &run.group_id)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(Some((run, ordinary)))
}

/// Check only before a new claim. A later failed environment probe must
/// neither stop a running worker nor discard its reply.
pub(crate) fn fail_unavailable(tx: &Connection, id: &str, member: &str) -> AppResult<bool> {
    match db::require_available_executor(tx, member) {
        Ok(()) => Ok(false),
        Err(reason) if reason == db::UNAVAILABLE => {
            let run = super::completion::run_by_id(tx, id)?;
            if run.status != "queued" || run.agent_member_id != member {
                return Err("任务状态已变化，请刷新。".into());
            }
            record_failure(tx, &run, &reason)?;
            Ok(true)
        }
        Err(reason) => Err(reason),
    }
}

fn record_failure(tx: &Connection, run: &TaskRun, error: &str) -> AppResult<bool> {
    let run_id = run.id.as_str();
    let ordinary = is_ordinary_run(tx, run_id)?;
    let isolated = super::collaboration::isolated(tx, run_id)?;
    let error = if crate::groups::knowledge::marked(tx, run_id)? {
        "项目知识维护失败，请检查权限和最新内容后重新发送请求。"
    } else if crate::goals::scheduler_adapter::related(tx, run_id)?
        || crate::goals::scheduler_adapter::intervention::granted(tx, run_id)?
    {
        crate::goals::scheduler_adapter::public_error(error)
    } else if isolated {
        "跨群协作未完成。"
    } else {
        error
    };
    let changed = tx.execute(
        "UPDATE task_runs SET status='failed',phase='failed',error_message=?1,completed_at=?2,phase_updated_at=?2
         WHERE id=?3 AND status=?4",
        params![error,now(),run_id,run.status],
    ).map_err(|e|e.to_string())?;
    if changed != 1 {
        return Err("任务状态已变化，无法标记失败。".into());
    }
    if let Some(message) = run
        .output_message_id
        .as_ref()
        .filter(|_| run.status == "running")
    {
        tx.execute(
            "UPDATE messages SET status='failed' WHERE id=?1 AND parent_run_id=?2",
            params![message, run_id],
        )
        .map_err(|e| e.to_string())?;
    }
    super::review_context::discard(tx, run_id)?;
    insert_run_event(tx, run_id, "failed", error)?;
    if isolated {
        close_private(tx, run)?;
    } else if ordinary
        && !crate::goals::scheduler_adapter::fail(tx, run_id, error)?
        && !super::rework::fallback(tx, run_id, "管理员决策执行失败。")?
    {
        insert_run_event(tx, run_id, "queue_pending", "{}")?;
        if tx.changes() != 1 {
            return Err("无法保留任务决策，请稍后重试。".into());
        }
    }
    Ok(ordinary)
}

fn close_private(c: &Connection, run: &TaskRun) -> AppResult<()> {
    super::collaboration::unavailable(c, &run.id)?;
    c.execute("UPDATE messages SET content='跨群协作未完成。' WHERE parent_run_id=?1 AND group_id=?2 AND id=?3",
        params![run.id,run.group_id,run.output_message_id]).map_err(|e|e.to_string())?;
    Ok(())
}

// A persisted remote dispatch belongs to its original provider even if a
// member's current profile now names a supported local tool.
pub(crate) fn require_executor(c: &Connection, id: &str, member: &str) -> AppResult<()> {
    if db::get_task_run_provider_dispatch_id(c, id)?.is_some() {
        return Err(crate::adapters::RETIRED.into());
    }
    db::require_supported_executor(c, member)
}

pub(crate) fn retire_unsupported(c: &Connection, id: &str, member: &str) -> AppResult<bool> {
    match require_executor(c, id, member) {
        Ok(()) => Ok(false),
        Err(error) if error == crate::adapters::RETIRED => {
            interrupt(c, id, is_ordinary_run(c, id)?, &error)?;
            Ok(true)
        }
        Err(error) => Err(error),
    }
}

fn interrupt(tx: &Connection, id: &str, ordinary: bool, reason: &str) -> AppResult<()> {
    let updated = tx.execute(
            "UPDATE task_runs SET status='interrupted',phase='interrupted',phase_updated_at=?1,completed_at=?1,
             error_message=?3 WHERE id=?2 AND status IN ('running','queued')",
            params![now(),id,reason],
        ).map_err(|e|e.to_string())?;
    if updated != 1 {
        return Err("任务状态已变化，无法中断。".into());
    }
    super::review_context::discard(tx, id)?;
    insert_run_event(tx, id, "interrupted", "{}")?;
    if super::collaboration::isolated(tx, id)? {
        let run = super::completion::run_by_id(tx, id)?;
        close_private(tx, &run)?;
    } else if ordinary
        && !crate::goals::scheduler_adapter::fail(
            tx,
            id,
            if reason == crate::adapters::RETIRED {
                reason
            } else {
                "上次目标任务意外中断，请确认后继续。"
            },
        )?
        && !super::rework::fallback(tx, id, "管理员决策因重启中断。")?
    {
        insert_run_event(tx, id, "queue_pending", "{}")?;
    }
    Ok(())
}

pub(crate) fn recover(conn: &Connection) -> AppResult<()> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    super::git_actions::recover(&tx)?;
    crate::marketing::retirement::recover(&tx)?;
    tx.execute(
        "UPDATE messages SET status='interrupted' WHERE status='streaming'
         AND group_id IN (SELECT id FROM groups WHERE archived=0)",
        [],
    )
    .map_err(|e| e.to_string())?;
    let interrupted = {
        let mut stmt = tx
            .prepare(
                "SELECT id,agent_member_id,status='running' FROM task_runs WHERE status IN ('running','queued')
                   AND group_id IN (SELECT id FROM groups WHERE archived=0)",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?
    };
    let ts = now();
    for (id, member, running) in interrupted {
        if retire_unsupported(&tx, &id, &member)? || !running {
            continue;
        }
        let ordinary = is_ordinary_run(&tx, &id)?;
        // A retiring chat worker has no user_dispatch event. Interrupt its
        // last run here so legacy recovery cannot erase or replay its output.
        if !ordinary && !super::retirement::pending(&tx, &member)? {
            continue;
        }
        let reason = if ordinary {
            "上次执行意外中断，请确认是否重试。"
        } else {
            "上次执行意外中断，执行成员已移除。"
        };
        interrupt(&tx, &id, ordinary, reason)?;
    }
    // Keep the existing restart contract for background workflows and legacy runs.
    // An unstarted ordinary task must retain its initial queue position and phase.
    tx.execute(
        "UPDATE task_runs SET status='queued', started_at=NULL, completed_at=NULL,
         output_message_id=NULL, phase='recovering', phase_updated_at=?1,
         error_message='recovered_after_restart'
         WHERE status IN ('queued','running') AND group_id IN (SELECT id FROM groups WHERE archived=0)
         AND NOT EXISTS (
           SELECT 1 FROM run_events WHERE run_id=task_runs.id
           AND kind IN ('user_dispatch','delegated','delegation_summary','review_request','review_decision','goal_round'))",
        [ts],
    )
    .map_err(|e| e.to_string())?;
    // A chat that was running when a member left can become queued again
    // through legacy recovery. Do not replay it on the member's behalf.
    super::queue::withdrawal::recover(&tx)?;
    super::retirement::recover(&tx)?;
    tx.commit().map_err(|e| e.to_string())
}

/// Desktop has no Web scheduler poll. Recover the gap between a committed
/// decision and its wakeup, without starting unrelated legacy work.
#[cfg(any(feature = "gui", test))]
pub(crate) fn desktop_wakeups(conn: &Connection) -> AppResult<Vec<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT t.group_id FROM task_runs t JOIN groups g ON g.id=t.group_id
         WHERE t.status='queued' AND g.archived=0",
        )
        .map_err(|e| e.to_string())?;
    let mut groups = Vec::new();
    for group in stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
    {
        let group = group.map_err(|e| e.to_string())?;
        if super::guide_access::require_visible(conn, &group).is_err() {
            continue;
        }
        if let Some((id, _)) = super::queue::next(conn, &group)? {
            // A chat/guide task may have been waiting behind a hold when
            // the app stopped. Its desktop grant is independent of project
            // queue markers. Legacy unbound background tasks stay dormant.
            let mode = super::collaboration::environment(conn, &id)?;
            if mode == Some(false) || (mode.is_none() && is_ordinary_run(conn, &id)?) {
                groups.push(group);
            }
        }
    }
    for group in super::git_actions::wakeups(conn, false)? {
        if !groups.contains(&group) {
            groups.push(group)
        }
    }
    Ok(groups)
}
