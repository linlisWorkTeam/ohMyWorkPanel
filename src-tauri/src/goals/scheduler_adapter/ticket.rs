//! The scheduler creates these internal events, never the Agent or client.
use super::{assignment::Stage, clear, service, work, Goal, GoalStatus};
use crate::db::{self, AppResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Ticket {
    pub goal: String,
    pub run: String,
    pub web: bool,
    group: String,
    generation: String,
    admin_generation: String,
    round: usize,
    sender: String,
    admin: String,
    root: String,
    version: Option<String>,
    #[serde(default)]
    stage: Stage,
    #[serde(default)]
    priority: String,
}

pub(super) fn record(
    c: &Connection,
    g: &Goal,
    actor: service::GoalActor,
    root: &str,
    run: &str,
    stage: Stage,
) -> AppResult<()> {
    let ticket = Ticket {
        goal: g.id.clone(),
        run: run.into(),
        web: g.web_user.is_some(),
        group: g.group_id.clone(),
        generation: g.generation.clone(),
        admin_generation: crate::workflow::approval::generation(c, &g.group_id)?,
        round: g.rounds.len(),
        sender: actor.sender_member_id,
        admin: actor.driver_member_id,
        root: root.into(),
        version: g.version_id.clone(),
        stage,
        priority: work::priority(g).into(),
    };
    db::insert_run_event(
        c,
        run,
        "goal_round",
        &serde_json::to_string(&ticket).map_err(|e| e.to_string())?,
    )
}

/// Even a malformed receipt belongs to a Goal attempt. Keep it isolated,
/// retire it and release the queue without trusting a damaged payload.
pub(super) struct Attempt {
    pub run: String,
    pub goal: String,
    record: Option<Ticket>,
}

pub(super) fn read(c: &Connection, id: &str) -> AppResult<Option<Attempt>> {
    let row = c
        .query_row(
            "SELECT p.id,p.group_id,MIN(e.payload),COUNT(*) FROM task_runs t JOIN task_runs p
      ON p.id=t.id OR (p.id=t.parent_run_id AND p.group_id=t.group_id
        AND p.output_message_id=t.root_message_id AND EXISTS(
          SELECT 1 FROM run_events WHERE run_id=t.id AND kind='review_request'))
      JOIN run_events e ON e.run_id=p.id AND e.kind='goal_round' WHERE t.id=?1
      GROUP BY p.id,p.group_id",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((run, group, raw, count)) = row else {
        return Ok(None);
    };
    let record = serde_json::from_str::<Ticket>(&raw)
        .ok()
        .filter(|t| count == 1 && t.run == run && t.group == group);
    let goal = match &record {
        Some(t) => t.goal.clone(),
        None => c
            .query_row(
                "SELECT g.id FROM goals g JOIN app_settings a ON a.key='goal.inflight.'||g.id
          WHERE g.group_id=?1 AND a.value=?2",
                params![group, run],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or_default(),
    };
    Ok(Some(Attempt { run, goal, record }))
}

impl Attempt {
    pub(super) fn worker(&self) -> bool {
        self.record
            .as_ref()
            .is_some_and(|t| t.stage == Stage::Worker)
    }
    pub(super) fn executable(&self, c: &Connection, g: &Goal) -> AppResult<bool> {
        if !self.worker() {
            return Ok(true);
        }
        let (worker, _) = Stage::Worker.expected(g, &self.run, "")?;
        if crate::groups::retirement::pending(c, worker)?
            || !crate::groups::rules::can_receive(c, worker)?
        {
            let claimed: bool = c.query_row(
                "SELECT status IN ('running','completed','awaiting_review') FROM task_runs WHERE id=?1",
                [&self.run],
                |r| r.get(0),
            ).map_err(|e|e.to_string())?;
            if !claimed {
                return Ok(false);
            }
        }
        work::available_worker(c, g, worker)
    }
    pub(super) fn environment(&self) -> Option<bool> {
        self.record.as_ref().map(|r| r.web)
    }

    pub(super) fn validate(&self, c: &Connection) -> AppResult<Goal> {
        let t = self.record.as_ref().ok_or("目标轮次记录无效。")?;
        let g = service::snapshot(c, &t.goal)?;
        let actor = service::validate_run(c, &g)?;
        if g.in_flight_run_id.as_ref() != Some(&t.run)
            || t.group != g.group_id
            || t.generation != g.generation
            || t.round != g.rounds.len()
            || t.web != g.web_user.is_some()
            || t.admin != actor.driver_member_id
            || t.sender != actor.sender_member_id
            || t.admin_generation != crate::workflow::approval::generation(c, &g.group_id)?
            || (!t.priority.is_empty() && t.priority != work::priority(&g))
            || t.version != g.version_id
            || t.version != crate::groups::conversation::version(c, &g.group_id, &t.run)?
        {
            return Err("目标、版本或执行身份已变化。".into());
        }
        let (member, content) = t.stage.expected(&g, &t.run, &t.admin)?;
        let valid = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM task_runs t JOIN messages m
          ON t.root_message_id=m.id AND t.group_id=m.group_id
         WHERE t.id=?1 AND t.group_id=?2 AND m.id=?3 AND m.sender_member_id=?4
           AND t.agent_member_id=?5 AND t.parent_run_id IS NULL AND m.parent_run_id IS NULL
           AND m.status='completed' AND m.content=?6)",
                params![t.run, t.group, t.root, t.sender, member, content],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|e| e.to_string())?;
        if !valid {
            return Err("本轮执行身份或消息已失效。".into());
        }
        Ok(g)
    }

    pub(super) fn pause(&self, c: &Connection, reason: &str) -> AppResult<()> {
        if let Some(g) = super::store::load_goal_conn(c, &self.goal)? {
            // A resumed Goal always gets a fresh run id. A late callback
            // may clear its own reservation, never the next round's.
            if g.status == GoalStatus::Active && g.in_flight_run_id.as_ref() == Some(&self.run) {
                service::pause_invalid(c, &g, reason)?;
            }
        }
        clear(c, &self.goal, &self.run)
    }
}
