//! Explicit, actor-bound inter-group A2A requests.
pub(super) mod archive;
mod authority;
mod evidence;
mod lifecycle;
mod nesting;
mod projection;
mod protocol;
mod route;
#[cfg(test)]
mod tests;
mod timing;

use super::completion;
use crate::{
    db::{self, AppResult},
    models::TaskRun,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub(super) use authority::grant;
use authority::{approved, Endpoint, Grant};
pub(crate) use lifecycle::{environment, instructions, isolated, retire_invalid, unavailable};
pub(crate) use projection::{cards, peers, public, review_text, wakeups};
pub(super) use protocol::control;
pub(crate) use timing::{decide, due, holds, priority, tick};

pub(super) fn context_summary(text: &str) -> Option<&'static str> {
    if !text.contains("!collab") {
        return None;
    }
    if protocol::reply_line(text) {
        return Some("跨群协作答复。");
    }
    protocol::request(text)
        .is_some()
        .then_some("跨群协作请求。")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    pub message_id: String,
    pub direction: String,
    pub peer_name: String,
    pub scope: String,
    pub question: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default = "protocol::yield_mode")]
    pub wait_mode: String,
    #[serde(default)]
    pub holding: bool,
    #[serde(default = "timing::normal")]
    pub priority: String,
    #[serde(default = "timing::first")]
    pub attempt: u32,
    #[serde(default = "nesting::one")]
    pub depth: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_retry_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requester_member_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    grant: Grant,
    output: String,
    target: Endpoint,
    question_id: String,
    target_run: String,
    request: protocol::Request,
    status: String,
    summary: Option<String>,
    followup: Option<String>,
    #[serde(default)]
    timing: timing::Timing,
    #[serde(default)]
    route: nesting::Route,
}

fn event(c: &Connection, id: &str, kind: &str) -> AppResult<Option<String>> {
    c.query_row(
        "SELECT MIN(payload) FROM run_events WHERE run_id=?1 AND kind=?2 HAVING COUNT(*)=1",
        params![id, kind],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn load(c: &Connection, id: &str) -> AppResult<Option<Record>> {
    Ok(db::get_setting_str(c, &format!("a2a.context.{id}"))?
        .and_then(|s| serde_json::from_str::<Record>(&s).ok())
        .filter(|r| r.id == id))
}

impl Record {
    fn persist(&self, c: &Connection, changed: &str) -> AppResult<()> {
        let other = if changed == self.target.group {
            &self.grant.source.group
        } else {
            &self.target.group
        };
        db::set_setting_str(
            c,
            &format!(
                "{}{}",
                projection::refresh_prefix(changed, self.grant.web),
                self.id
            ),
            other,
        )?;
        self.save(c)
    }
    fn save(&self, c: &Connection) -> AppResult<()> {
        db::set_setting_str(
            c,
            &format!("a2a.context.{}", self.id),
            &serde_json::to_string(self).map_err(|e| e.to_string())?,
        )
    }
    fn question(&self) -> String {
        format!("跨群协作请求 · {}", self.request.question)
    }
    fn start(
        c: &Connection,
        source: &TaskRun,
        grant: Grant,
        target: Endpoint,
        request: protocol::Request,
        route: nesting::Route,
    ) -> AppResult<String> {
        let mut record = Self {
            id: db::id(),
            grant,
            target,
            request,
            question_id: db::id(),
            output: source
                .output_message_id
                .clone()
                .ok_or("协作请求缺少输出。")?,
            target_run: String::new(),
            status: "pending".into(),
            summary: None,
            followup: None,
            timing: timing::Timing::default(),
            route,
        };
        c.execute("INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
        VALUES(?1,?2,?3,NULL,?4,'completed',?5)",
        params![record.question_id,record.target.group,record.target.member.as_ref().unwrap_or(&record.target.agent),record.question(),db::now()]).map_err(|e|e.to_string())?;
        record.target_run = enqueue(c, &record.target, &record.question_id)?;
        db::insert_run_event(c, &source.id, "collab_sent", &record.id)?;
        db::insert_run_event(
            c,
            &record.target_run,
            "collab_request",
            &record.envelope(false)?,
        )?;
        record.persist(c, &source.group_id)?;
        Ok(record.id)
    }
    fn receive(&mut self, c: &Connection, output: &str) -> AppResult<()> {
        let decision = if self.valid(c).unwrap_or(false) {
            protocol::decision(output, &self.id)
        } else {
            None
        };
        match decision {
            Some(protocol::Decision::Forward) if self.can_forward() => self.forward(c)?,
            Some(protocol::Decision::Share(summary)) => {
                self.status = "accepted".into();
                self.summary = Some(summary);
                if self.route.parent.is_none() {
                    let run = enqueue(c, &self.grant.source, &self.grant.root)?;
                    self.followup = Some(run.clone());
                    db::insert_run_event(c, &run, "collab_result", &self.envelope(true)?)?;
                }
            }
            Some(protocol::Decision::Reject) => self.status = "rejected".into(),
            Some(protocol::Decision::Busy) => self.busy(c)?,
            Some(protocol::Decision::Schedule(priority)) if self.timing.priority.is_none() => {
                self.schedule(c, priority)?;
            }
            _ => self.status = "unavailable".into(),
        }
        if matches!(self.status.as_str(), "accepted" | "rejected") {
            db::insert_run_event(c, &self.target_run, "collab_answer", &self.envelope(true)?)?;
        }
        self.settle(c, &self.target.group)?;
        Ok(())
    }
}

// Both tasks have local roots and local bindings. Neither can inherit
// the foreign task's permissions, parent, session, or version.
fn enqueue(c: &Connection, site: &Endpoint, root: &str) -> AppResult<String> {
    let id = db::create_task_run(c, &site.group, root, &site.agent, None, 0)?;
    db::insert_run_event(c, &id, "user_dispatch", "{}")?;
    if let Some(v) = &site.version {
        super::version_binding::bind(c, &id, v)?;
    }
    Ok(id)
}

pub(super) fn publish(c: &Connection, r: &TaskRun, text: &str) -> AppResult<bool> {
    if isolated(c, &r.id)? {
        if let Some(mut record) = lifecycle::direct(c, &r.id)? {
            if record.target_run == r.id && record.status == "pending" && approved(c, r)? {
                record.receive(c, &completion::final_output(c, r)?)?;
            } else if record.followup.as_ref() == Some(&r.id) && !record.valid(c).unwrap_or(false) {
                unavailable(c, &r.id)?;
            }
        }
        return Ok(true);
    }
    if !control(text) {
        return Ok(false);
    }
    if let Some(request) = protocol::request(text) {
        if approved(c, r)?
            && completion::final_output(c, r)? == text
            && event(c, &r.id, "collab_sent")?.is_none()
            && event(c, &r.id, "collab_grant")?.is_some()
        {
            if let Some(grant) = authority::granted(c, r)? {
                if let Some((target, route)) = nesting::resolve(c, &grant, &request)? {
                    Record::start(c, r, grant, target, request, route)?;
                    return Ok(true);
                }
            }
            // The same local outcome for absent, ambiguous and private groups.
            // Never confirm that an unaddressed group or its administrator exists.
            let id = db::id();
            db::insert_run_event(c, &r.id, "collab_sent", &id)?;
            db::insert_run_event(
                c,
                &r.id,
                "collab_blocked",
                &serde_json::to_string(&request).map_err(|e| e.to_string())?,
            )?;
        }
    }
    Ok(true)
}
