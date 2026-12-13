//! Each Goal advances through a single durable, nonblocking scheduler task.
//! The enqueue transaction and the final review transaction share the same
//! immutable round ticket. No polling or in-process reservation is required.

use super::{autopilot::AutopilotPolicy, changes, driver, service, store, work, Goal, GoalStatus};
use crate::db::{self, AppResult};
use crate::event_sender::EventSender;
use crate::models::TaskRun;
use crate::scheduler::SchedulerState;
use rusqlite::{params, Connection};
mod assignment;
pub(crate) mod intervention;
#[cfg(test)]
pub(crate) mod round_tests;
mod ticket;

fn key(goal_id: &str) -> String {
    format!("goal.inflight.{goal_id}")
}

pub(crate) fn in_flight(c: &Connection, goal_id: &str) -> AppResult<Option<String>> {
    db::get_setting_str(c, &key(goal_id))
}

/// Signal only attempts which were retired by a committed transaction.
/// A resume may already have scheduled a different attempt in the same group.
pub(crate) fn refresh(state: &SchedulerState, goal: &Goal) {
    if goal.status != GoalStatus::Active {
        let tokens = state
            .cancellations
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Ok(c) = db::open_db(&state.db_path) {
            for (id, token) in tokens {
                let retired=c.query_row("SELECT EXISTS(SELECT 1 FROM task_runs t WHERE t.id=?1
                    AND t.group_id=?2 AND t.status='cancelled'
                    AND EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='goal_retired'))",
                    params![id,goal.group_id],|r|r.get::<_,bool>(0)).unwrap_or(false);
                if retired {
                    token.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
        }
    }
    crate::groups::queue_access::refresh(state.clone(), goal.group_id.clone());
}

pub(crate) fn advance(state: &SchedulerState, id: &str, user: Option<&str>) -> AppResult<Goal> {
    enqueue(state, id, user, false)?.ok_or_else(|| "目标状态已变化，请刷新。".into())
}

pub(super) fn automatic(state: &SchedulerState, id: &str) -> AppResult<()> {
    enqueue(state, id, None, true).map(|_| ())
}

fn enqueue(
    state: &SchedulerState,
    id: &str,
    user: Option<&str>,
    automatic: bool,
) -> AppResult<Option<Goal>> {
    let web = matches!(&state.event_sender, EventSender::Web(_));
    let queued = store::write(&state.db_path, |c| {
        let goal = service::snapshot(c, id)?;
        // A pre-archive autopilot read may outlive the transaction that
        // selected this goal. Leave residual work on legacy archives for
        // explicit confirmation in the restore transaction.
        if db::group_archived(c, &goal.group_id)? {
            return if automatic {
                Ok(None)
            } else {
                Err("归档群不能推进目标。".into())
            };
        }
        if automatic {
            if !goal.auto_advance
                || goal.status != GoalStatus::Active
                || goal.in_flight_run_id.is_some()
                || goal.web_user.is_some() != web
                || changes::pending(c, &goal)?
                || goal.rounds.last().is_some_and(|r| {
                    db::now().saturating_sub(r.finished_at) < AutopilotPolicy::default().cooldown_ms
                })
            {
                return Ok(None);
            }
        } else {
            if web != user.is_some()
                || !service::can_manage_conn(c, user.unwrap_or("seed-user-root"), &goal.group_id)?
            {
                return Err("仅群主或平台管理员可推进目标。".into());
            }
            if goal.status != GoalStatus::Active || goal.in_flight_run_id.is_some() {
                return Err("目标尚未启动或已有一轮正在处理。".into());
            }
            if goal.web_user.as_deref() != user {
                return Err("请由目标启动者推进，或先暂停再由本人恢复。".into());
            }
        }
        assignment::begin(c, &goal)?;
        if let Some(run) = in_flight(c, id)? {
            if automatic {
                db::insert_run_event(c, &run, "goal_auto", "{}")?;
            } else {
                changes::invalidate(c, id)?;
            }
        }
        service::snapshot(c, id).map(Some)
    })?;
    if let Some(goal) = &queued {
        refresh(state, goal);
        if goal.status != GoalStatus::Active {
            return Err(goal
                .pause_reason
                .clone()
                .unwrap_or_else(|| "无法推进，目标已暂停。".into()));
        }
    }
    Ok(queued)
}

fn clear(c: &Connection, goal: &str, id: &str) -> AppResult<()> {
    c.execute(
        "DELETE FROM app_settings WHERE key=?1 AND value=?2",
        params![key(goal), id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Called inside the lifecycle transition, including cold startup.
pub(crate) fn retire(c: &Connection, goal_id: &str) -> AppResult<()> {
    let Some(id) = in_flight(c, goal_id)? else {
        return Ok(());
    };
    if ticket::read(c, &id)?.is_some_and(|t| t.goal == goal_id && t.run == id) {
        retire_attempt(c, &id)?;
    }
    clear(c, goal_id, &id)
}

fn retire_attempt(c: &Connection, run: &str) -> AppResult<()> {
    let mut stmt=c.prepare("UPDATE task_runs SET status='cancelled',phase='cancelled',completed_at=?2,
          phase_updated_at=?2,review_status=CASE WHEN review_status='pending' THEN 'rejected' ELSE review_status END
        WHERE status IN ('running','queued','awaiting_review') AND (id=?1 OR
            (parent_run_id=?1 AND group_id=(SELECT group_id FROM task_runs WHERE id=?1)
             AND EXISTS(SELECT 1 FROM run_events WHERE run_id=task_runs.id AND kind='review_request')))
        RETURNING id,group_id").map_err(|e|e.to_string())?;
    let retired = stmt
        .query_map(params![run, db::now()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for (id, _) in &retired {
        c.execute(
            "UPDATE messages SET status='cancelled' WHERE parent_run_id=?1 AND status='streaming'",
            [id],
        )
        .map_err(|e| e.to_string())?;
        crate::groups::review_context::release(c, id)?;
        db::insert_run_event(c, id, "goal_retired", "{}")?;
    }
    // A Goal and its review requests belong to the same group.
    if let Some((_, group)) = retired.first() {
        crate::groups::retirement::settle(c, group)?;
    }
    Ok(())
}

pub(crate) fn marked(c: &Connection, id: &str) -> AppResult<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='goal_round')",
        [id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn related(c: &Connection, id: &str) -> AppResult<bool> {
    Ok(ticket::read(c, id)?.is_some())
}

pub(crate) fn environment(c: &Connection, id: &str) -> AppResult<Option<bool>> {
    Ok(ticket::read(c, id)?.and_then(|t| t.environment()))
}

pub(crate) fn ready(c: &Connection, id: &str) -> AppResult<bool> {
    let Some(ticket) = ticket::read(c, id)? else {
        return Ok(true);
    };
    if let Ok(g) = ticket.validate(c) {
        if ticket.executable(c, &g)? {
            return Ok(true);
        }
        retire_attempt(c, &ticket.run)?;
        assignment::respond(
            c,
            &g,
            &ticket.run,
            false,
            "受托成员已失效，本次委派未完成。",
        )?;
        return Ok(false);
    }
    ticket.pause(c, "目标、权限、版本或管理员已变化，请确认后继续。")?;
    retire_attempt(c, &ticket.run)?;
    Ok(false)
}

/// Repeat validation when constructing the isolated prompt, after claim.
pub(crate) fn before_execution(c: &Connection, id: &str) -> AppResult<bool> {
    let Some(ticket) = ticket::read(c, id)? else {
        return Ok(false);
    };
    let goal = ticket.validate(c)?;
    if !ticket.executable(c, &goal)? {
        return Err("受托成员已不可用。".into());
    }
    Ok(true)
}

/// Match the private instruction that will actually be executed, never
/// a visible placeholder or the prompt's own workflow control examples.
pub(crate) fn instruction(c: &Connection, id: &str) -> AppResult<Option<String>> {
    let Some(ticket) = ticket::read(c, id)?.filter(|t| t.run == id) else {
        return Ok(None);
    };
    let g = ticket.validate(c)?;
    if ticket.worker() {
        assignment::instruction(&g, id).map(Some)
    } else {
        Ok(Some(g.objective))
    }
}

pub(crate) fn prompt(c: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    let Some(ticket) = ticket::read(c, &run.id)? else {
        return Ok(None);
    };
    let goal = ticket.validate(c)?;
    if !ticket.executable(c, &goal)? {
        return Err("受托成员已不可用。".into());
    }
    if ticket.run != run.id {
        return Ok(None);
    }
    let instruction = if ticket.worker() {
        assignment::worker_prompt(&goal, &run.id)?
    } else {
        driver::administrator_prompt(c, &goal)?
    };
    Ok(Some(instruction))
}

pub(crate) fn fail(c: &Connection, id: &str, reason: &str) -> AppResult<bool> {
    let Some(ticket) = ticket::read(c, id)? else {
        return Ok(false);
    };
    if ticket.run == id {
        // An explicit user stop or restart pauses the Goal. Failed execution
        // and rejected work instead require an explicit manager decision.
        if ticket.worker()
            && c.query_row(
                "SELECT status IN ('failed','changes_requested') FROM task_runs WHERE id=?1",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|e| e.to_string())?
        {
            if let Ok(goal) = ticket.validate(c) {
                assignment::respond(c, &goal, id, false, reason)?;
                return Ok(true);
            }
        }
        ticket.pause(c, reason)?;
    } else {
        // Retiring a superseded review after a manual decision must not
        // override the already recorded verdict.
        c.execute(
            "UPDATE task_runs SET reviewer_member_id=NULL,error_message='审查未完成，请人工处理。'
         WHERE id=?1 AND status='awaiting_review' AND review_status='pending'",
            [&ticket.run],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(true)
}

pub(crate) fn publish(c: &Connection, run: &TaskRun, text: &str) -> AppResult<bool> {
    let Some(ticket) = ticket::read(c, &run.id)? else {
        return Ok(false);
    };
    if ticket.run != run.id {
        return Ok(true);
    }
    let Ok(goal) = ticket.validate(c) else {
        ticket.pause(c, "目标、权限、版本或管理员已变化，未采用本轮结果。")?;
        return Ok(true);
    };
    if run.status != "completed"
        || run
            .review_status
            .as_deref()
            .is_some_and(|s| s != "approved")
    {
        return Err("目标尚未完成审查。".into());
    }
    if ticket.worker() {
        if ticket.executable(c, &goal)? {
            assignment::respond(c, &goal, &run.id, true, text)?;
        } else {
            assignment::respond(c, &goal, &run.id, false, "受托人已失效，本次结果未采用。")?;
        }
    } else {
        assignment::administrator(c, &goal, &run.id, text)?;
    }
    Ok(true)
}

/// Reviewers see the readable proposal, without promoting an assignee's
/// untrusted completion marker to a manager decision.
pub(crate) fn review_input(c: &Connection, id: &str, text: &str) -> AppResult<Option<String>> {
    let Some(attempt) = ticket::read(c, id)? else {
        return Ok(None);
    };
    Ok(Some(if attempt.worker() || id == attempt.run {
        work::worker_summary(text)
    } else {
        work::summary(text)
    }))
}

/// Only settled final prose and readable plans are public. Keep streaming
/// fragments out of both the live channel and incremental history queries.
pub(crate) fn public(c: &Connection, id: &str, text: &str) -> AppResult<Option<String>> {
    let Some(attempt) = ticket::read(c, id)? else {
        return intervention::public(c, id, text);
    };
    let status = c
        .query_row("SELECT status FROM task_runs WHERE id=?1", [id], |r| {
            r.get::<_, String>(0)
        })
        .map_err(|e| e.to_string())?;
    Ok(Some(match status.as_str() {
        "completed" | "awaiting_review" | "changes_requested" => {
            if attempt.worker() || attempt.run != id {
                work::worker_summary(text)
            } else {
                work::summary(text)
            }
        }
        "running" | "queued" => "正在处理目标任务。".into(),
        _ => "本次目标任务未完成。".into(),
    }))
}

/// A failed provider may include a raw command, HTTP response or local path.
/// Return a useful category to the manager, never the original diagnostic.
pub(crate) fn public_error(error: &str) -> &'static str {
    let value = error.to_lowercase();
    if ["401", "403", "鉴权", "权限", "api key"]
        .iter()
        .any(|k| value.contains(k))
    {
        "执行身份或权限无效。"
    } else if value.contains("429") || value.contains("限流") {
        "服务限流，请稍后再试。"
    } else if ["timed out", "timeout", "超时"]
        .iter()
        .any(|k| value.contains(k))
    {
        "任务执行超时。"
    } else if ["连接失败", "connect", "503"]
        .iter()
        .any(|k| value.contains(k))
    {
        "执行服务连接失败。"
    } else {
        "目标任务执行失败，请核实运行环境。"
    }
}
