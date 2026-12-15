//! Human decisions and startup recovery share a writer lock with dispatch.
use super::*;

pub enum Action {
    Start,
    Pause,
    Approve,
    Abort,
    Auto(bool),
    Decide(AcceptanceInput),
    Change(changes::ChangeInput),
}

pub(in crate::goals) fn ensure_slot(c: &Connection, g: &Goal) -> AppResult<()> {
    let busy: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM goals WHERE group_id=?1 AND id<>?2
    AND status IN ('active','awaiting_approval','awaiting_acceptance'))",
            params![g.group_id, g.id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if busy {
        return Err("本群已有运行中、待批准或待终验的目标。".into());
    }
    Ok(())
}

pub fn apply(path: &Path, goal_id: &str, user: Option<&str>, action: Action) -> AppResult<Goal> {
    store::write(path, |c| {
        let mut g = snapshot(c, goal_id)?;
        authorize(c, user, &g.group_id)?;
        if g.status.is_terminal() {
            return Err("目标已结束。".into());
        }
        if !matches!(action, Action::Abort) {
            // Authorization has rejected all actions on archived groups. Chat
            // and guide groups still allow retiring a legacy goal.
            let group = db::get_group(c, &g.group_id)?;
            if group.group_kind != "project" || group.is_system {
                return Err("仅未归档的项目群可推进目标。".into());
            }
            guide_access::require_mutable(c, &g.group_id)?;
        }
        match action {
            Action::Abort => g.abort_by_human()?,
            Action::Pause => g.pause()?,
            Action::Start | Action::Approve => {
                require_project(c, &g)?;
                if let Some(admin) = db::get_group(c, &g.group_id)?.admin_member_id {
                    if !crate::groups::admin::manager_identity(c, &g.group_id, &admin)? {
                        return Err("当前项目管理员不可用，请先指定本群的 CLI Agent。".into());
                    }
                    check_runner(c, user.is_some(), &admin)?;
                    if user.is_none() && g.web_user.is_some() {
                        // A desktop decision must have its own sender, never borrow the Web identity.
                        actor(c, &g.group_id, None)?;
                    }
                }
                ensure_slot(c, &g)?;
                if matches!(action, Action::Start) {
                    g.start(now())?
                } else {
                    g.approve()?
                }
                g.web_user = user.map(str::to_owned);
            }
            Action::Auto(on) => {
                if on {
                    require_project(c, &g)?;
                    if g.status == GoalStatus::Active && g.web_user.as_deref() != user {
                        return Err(
                            "目标由其他账号或环境启动。请先暂停并由本人恢复，再启用自动推进。"
                                .into(),
                        );
                    }
                }
                g.auto_advance = on;
            }
            Action::Change(ref input) => {
                changes::decide(c, &mut g, user, input)?;
                return snapshot(c, goal_id);
            }
            Action::Decide(ref input) => decide(c, &mut g, user, input)?,
        }
        if !matches!(action, Action::Auto(_)) {
            g.generation = id();
        }
        if matches!(action, Action::Pause | Action::Abort) {
            super::super::work::cancel(&mut g);
        }
        changes::invalidate(c, goal_id)?;
        store::save_goal_conn(c, &g)?;
        if matches!(action, Action::Pause | Action::Abort) {
            scheduler_adapter::retire(c, goal_id)?;
        }
        snapshot(c, goal_id)
    })
}

fn decide(
    c: &Connection,
    g: &mut Goal,
    user: Option<&str>,
    input: &AcceptanceInput,
) -> AppResult<()> {
    let pending = g.acceptance.as_ref().ok_or("目标没有待验收的证据。")?;
    if g.status != GoalStatus::AwaitingAcceptance
        || input.goal_id != g.id
        || pending.decision_id != input.decision_id
        || input.decision_id.is_empty()
        || !super::super::valid_evidence(&pending.evidence)
        || !g.rounds.last().is_some_and(|r| {
            r.index == pending.round_index
                && r.verdict == RoundVerdict::GoalMet
                && r.evidence == pending.evidence
        })
    {
        return Err("终验请求已过期，请刷新。".into());
    }
    match input.decision.as_str() {
        "accept" => {
            require_project(c, g)?;
            g.status = GoalStatus::Completed;
            g.stop_reason = Some(StopReason::GoalMet);
        }
        "return" => {
            g.status = GoalStatus::Paused;
            g.pause_reason = Some("用户已退回终验，请核实后继续。".into());
        }
        _ => return Err("请选择通过或退回。".into()),
    }
    let audit = serde_json::json!({"goalId":g.id,"groupId":g.group_id,"versionId":g.version_id,"acceptance":pending,"decision":input.decision,"userId":user.unwrap_or("seed-user-root"),"at":now()});
    c.execute(
        "INSERT INTO app_settings(key,value) VALUES(?1,?2)",
        params![
            format!("goal.decision.{}", pending.decision_id),
            audit.to_string()
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn decide_acceptance(path: &Path, input: &AcceptanceInput) -> AppResult<Goal> {
    apply(path, &input.goal_id, None, Action::Decide(input.clone()))
}

pub fn recover_on_startup(path: &Path) -> AppResult<()> {
    store::write(path, |c| {
        changes::recover(c)?;
        let mut stmt = c
            .prepare("SELECT id FROM goals WHERE status='active' AND group_id NOT IN (SELECT id FROM groups WHERE archived<>0)")
            .map_err(|e| e.to_string())?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(stmt);
        for goal_id in ids {
            let goal = snapshot(c, &goal_id)?;
            pause_invalid(c, &goal, "应用已重新启动，目标已暂停，请确认后继续。")?;
            scheduler_adapter::retire(c, &goal_id)?;
        }
        Ok(())
    })
}
