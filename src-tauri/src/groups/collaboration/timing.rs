//! Waiting belongs to the request, never to a scheduler thread. Every
//! mutation is performed under the caller's immediate write transaction.
use super::*;
use crate::groups::queue::QueueAction;
use std::collections::BTreeSet;

const INVALID: &str = "本次协作决定已过期或无权处理，请刷新后重试。";
const WAIT: i64 = 300_000;
const BACKOFF: i64 = 30_000;

pub(super) fn normal() -> String {
    "normal".into()
}
pub(super) fn first() -> u32 {
    1
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Timing {
    pub attempt: u32,
    // None and Some("normal") have the same position. Only None allows
    // the recipient to select the priority of this request.
    pub priority: Option<String>,
    pub next_retry_at: Option<i64>,
    pub decision_id: Option<String>,
}
impl Default for Timing {
    fn default() -> Self {
        Self {
            attempt: first(),
            priority: None,
            next_retry_at: None,
            decision_id: None,
        }
    }
}

impl Record {
    fn manual(&mut self) {
        self.status = "manual".into();
        self.timing.decision_id = Some(db::id());
        self.timing.next_retry_at = None;
    }
    pub(super) fn busy(&mut self, c: &Connection) -> AppResult<()> {
        db::insert_run_event(c, &self.target_run, "collab_busy", &self.id)?;
        if self.timing.attempt == 1 {
            self.status = "retrying".into();
            self.timing.next_retry_at = Some(db::now().saturating_add(BACKOFF));
        } else {
            self.manual();
        }
        Ok(())
    }
    pub(super) fn schedule(&mut self, c: &Connection, priority: String) -> AppResult<()> {
        db::insert_run_event(c, &self.target_run, "collab_schedule", &priority)?;
        self.timing.priority = Some(priority);
        self.replace(c, db::now(), false)
    }
    fn replace(&mut self, c: &Connection, now: i64, retry: bool) -> AppResult<()> {
        if retry {
            self.timing.attempt = self.timing.attempt.checked_add(1).ok_or(INVALID)?;
        }
        self.timing.next_retry_at = None;
        self.timing.decision_id = None;
        self.status = "pending".into();
        self.target_run = enqueue(c, &self.target, &self.question_id)?;
        // Set the new queue's clock to the actual trigger time. An offline
        // interval can consume a timeout once, never both in a single tick.
        c.execute(
            "UPDATE task_runs SET created_at=?2,phase_updated_at=?2 WHERE id=?1",
            params![self.target_run, now],
        )
        .map_err(|e| e.to_string())?;
        db::insert_run_event(
            c,
            &self.target_run,
            "collab_request",
            &self.envelope(false)?,
        )
    }
    fn retry_allowed(&self, c: &Connection) -> AppResult<bool> {
        if !self.valid(c).unwrap_or(false) {
            return Ok(false);
        }
        let run = completion::run_by_id(c, &self.target_run)?;
        if run.status == "cancelled" {
            return Ok(run.started_at.is_none()
                && run.output_message_id.is_none()
                && event(c, &run.id, "collab_timeout")?.as_deref() == Some(&self.id));
        }
        Ok(approved(c, &run)?
            && event(c, &run.id, "collab_busy")?.as_deref() == Some(&self.id)
            && matches!(
                protocol::decision(&completion::final_output(c, &run)?, &self.id),
                Some(protocol::Decision::Busy)
            ))
    }
}

pub(crate) fn holds(c: &Connection, group: &str) -> AppResult<bool> {
    for r in projection::entries(c, group)? {
        if r.grant.source.group == group
            && r.request.wait == "hold"
            && matches!(r.status.as_str(), "pending" | "retrying")
            && r.valid(c).unwrap_or(false)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn priority(c: &Connection, id: &str) -> AppResult<Option<String>> {
    let Some(r) = lifecycle::direct(c, id)? else {
        return Ok(None);
    };
    if r.target_run == id && r.status == "pending" {
        return Ok(Some(r.timing.priority.unwrap_or_else(normal)));
    }
    Ok(
        (r.followup.as_deref() == Some(id) && r.status == "accepted" && r.request.wait == "hold")
            .then(|| "resume".into()),
    )
}

// Read only collaboration journals. The database contains old plain-text
// settings as well as JSON. A timer must not deserialize an unrelated key.
const DUE:&str="SELECT r.id FROM app_settings s JOIN task_runs r
 ON r.id=CASE WHEN json_valid(s.value) THEN json_extract(s.value,'$.target_run') END
 WHERE s.key GLOB 'a2a.context.*' AND CASE WHEN json_valid(s.value) THEN
   json_extract(s.value,'$.grant.web')=?1 AND (
     (json_extract(s.value,'$.status')='retrying' AND json_extract(s.value,'$.timing.next_retry_at')<=?2)
     OR (json_extract(s.value,'$.status')='pending' AND r.status='queued'
       AND r.started_at IS NULL AND r.output_message_id IS NULL AND r.created_at<=?3))
 END";

pub(crate) fn due(c: &Connection, web: bool, now: i64) -> AppResult<bool> {
    c.query_row(
        &format!("SELECT EXISTS ({DUE})"),
        params![web, now, now.saturating_sub(WAIT)],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

// Also used by the claimant. A deadline reached between timer ticks must
// retire the old item before the scheduler can start the administrator.
pub(super) fn expire(c: &Connection, id: &str, web: bool, now: i64) -> AppResult<bool> {
    let Some(mut r) = lifecycle::direct(c, id)? else {
        return Ok(false);
    };
    if r.target_run != id || r.grant.web != web || r.status != "pending" {
        return Ok(false);
    }
    let changed=c.execute("UPDATE task_runs SET status='cancelled',phase='cancelled',phase_updated_at=?3,completed_at=?3
    WHERE id=?1 AND group_id=?2 AND status='queued' AND started_at IS NULL AND output_message_id IS NULL AND created_at<=?4",
    params![id,r.target.group,now,now.saturating_sub(WAIT)]).map_err(|e|e.to_string())?;
    if changed != 1 {
        return Ok(false);
    }
    db::insert_run_event(c, id, "cancelled", "{}")?;
    db::insert_run_event(c, id, "collab_timeout", &r.id)?;
    if !r.retry_allowed(c)? {
        r.status = "unavailable".into();
    } else if r.timing.attempt == 1 {
        r.replace(c, now, true)?;
    } else {
        r.manual();
    }
    r.persist(c, &r.target.group)?;
    Ok(true)
}

pub(crate) fn tick(c: &Connection, web: bool, now: i64) -> AppResult<Vec<String>> {
    let ids = c
        .prepare(DUE)
        .map_err(|e| e.to_string())?
        .query_map(params![web, now, now.saturating_sub(WAIT)], |row| {
            row.get(0)
        })
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<String>>>()
        .map_err(|e| e.to_string())?;
    let mut affected = BTreeSet::new();
    for id in ids {
        let Some(mut r) = lifecycle::direct(c, &id)? else {
            continue;
        };
        if r.target_run != id || r.grant.web != web {
            continue;
        }
        if r.status == "retrying" && r.timing.next_retry_at.is_some_and(|at| at <= now) {
            if r.timing.attempt == 1 && r.retry_allowed(c)? {
                r.replace(c, now, true)?;
            } else {
                r.status = "unavailable".into();
                r.timing.next_retry_at = None;
            }
            r.persist(c, &r.target.group)?;
        } else if !expire(c, &id, web, now)? {
            continue;
        }
        affected.insert(r.target.group);
        affected.insert(r.grant.source.group);
    }
    Ok(affected.into_iter().collect())
}

pub(crate) fn decide(c: &Connection, action: &QueueAction, web: bool) -> AppResult<()> {
    let id = action.run_id.as_deref().ok_or(INVALID)?;
    let ticket = action
        .decision_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or(INVALID)?;
    if action.order.is_some()
        || action.warning_id.is_some()
        || action.instruction.is_some()
        || action.agent_member_id.is_some()
    {
        return Err(INVALID.into());
    }
    let key = event(c, id, "collab_sent")?.ok_or(INVALID)?;
    let mut r = load(c, &key)?.ok_or(INVALID)?;
    if r.grant.run != id
        || r.grant.source.group != action.group_id
        || r.grant.web != web
        || r.status != "manual"
        || r.timing.decision_id.as_deref() != Some(ticket)
        || !r.retry_allowed(c)?
    {
        return Err(INVALID.into());
    }
    match action.action.as_str() {
        "collab_retry" => r.replace(c, db::now(), true)?,
        "collab_end" => {
            r.status = "ended".into();
            r.timing.decision_id = None;
        }
        _ => return Err(INVALID.into()),
    }
    db::insert_run_event(
        c,
        id,
        &action.action,
        &serde_json::json!({"decisionId":ticket,"requestId":r.id,"attempt":r.timing.attempt})
            .to_string(),
    )?;
    r.persist(c, &action.group_id)
}
