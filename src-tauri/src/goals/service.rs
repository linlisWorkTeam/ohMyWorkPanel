//! Shared transactions and lifecycle transitions for desktop and Web goals.
use super::changes;
use super::{
    scheduler_adapter, store, AcceptanceInput, CreateGoalInput, Goal, GoalBudget, GoalStatus,
    RoundOutcome, RoundVerdict, StopReason,
};
use crate::db::{self, id, now, open_db, AppResult};
use crate::groups::{guide_access, rules};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
mod controls;
pub(super) use controls::ensure_slot;
pub use controls::{apply, decide_acceptance, recover_on_startup, Action};

pub const MAX_OBJECTIVE_CHARS: usize = 2000;

/// Archive has already closed every live run in this group. Never follow an
/// obsolete in-flight handle into another group. Paused goals stay paused.
pub(crate) fn archive(c: &Connection, group: &str, active: &[String]) -> AppResult<()> {
    for goal_id in active {
        let mut g = snapshot(c, goal_id)?;
        if g.group_id != group
            || !matches!(
                g.status,
                GoalStatus::Active | GoalStatus::AwaitingApproval | GoalStatus::AwaitingAcceptance
            )
        {
            return Err("活动目标发生变化，请刷新后重新确认。".into());
        }
        g.abort_by_human()?;
        g.auto_advance = false;
        g.generation = id();
        super::work::cancel(&mut g);
        changes::invalidate(c, goal_id)?;
        store::save_goal_conn(c, &g)?;
    }
    c.execute("DELETE FROM app_settings WHERE key IN (SELECT 'goal.inflight.'||id FROM goals WHERE group_id=?1)",[group]).map_err(|e|e.to_string())?;
    Ok(())
}

pub(crate) fn can_manage_conn(c: &Connection, user: &str, group: &str) -> AppResult<bool> {
    if user.trim().is_empty() {
        return Ok(false);
    }
    let registered: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id=?1)",
            [user],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(registered
        && (db::is_admin_user(c, user)? || rules::creator(c, group, Some(user))?)
        && !db::group_archived(c, group).map_err(|_| "群不存在或不可访问。")?)
}

pub fn can_manage(path: &Path, user: &str, group: &str) -> AppResult<bool> {
    can_manage_conn(&open_db(path)?, user, group)
}

fn authorize(c: &Connection, user: Option<&str>, group: &str) -> AppResult<()> {
    guide_access::require_visible(c, group)?;
    if !can_manage_conn(c, user.unwrap_or("seed-user-root"), group)? {
        return Err("只有群主或平台管理员可以操作未归档群的目标。".into());
    }
    Ok(())
}

pub fn require_manage(path: &Path, user: &str, group: &str) -> AppResult<()> {
    authorize(&open_db(path)?, Some(user), group)
}

pub(super) fn require_project(c: &Connection, g: &Goal) -> AppResult<()> {
    let group = db::get_group(c, &g.group_id).map_err(|_| "群不存在或不可访问。".to_string())?;
    if group.group_kind != "project"
        || group.archived
        || group.is_system
        || guide_access::require_mutable(c, &group.id).is_err()
    {
        return Err("仅未归档的项目群可创建或推进目标。".into());
    }
    if let Some(version) = &g.version_id {
        if crate::workflow::versions::current(c, &group.id)?.as_ref() != Some(version) {
            return Err("目标绑定的版本已发布、已切换或不属于当前项目。".into());
        }
    }
    Ok(())
}

/// Never downgrade a Web goal to an unrestricted local process.
pub(super) fn check_runner(c: &Connection, web: bool, member: &str) -> AppResult<()> {
    if web && !cfg!(target_os = "linux") {
        let cli: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM members m JOIN agent_profiles p ON p.member_id=m.id
                 WHERE m.id=?1 AND m.kind='agent' AND p.adapter<>'mock')",
                [member],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if cli {
            return Err("网页运行本地 CLI 需要 Linux Runner，未派单。请使用 Linux 服务，或由本机管理员在桌面端确认同一项目与目标后启动。".into());
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalActor {
    pub driver_member_id: String,
    pub sender_member_id: String,
}

fn actor(c: &Connection, group: &str, user: Option<&str>) -> AppResult<GoalActor> {
    let g = db::get_group(c, group)?;
    let driver = g
        .admin_member_id
        .ok_or("请先设置群管理员 Agent，才能驱动目标。")?;
    if !crate::groups::admin::manager_identity(c, group, &driver)? {
        return Err("群管理员不是可用的 Agent，请重新设置。".into());
    }
    // A platform administrator may manage a group without being a member.
    // Only an own active sender may originate a billed round. Older desktop
    // projects may have an owner without an attached Web account.
    let sender=c.query_row("SELECT id FROM members WHERE group_id=?1 AND kind='user' AND is_active=1 AND roster_hidden=0
    AND (auth_user_id=COALESCE(?2,'seed-user-root') OR (?2 IS NULL AND id=?3 AND auth_user_id IS NULL))
    ORDER BY (auth_user_id IS NOT NULL) DESC, (id=?3) DESC, id LIMIT 1",
    params![group,user,g.owner_member_id],|r|r.get::<_,String>(0)).optional().map_err(|e|e.to_string())?
    .ok_or("该账号缺少本群的活跃用户成员，无法发送目标任务。")?;
    Ok(GoalActor {
        driver_member_id: driver,
        sender_member_id: sender,
    })
}

pub fn pick_goal_actor(path: &Path, group: &str) -> AppResult<GoalActor> {
    actor(&open_db(path)?, group, None)
}

pub(super) fn snapshot(c: &Connection, id: &str) -> AppResult<Goal> {
    store::load_goal_conn(c, id)?.ok_or_else(|| "目标不存在。".into())
}

fn current_active(c: &Connection, g: &Goal) -> AppResult<Goal> {
    let current = snapshot(c, &g.id)?;
    if g.status != GoalStatus::Active
        || current.status != GoalStatus::Active
        || current.group_id != g.group_id
        || current.generation != g.generation
        || current.version_id != g.version_id
        || current.web_user != g.web_user
        || current.rounds.len() != g.rounds.len()
    {
        return Err("目标状态或轮次已变化，请刷新。".into());
    }
    Ok(current)
}

pub(crate) fn validate_run(c: &Connection, g: &Goal) -> AppResult<GoalActor> {
    current_active(c, g)?;
    authorize(c, g.web_user.as_deref(), &g.group_id)?;
    require_project(c, g)?;
    controls::ensure_slot(c, g)?;
    actor(c, &g.group_id, g.web_user.as_deref())
}

pub(crate) fn pause_invalid(c: &Connection, g: &Goal, reason: &str) -> AppResult<()> {
    let mut current = current_active(c, g)?;
    current.pause()?;
    super::work::cancel(&mut current);
    current.generation = id();
    current.pause_reason = Some(reason.into());
    store::save_goal_conn(c, &current)
}

pub(crate) fn finish_round(
    c: &Connection,
    g: &Goal,
    verdict: RoundVerdict,
    summary: &str,
    tokens: u64,
    evidence: Vec<String>,
    reason: Option<&str>,
) -> AppResult<()> {
    validate_run(c, g)?;
    let mut current = snapshot(c, &g.id)?;
    let tokens = tokens.saturating_add(std::mem::take(&mut current.work_tokens));
    let outcome = current.record_observed(verdict, tokens, now(), summary.into(), evidence)?;
    if outcome == RoundOutcome::Paused {
        if let Some(text) = reason.filter(|s| !s.trim().is_empty()) {
            current.pause_reason = Some(text.into());
        }
    }
    store::save_round(c, &current)
}

pub fn create_as_manager(path: &Path, input: CreateGoalInput, user: &str) -> AppResult<Goal> {
    create(path, input, Some(user))
}
pub fn create_from_input(path: &Path, input: CreateGoalInput) -> AppResult<Goal> {
    create(path, input, None)
}

fn create(path: &Path, input: CreateGoalInput, user: Option<&str>) -> AppResult<Goal> {
    let group = input.group_id.trim();
    let objective = input.objective.trim();
    if group.is_empty() {
        return Err("groupId 必填".into());
    }
    if objective.is_empty() {
        return Err("目标不能为空。".into());
    }
    if objective.chars().count() > MAX_OBJECTIVE_CHARS {
        return Err(format!("目标过长（上限 {MAX_OBJECTIVE_CHARS} 字）"));
    }
    store::write(path, |c| {
        authorize(c, user, group)?;
        let mut goal = Goal::new(
            id(),
            group,
            objective,
            input.budget.unwrap_or_default(),
            now(),
        );
        goal.version_id = input.version_id;
        goal.require_approval_each_round = input.require_approval_each_round;
        goal.auto_advance = input.auto_advance;
        require_project(c, &goal)?;
        store::create_conn(c, &goal)?;
        snapshot(c, &goal.id)
    })
}

pub fn create_goal(
    path: &Path,
    group: &str,
    objective: &str,
    budget: GoalBudget,
    require_approval_each_round: bool,
) -> AppResult<Goal> {
    create_from_input(
        path,
        CreateGoalInput {
            group_id: group.into(),
            objective: objective.into(),
            budget: Some(budget),
            require_approval_each_round,
            auto_advance: false,
            version_id: None,
        },
    )
}

pub fn start_goal(path: &Path, id: &str) -> AppResult<Goal> {
    apply(path, id, None, Action::Start)
}
pub fn pause_goal(path: &Path, id: &str) -> AppResult<Goal> {
    apply(path, id, None, Action::Pause)
}
pub fn approve_goal(path: &Path, id: &str) -> AppResult<Goal> {
    apply(path, id, None, Action::Approve)
}
pub fn abort_goal(path: &Path, id: &str) -> AppResult<Goal> {
    apply(path, id, None, Action::Abort)
}
pub fn set_auto_advance(path: &Path, id: &str, on: bool) -> AppResult<Goal> {
    apply(path, id, None, Action::Auto(on))
}

#[cfg(test)]
pub fn record_round(
    path: &Path,
    id: &str,
    verdict: RoundVerdict,
    tokens: u64,
) -> AppResult<(Goal, RoundOutcome)> {
    store::write(path, |c| {
        let mut goal = snapshot(c, id)?;
        require_project(c, &goal)?;
        let outcome = goal.record_round(verdict, tokens, now())?;
        store::save_round(c, &goal)?;
        Ok((snapshot(c, id)?, outcome))
    })
}

pub fn get_goal_for(path: &Path, id: &str, user: Option<&str>) -> AppResult<Option<Goal>> {
    let mut c = open_db(path)?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    let mut result = store::load_goal_conn(&tx, id)?;
    if let Some(g) = result.as_mut() {
        guide_access::require_visible(&tx, &g.group_id)?;
        if let Some(user) = user {
            db::require_group_access(&tx, user, &g.group_id)?;
        }
        changes::project(&tx, g, user)?;
    }
    Ok(result)
}
pub fn list_goals_for(path: &Path, group: &str, user: Option<&str>) -> AppResult<Vec<Goal>> {
    if group.trim().is_empty() {
        return Err("groupId 必填".into());
    }
    store::select_goals(path, Some(group), user)
}
pub fn get_goal(path: &Path, id: &str) -> AppResult<Option<Goal>> {
    get_goal_for(path, id, None)
}
pub fn list_goals(path: &Path, group: &str) -> AppResult<Vec<Goal>> {
    if group.trim().is_empty() {
        return Err("groupId 必填".into());
    }
    list_goals_for(path, group, None)
}

#[cfg(test)]
mod tests;
