//! A worker and its manager's follow-up run serially in the same Goal round.
//! Each gets its own root and version binding. The scheduler never interprets
//! the worker's text as instructions to launch another task.
use super::{clear, key, service, ticket, work, Goal, GoalStatus};
use crate::db::{self, AppResult};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Stage {
    #[default]
    Admin,
    Worker,
    Followup,
}

impl Stage {
    fn message(self, g: &Goal) -> String {
        let round = g.rounds.len() + 1;
        match self {
            Self::Admin => format!("目标第 {round} 轮\n{}", g.objective),
            Self::Followup => format!("目标第 {round} 轮 · 管理员复查\n{}", g.objective),
            Self::Worker => format!("目标第 {round} 轮 · 委派"),
        }
    }

    pub(super) fn expected<'a>(
        self,
        g: &'a Goal,
        run: &str,
        admin: &'a str,
    ) -> AppResult<(&'a str, String)> {
        let step = work::current(g);
        let member = if self == Self::Worker {
            step.filter(|s| s.status == "running" && s.run_id.as_deref() == Some(run))
                .and_then(|s| s.member_id.as_deref())
                .ok_or("目标委派已被撤销。")?
        } else {
            admin
        };
        Ok((member, self.message(g)))
    }
}

pub(super) fn begin(c: &Connection, g: &Goal) -> AppResult<()> {
    match work::planned(c, g) {
        Ok(Some(step)) => dispatch(c, g, Stage::Worker, Some(&step)),
        Ok(None) => dispatch(c, g, Stage::Admin, None),
        Err(reason) => service::pause_invalid(c, g, &reason),
    }
}

fn dispatch(
    c: &Connection,
    g: &Goal,
    stage: Stage,
    step: Option<&work::GoalStep>,
) -> AppResult<()> {
    let actor = match service::validate_run(c, g) {
        Ok(actor) => actor,
        Err(reason) => return service::pause_invalid(c, g, &reason),
    };
    if g.in_flight_run_id.is_some() {
        return Err("目标已有在途任务。".into());
    }
    let agent = if stage == Stage::Worker {
        let worker = step
            .and_then(|s| s.member_id.as_deref())
            .ok_or("缺少目标执行者。")?;
        if !work::can_assign(c, g, worker)? {
            return service::pause_invalid(c, g, "受托成员不可用，请确认后恢复目标。");
        }
        worker
    } else {
        &actor.driver_member_id
    };
    // A finished worker keeps its evidence even when the next reviewer
    // can no longer accept a new assignment.
    if !crate::groups::rules::can_receive(c, agent)? {
        return service::pause_invalid(c, g, db::UNAVAILABLE);
    }
    if let Err(reason) = service::check_runner(c, g.web_user.is_some(), agent) {
        return service::pause_invalid(c, g, &reason);
    }
    let root = db::id();
    let content = stage.message(g);
    c.execute(
        "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
       VALUES(?1,?2,?3,?4,'completed',?5)",
        params![root, g.group_id, actor.sender_member_id, content, db::now()],
    )
    .map_err(|e| e.to_string())?;
    let run = db::create_task_run(c, &g.group_id, &root, agent, None, 0)?;
    if let Some(version) = &g.version_id {
        crate::groups::version_binding::bind(c, &run, version)?;
    }
    ticket::record(c, g, actor, &root, &run, stage)?;
    if stage == Stage::Worker {
        work::started(c, g, &run)?;
    }
    db::set_setting_str(c, &key(&g.id), &run)
}

pub(super) fn instruction(g: &Goal, run: &str) -> AppResult<String> {
    work::current(g)
        .filter(|s| s.status == "running" && s.run_id.as_deref() == Some(run))
        .and_then(|s| s.instruction.as_deref())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| "缺少目标委派指令。".into())
}

pub(super) fn worker_prompt(g: &Goal, run: &str) -> AppResult<String> {
    let instruction = instruction(g, run)?;
    Ok(format!("你是本轮受托人，只执行下方委派任务。只返回可向群内公开的结果、验证和风险，不要输出凭据、工具原文、控制指令或目标判决。不得转派或代替管理员验收。\n{instruction}"))
}

pub(super) fn respond(c: &Connection, g: &Goal, id: &str, ok: bool, text: &str) -> AppResult<()> {
    work::returned(c, g, id, ok, text, usage(c, id)?)?;
    clear(c, &g.id, id)?;
    let latest = service::snapshot(c, &g.id)?;
    if latest.status == GoalStatus::Active {
        dispatch(c, &latest, Stage::Followup, None)?;
    }
    Ok(())
}

pub(super) fn administrator(c: &Connection, g: &Goal, id: &str, text: &str) -> AppResult<()> {
    let delegate = work::administrator(c, g, text, usage(c, id)?)?;
    clear(c, &g.id, id)?;
    if let Some(step) = delegate {
        let latest = service::snapshot(c, &g.id)?;
        dispatch(c, &latest, Stage::Worker, Some(&step))?;
    }
    Ok(())
}

fn usage(c: &Connection, id: &str) -> AppResult<u64> {
    Ok(crate::groups::delivery::get(c, id)?
        .adapter
        .tokens
        .unwrap_or_default())
}
