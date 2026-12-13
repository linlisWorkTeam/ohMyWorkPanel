//! Durable administrator plans, one assignment and one return at a time.
pub(crate) mod protocol;
#[cfg(test)]
mod tests;
use super::{driver, service, store, Goal, GoalStatus, RoundVerdict};
use crate::db::AppResult;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalWork {
    pub plan: String,
    pub priority: String,
    pub history: Vec<GoalStep>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalStep {
    pub round_index: u32,
    pub plan: String,
    pub priority: String,
    pub action: String,
    pub member_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instruction: Option<String>,
    pub run_id: Option<String>,
    pub status: String,
    pub summary: Option<String>,
}

// The persistence model serializes GoalWork directly; only this public
// projection crosses an IPC or HTTP boundary.
pub(super) fn public<S: serde::Serializer>(
    work: &Option<GoalWork>,
    s: S,
) -> Result<S::Ok, S::Error> {
    let mut visible = work.clone();
    if let Some(w) = visible.as_mut() {
        for step in &mut w.history {
            step.instruction = None;
        }
    }
    visible.serialize(s)
}

pub(crate) fn worker_summary(text: &str) -> String {
    protocol::body(text)
}

pub(crate) fn current(g: &Goal) -> Option<&GoalStep> {
    g.work.as_ref()?.history.last()
}
pub(crate) fn priority(g: &Goal) -> &str {
    g.work.as_ref().map_or("normal", |w| w.priority.as_str())
}

const STALE: &str = "目标委派已失效，请由管理员重新评估。";

/// Both review and history projections use this. Treat all protocol detail as
/// data; never re-emit it as a command that could trigger a later dispatch.
pub(crate) fn summary(text: &str) -> String {
    if protocol::sensitive(text) {
        return protocol::body(text);
    }
    let mut body = protocol::body(text);
    if let Ok(Some(plan)) = protocol::read(text) {
        let choice = match plan.priority.as_str() {
            "high" => "优先",
            "low" => "靠后",
            _ => "同级",
        };
        let mut detail = format!("本轮计划（{choice}）{}", plan.plan);
        if plan.member_id.is_some() {
            let action = match plan.action.as_deref() {
                Some("retry") => "重试",
                Some("reassign") => "改派",
                _ => "委派",
            };
            detail.push_str(&format!("\n管理员提出{action}，请在目标页查看进度。"));
        }
        if !body.is_empty() {
            detail.push('\n');
            detail.push_str(&body);
        }
        body = detail;
    }
    if let Some(verdict) = driver::parse_verdict_marker(text) {
        if !body.is_empty() {
            body.push('\n');
        }
        body.push_str(match verdict {
            RoundVerdict::GoalMet => "管理员已提出终验申请。",
            RoundVerdict::Progress => "管理员已提交本轮进展。",
            RoundVerdict::Failed => "管理员报告失败。",
            RoundVerdict::NoProgress => "管理员请求暂停。",
        });
    }
    body.chars().take(2000).collect()
}

pub(crate) fn can_assign(c: &Connection, g: &Goal, member: &str) -> AppResult<bool> {
    Ok(!crate::groups::retirement::pending(c, member)? && available_worker(c, g, member)?)
}

/// A worker being removed can still finish an already claimed assignment.
pub(super) fn available_worker(c: &Connection, g: &Goal, member: &str) -> AppResult<bool> {
    if !crate::groups::rules::available(c, &g.group_id, member)? {
        return Ok(false);
    }
    c.query_row("SELECT EXISTS(SELECT 1 FROM groups g LEFT JOIN agent_profiles p ON p.member_id=?2
 WHERE g.id=?1 AND g.admin_member_id<>?2 AND g.archived=0 AND g.group_kind='project' AND g.is_system=0
 AND COALESCE(p.runtime_status,'unknown') NOT IN ('disabled','unavailable'))",
 rusqlite::params![g.group_id,member],|r|r.get(0)).map_err(|e|e.to_string())
}

fn remember(g: &mut Goal, step: GoalStep) {
    if let Some(b) = g.brief.as_mut() {
        b.plan.clone_from(&step.plan);
    }
    let w = g.work.get_or_insert_with(|| GoalWork {
        plan: String::new(),
        priority: String::new(),
        history: Vec::new(),
    });
    w.plan.clone_from(&step.plan);
    w.priority.clone_from(&step.priority);
    w.history.push(step);
}

fn rejected(c: &Connection, g: &Goal, tokens: u64, reason: &str) -> AppResult<Option<GoalStep>> {
    service::finish_round(
        c,
        g,
        RoundVerdict::NoProgress,
        reason,
        tokens,
        Vec::new(),
        Some(reason),
    )?;
    Ok(None)
}

pub(crate) fn administrator(
    c: &Connection,
    g: &Goal,
    text: &str,
    tokens: u64,
) -> AppResult<Option<GoalStep>> {
    let actor = service::validate_run(c, g)?;
    let mut fresh = service::snapshot(c, &g.id)?;
    if current(&fresh).is_some_and(|s| matches!(s.status.as_str(), "planned" | "running")) {
        return Err(STALE.into());
    }
    let plan = match protocol::read(text) {
        Ok(p) if !protocol::sensitive(text) => p,
        _ => return rejected(c, g, tokens, protocol::INVALID),
    };
    if let Some(plan) = plan {
        if plan.action.is_some() {
            return assign(c, &mut fresh, plan, tokens, actor.driver_member_id);
        }
        if driver::parse_verdict_marker(text).is_none() {
            return rejected(c, g, tokens, protocol::INVALID);
        }
        let step = GoalStep {
            round_index: g.rounds.len() as u32,
            plan: plan.plan,
            priority: plan.priority,
            action: "plan".into(),
            member_id: None,
            instruction: None,
            run_id: g.in_flight_run_id.clone(),
            status: "completed".into(),
            summary: Some(protocol::body(text)).filter(|s| !s.is_empty()),
        };
        remember(&mut fresh, step);
        store::save_goal_conn(c, &fresh)?;
    }
    let d = driver::judge_final(text);
    service::finish_round(
        c,
        g,
        d.verdict,
        &summary(text),
        tokens,
        d.evidence,
        d.reason,
    )?;
    Ok(None)
}

fn assign(
    c: &Connection,
    g: &mut Goal,
    p: protocol::Plan,
    tokens: u64,
    admin: String,
) -> AppResult<Option<GoalStep>> {
    let action = p.action.as_deref().ok_or(protocol::INVALID)?;
    let member = p.member_id.as_deref().ok_or(protocol::INVALID)?;
    let previous = current(g).filter(|s| {
        s.round_index as usize == g.rounds.len()
            && s.member_id.is_some()
            && matches!(s.status.as_str(), "completed" | "failed")
    });
    let failed = previous
        .filter(|s| s.status == "failed")
        .and_then(|s| s.member_id.as_deref());
    let allowed = match failed {
        Some(id) if id == member => action == "retry",
        Some(_) => action == "reassign",
        None => action == "assign",
    };
    if !allowed || !can_assign(c, g, member)? {
        return rejected(
            c,
            g,
            tokens,
            "委派对象或重试方式不符合本轮状态。请核实后重新推进。",
        );
    }
    let wait = previous.is_some() && g.require_approval_each_round;
    if wait {
        // The proposed next task belongs to the next round. Never dispatch
        // before the human has approved the current result.
        let conclusion = if failed.is_some() {
            "上项委派失败，管理员已调整计划。"
        } else {
            "管理员已复查上项结果并提出下一项。"
        };
        service::finish_round(
            c,
            g,
            RoundVerdict::Progress,
            conclusion,
            tokens,
            vec![],
            None,
        )?;
        *g = service::snapshot(c, &g.id)?;
        if g.status != GoalStatus::AwaitingApproval {
            return Ok(None);
        }
    } else {
        g.work_tokens = g.work_tokens.saturating_add(tokens);
    }
    let step = GoalStep {
        round_index: g.rounds.len() as u32,
        plan: p.plan,
        priority: p.priority,
        action: action.into(),
        member_id: p.member_id,
        instruction: p.instruction,
        run_id: None,
        status: "planned".into(),
        summary: None,
    };
    remember(g, step.clone());
    g.work_owner = Some((
        admin,
        crate::workflow::approval::generation(c, &g.group_id)?,
    ));
    store::save_goal_conn(c, g)?;
    Ok((!wait).then_some(step))
}

pub(crate) fn planned(c: &Connection, g: &Goal) -> AppResult<Option<GoalStep>> {
    let Some(step) = current(g).filter(|s| s.status == "planned") else {
        return Ok(None);
    };
    let actor = service::validate_run(c, g)?;
    let owner = (
        actor.driver_member_id,
        crate::workflow::approval::generation(c, &g.group_id)?,
    );
    let member = step.member_id.as_deref().ok_or(STALE)?;
    if g.work_owner.as_ref() != Some(&owner)
        || step.round_index as usize != g.rounds.len()
        || step.run_id.is_some()
        || !can_assign(c, g, member)?
    {
        return Err(STALE.into());
    }
    Ok(Some(step.clone()))
}

pub(crate) fn started(c: &Connection, g: &Goal, id: &str) -> AppResult<()> {
    let mut fresh = service::snapshot(c, &g.id)?;
    let step = planned(c, &fresh)?.ok_or(STALE)?;
    let queued=c.query_row("SELECT EXISTS(SELECT 1 FROM task_runs WHERE id=?1 AND group_id=?2 AND agent_member_id=?3
    AND status='queued' AND depth=0 AND parent_run_id IS NULL)",rusqlite::params![id,g.group_id,step.member_id],|r|r.get::<_,bool>(0)).map_err(|e|e.to_string())?;
    if !queued || fresh.generation != g.generation {
        return Err(STALE.into());
    }
    let step = last_mut(&mut fresh).ok_or(STALE)?;
    step.status = "running".into();
    step.run_id = Some(id.into());
    store::save_goal_conn(c, &fresh)
}

pub(crate) fn returned(
    c: &Connection,
    g: &Goal,
    id: &str,
    ok: bool,
    text: &str,
    tokens: u64,
) -> AppResult<()> {
    service::validate_run(c, g)?;
    let mut fresh = service::snapshot(c, &g.id)?;
    let step = last_mut(&mut fresh).ok_or(STALE)?;
    if step.status != "running" || step.run_id.as_deref() != Some(id) {
        return Err(STALE.into());
    }
    let body = worker_summary(text);
    let success = ok && !body.is_empty() && !protocol::sensitive(text);
    step.status = if success { "completed" } else { "failed" }.into();
    step.summary = Some(if body.is_empty() {
        "受托成员没有提供可公开的结果。".into()
    } else {
        body
    });
    fresh.work_tokens = fresh.work_tokens.saturating_add(tokens);
    fresh.work_owner = None;
    store::save_goal_conn(c, &fresh)
}

fn last_mut(g: &mut Goal) -> Option<&mut GoalStep> {
    g.work.as_mut()?.history.last_mut()
}

pub(super) fn cancel(g: &mut Goal) {
    g.work_owner = None;
    if let Some(step) = last_mut(g).filter(|s| matches!(s.status.as_str(), "planned" | "running")) {
        step.status = "cancelled".into();
        step.summary = Some("本次委派已取消，恢复后将由管理员重新检查。".into());
    }
}
