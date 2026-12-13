//! Each Goal advances through a single durable, nonblocking scheduler task.
//! The enqueue transaction and the final review transaction share the same
//! immutable round ticket. No polling or in-process reservation is required.

use super::{autopilot::AutopilotPolicy, driver, service, store, Goal, GoalStatus};
use crate::db::{self, AppResult};
use crate::event_sender::EventSender;
use crate::models::TaskRun;
use crate::scheduler::SchedulerState;
use rusqlite::{params, Connection};
#[cfg(test)]
pub(crate) mod round_tests;
mod ticket;

fn message(goal: &Goal) -> String {
    format!("目标第 {} 轮\n{}", goal.rounds.len() + 1, goal.objective)
}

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
        if automatic {
            if !goal.auto_advance
                || goal.status != GoalStatus::Active
                || goal.in_flight_run_id.is_some()
                || goal.web_user.is_some() != web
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
        match service::validate_run(c, &goal) {
            Err(reason) => service::pause_invalid(c, &goal, &reason)?,
            Ok(actor) => {
                let root = db::id();
                let content = message(&goal);
                c.execute(
                    "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
                  VALUES(?1,?2,?3,?4,'completed',?5)",
                    params![
                        root,
                        goal.group_id,
                        actor.sender_member_id,
                        content,
                        db::now()
                    ],
                )
                .map_err(|e| e.to_string())?;
                let run = db::create_task_run(
                    c,
                    &goal.group_id,
                    &root,
                    &actor.driver_member_id,
                    None,
                    0,
                )?;
                if let Some(version) = &goal.version_id {
                    crate::groups::version_binding::bind(c, &run, version)?;
                }
                ticket::record(c, &goal, actor, &root, &run)?;
                db::set_setting_str(c, &key(id), &run)?;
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
        RETURNING id").map_err(|e|e.to_string())?;
    let retired = stmt
        .query_map(params![run, db::now()], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for id in retired {
        c.execute(
            "UPDATE messages SET status='cancelled' WHERE parent_run_id=?1 AND status='streaming'",
            [&id],
        )
        .map_err(|e| e.to_string())?;
        crate::groups::review_context::release(c, &id)?;
        db::insert_run_event(c, &id, "goal_retired", "{}")?;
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
    if ticket.validate(c).is_ok() {
        return Ok(true);
    }
    ticket.pause(c, "目标、权限、版本或管理员已变化，请确认后继续。")?;
    retire_attempt(c, &ticket.run)?;
    Ok(false)
}

/// Repeat validation when constructing the isolated prompt, after claim.
pub(crate) fn prompt(c: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    let Some(ticket) = ticket::read(c, &run.id)? else {
        return Ok(None);
    };
    let goal = ticket.validate(c)?;
    Ok((ticket.run == run.id).then(|| driver::build_round_prompt(&goal)))
}

pub(crate) fn fail(c: &Connection, id: &str, reason: &str) -> AppResult<bool> {
    let Some(ticket) = ticket::read(c, id)? else {
        return Ok(false);
    };
    if ticket.run == id {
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
    let decision = driver::judge_final(text);
    let tokens = crate::groups::delivery::get(c, &run.id)?
        .adapter
        .tokens
        .unwrap_or_default();
    let summary: String = text.trim().chars().take(2000).collect();
    service::finish_round(
        c,
        &goal,
        decision.verdict,
        &summary,
        tokens,
        decision.evidence,
        decision.reason,
    )?;
    clear(c, &goal.id, &run.id)?;
    Ok(true)
}
