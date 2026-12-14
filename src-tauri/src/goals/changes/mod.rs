//! Proposed changes from ordinary chat. Only a human decision mutates the goal.
use super::{scheduler_adapter, service, store, work, Goal, GoalStatus};
use crate::db::{self, AppResult};
use crate::models::TaskRun;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangeInput {
    pub goal_id: String,
    pub decision_id: String,
    pub decision: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    pub criteria: String,
    pub constraints: String,
    pub plan: String,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub proposal: Option<Proposal>,
    pub history: Vec<Revision>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub decision_id: String,
    pub action: String,
    pub plan: String,
    pub objective: Option<String>,
    pub criteria: Option<String>,
    pub constraints: Option<String>,
    #[serde(default)]
    pub can_apply: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub action: String,
    pub objective: String,
    pub criteria: String,
    pub constraints: String,
    pub plan: String,
    pub at: i64,
}

mod authority;
mod protocol;
#[cfg(test)]
mod tests;
pub(crate) use authority::{capture, prompt};
pub(crate) use protocol::{control, preview};

fn brief(g: &Goal) -> Brief {
    g.brief.clone().unwrap_or_else(|| Brief {
        plan: g.work.as_ref().map(|w| w.plan.clone()).unwrap_or_default(),
        ..Brief::default()
    })
}

#[derive(Serialize, Deserialize)]
struct Offer {
    goal: String,
    run: String,
    request: String,
    proposal: Proposal,
}

fn key(id: &str) -> String {
    format!("goal.change.offer.{id}")
}

fn completed(c: &Connection, r: &TaskRun) -> AppResult<Option<String>> {
    if r.status != "completed" || r.review_status.as_deref().is_some_and(|s| s != "approved") {
        return Ok(None);
    }
    c.query_row(
        "SELECT content FROM messages WHERE id=?1 AND group_id=?2 AND sender_member_id=?3
    AND parent_run_id=?4 AND status='completed'",
        params![r.output_message_id, r.group_id, r.agent_member_id, r.id],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn valid(c: &Connection, g: &Goal) -> AppResult<Option<(Offer, authority::Grant)>> {
    let Some(raw) = db::get_setting_str(c, &key(&g.id))? else {
        return Ok(None);
    };
    let Ok(offer) = serde_json::from_str::<Offer>(&raw) else {
        return Ok(None);
    };
    if offer.goal != g.id {
        return Ok(None);
    }
    let Ok(run) = authority::task(c, &offer.run) else {
        return Ok(None);
    };
    let Some(grant) = authority::grant(c, &run)? else {
        return Ok(None);
    };
    if grant.request_id != offer.request || !grant.matches(c, g)? || completed(c, &run)?.is_none() {
        return Ok(None);
    }
    let issued=c.query_row("SELECT COUNT(*)=1 AND MIN(payload)=?2 FROM run_events WHERE run_id=?1 AND kind='goal_change_issued'",
    params![run.id,authority::receipt(&raw)],|r|r.get::<_,bool>(0)).map_err(|e|e.to_string())?;
    Ok(issued.then_some((offer, grant)))
}

pub(crate) fn pending(c: &Connection, g: &Goal) -> AppResult<bool> {
    Ok(valid(c, g)?.is_some())
}

pub(crate) fn invalidate(c: &Connection, id: &str) -> AppResult<()> {
    c.execute("DELETE FROM app_settings WHERE key=?1", [key(id)])
        .map_err(|e| e.to_string())?;
    db::set_setting_str(c, &format!("goal.change.revision.{id}"), &db::id())
}

pub(super) fn recover(c: &Connection) -> AppResult<()> {
    db::set_setting_str(c, "goal.change.epoch", &db::id())?;
    c.execute(
        "DELETE FROM app_settings WHERE key LIKE 'goal.change.offer.%'",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) fn project(c: &Connection, g: &mut Goal, user: Option<&str>) -> AppResult<()> {
    if let Some((mut offer, grant)) = valid(c, g)? {
        offer.proposal.can_apply = grant.user.as_deref() == user;
        let mut data = brief(g);
        data.proposal = Some(offer.proposal);
        g.brief = Some(data);
    }
    Ok(())
}

pub(crate) fn publish(c: &Connection, run: &TaskRun, text: &str) -> AppResult<Option<String>> {
    let Some(req) = protocol::parse(text) else {
        return Ok(None);
    };
    let actual = authority::task(c, &run.id)?;
    let Some(raw) = completed(c, &actual)? else {
        return Ok(None);
    };
    if crate::message_content::extract_channel_text(&raw, "final") != text {
        return Ok(None);
    }
    let Some(grant) = authority::grant(c, &actual)? else {
        return Ok(None);
    };
    if grant.request_id != req.request_id || !grant.candidates.contains_key(&req.goal_id) {
        return Ok(None);
    }
    if c.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='goal_change_issued')",
        [&run.id],
        |r| r.get::<_, bool>(0),
    )
    .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    let Ok(g) = service::snapshot(c, &req.goal_id) else {
        return Ok(None);
    };
    if !grant.matches(c, &g)?
        || pending(c, &g)?
        || (req.action == "resume" && g.status != GoalStatus::Paused)
    {
        return Ok(None);
    }
    for value in [
        Some(&req.plan),
        req.objective.as_ref(),
        req.criteria.as_ref(),
        req.constraints.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        if grant.candidates.keys().any(|id| value.contains(id)) {
            return Ok(None);
        }
    }
    let offer = Offer {
        goal: g.id.clone(),
        request: req.request_id,
        run: run.id.clone(),
        proposal: Proposal {
            decision_id: db::id(),
            action: req.action,
            plan: req.plan,
            objective: req.objective,
            constraints: req.constraints,
            criteria: req.criteria,
            can_apply: false,
        },
    };
    let raw = serde_json::to_string(&offer).map_err(|e| e.to_string())?;
    db::insert_run_event(c, &run.id, "goal_change_issued", &authority::receipt(&raw))?;
    db::set_setting_str(c, &key(&g.id), &raw)?;
    Ok(Some(preview(text)))
}

pub(super) fn decide(
    c: &Connection,
    g: &mut Goal,
    user: Option<&str>,
    input: &ChangeInput,
) -> AppResult<()> {
    const STALE: &str = "目标调整建议已过期，请重新提出。";
    let (offer, grant) = valid(c, g)?.ok_or(STALE)?;
    let p = offer.proposal;
    if input.goal_id != g.id || p.decision_id != input.decision_id {
        return Err(STALE.into());
    }
    if input.decision == "reject" {
        return invalidate(c, &g.id);
    }
    if input.decision != "apply" || user != grant.user.as_deref() {
        return Err("仅原请求人可确认该调整建议。".into());
    }
    let mut data = brief(g);
    data.history.push(Revision {
        action: p.action.clone(),
        objective: g.objective.clone(),
        criteria: data.criteria.clone(),
        constraints: data.constraints.clone(),
        plan: data.plan.clone(),
        at: db::now(),
    });
    match p.action.as_str() {
        "pause" | "revise" => {
            // Adopting a plan cannot turn a pending round vote into a resumable pause.
            if g.status != GoalStatus::AwaitingApproval {
                g.status = GoalStatus::Paused;
                g.pause_reason = Some("已按用户确认的计划暂停，恢复后将重新评估。".into());
            }
            g.acceptance = None;
            if let Some(value) = p.objective {
                g.objective = value
            }
            if let Some(value) = p.criteria {
                data.criteria = value
            }
            if let Some(value) = p.constraints {
                data.constraints = value
            }
        }
        "resume" if g.status == GoalStatus::Paused => {
            service::ensure_slot(c, g)?;
            g.start(db::now())?;
            g.web_user = user.map(str::to_string);
        }
        "abort" => g.abort_by_human()?,
        _ => return Err(STALE.into()),
    }
    data.plan = p.plan;
    g.brief = Some(data);
    g.generation = db::id();
    work::cancel(g);
    store::save_goal_conn(c, g)?;
    scheduler_adapter::retire(c, &g.id)?;
    invalidate(c, &g.id)
}
