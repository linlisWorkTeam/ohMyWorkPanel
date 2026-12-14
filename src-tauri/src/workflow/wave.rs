//! Serial, reviewed Wave execution. All transitions run inside the caller's transaction.
use super::Wave;
use crate::{
    db::AppResult,
    models::{Group, TaskRun},
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WaveProgress {
    pub wave_id: String,
    pub stage: String,
    pub reason: String,
    pub run_id: Option<String>,
    pub tasks: Vec<Work>,
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub member_id: String,
    pub instruction: String,
    pub run_id: Option<String>,
    pub status: String,
}
pub(crate) fn marked(conn: &Connection, id: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='wave_step')",
        [id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

use super::{access, approval, get_wave, list_waves, versions};
use crate::{
    db,
    groups::{queue, rules},
};
use rusqlite::{params, OptionalExtension};
mod engine;
mod protocol;
pub(crate) use protocol::read as read_control;
#[cfg(test)]
mod tests;

const STALE: &str = "本轮任务、执行者或管理员已变更，请检查后继续。";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct State {
    group: String,
    version: String,
    owner: String,
    admin: String,
    generation: String,
    root: Option<String>,
    progress: WaveProgress,
    // Consume a verdict only after the user resumes a paused Wave.
    verdict: Option<protocol::Check>,
    // Keep completed tasks visible on the board without disclosing their
    // results after a terminated demand is restarted under a new user root.
    offset: usize,
    rounds: u32,
    last: String,
}
fn key(id: &str) -> String {
    format!("version.wave.{id}")
}

impl State {
    fn new(w: &Wave, owner: &str, admin: &str) -> Self {
        Self {
            group: w.group_id.clone(),
            version: w.version_id.clone(),
            owner: owner.into(),
            admin: admin.into(),
            generation: String::new(),
            root: None,
            offset: 0,
            rounds: 1,
            last: String::new(),
            verdict: None,
            progress: WaveProgress {
                wave_id: w.id.clone(),
                stage: "plan".into(),
                ..Default::default()
            },
        }
    }
    fn save(&self, c: &Connection) -> AppResult<()> {
        let raw = serde_json::to_string(self).map_err(|e| e.to_string())?;
        db::set_setting_str(c, &key(&self.progress.wave_id), &raw)
    }
    fn task(&mut self) -> AppResult<&mut Work> {
        self.progress
            .tasks
            .iter_mut()
            .find(|t| t.status != "completed")
            .ok_or_else(|| STALE.into())
    }
    fn sync_task(&mut self, c: &Connection, r: &TaskRun) -> AppResult<()> {
        if self.progress.stage == "work" {
            let t = self.task()?;
            if t.run_id.as_ref() != Some(&r.id) {
                return Err(STALE.into());
            }
            t.member_id = r.agent_member_id.clone();
            if let Some(text) = queue::instruction(c, &r.id)? {
                t.instruction = text
            }
        }
        Ok(())
    }
}
fn load(c: &Connection, w: &Wave) -> AppResult<Option<State>> {
    let Some(raw) = db::get_setting_str(c, &key(&w.id))? else {
        return Ok(None);
    };
    let state: State = serde_json::from_str(&raw).map_err(|_| STALE)?;
    if state.group != w.group_id || state.version != w.version_id || state.progress.wave_id != w.id
    {
        return Err(STALE.into());
    }
    Ok(Some(state))
}
pub(super) fn started(c: &Connection, version: &str) -> AppResult<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM waves w JOIN app_settings s ON s.key='version.wave.'||w.id WHERE w.version_id=?1)",
        [version], |r|r.get(0)
    ).map_err(|e|e.to_string())
}

pub(super) fn placeholder(idx: i64) -> String {
    format!("第 {idx} 轮 · 待规划")
}
pub(super) fn require_first(c: &Connection, w: &Wave) -> AppResult<()> {
    if list_waves(c, &w.version_id)?
        .iter()
        .find(|other| !matches!(other.status.as_str(), "done" | "skipped"))
        .map(|v| &v.id)
        != Some(&w.id)
    {
        return Err("只能执行当前首个未完成的 Wave。".into());
    }
    Ok(())
}

fn run_by_id(c: &Connection, id: &str) -> AppResult<TaskRun> {
    c.query_row(
        &format!("{} WHERE id=?1", db::RUN_SELECT),
        [id],
        db::run_from_row,
    )
    .map_err(|e| e.to_string())
}
fn available(c: &Connection, group: &str, member: &str) -> AppResult<bool> {
    rules::assignable(c, group, member)
}

// A fresh claim needs a working runtime. Finalizing output still checks the
// original membership, permissions and run binding after a detection change.
fn eligible(c: &Connection, group: &str, member: &str, r: &TaskRun) -> AppResult<bool> {
    if matches!(
        r.status.as_str(),
        "completed" | "awaiting_review" | "running"
    ) {
        rules::available(c, group, member)
    } else {
        available(c, group, member)
    }
}

fn approved_output(r: &TaskRun) -> bool {
    r.status == "completed" && matches!(r.review_status.as_deref(), None | Some("approved"))
}

fn bound(c: &Connection, s: &State, r: &TaskRun, stage: &str) -> AppResult<bool> {
    if r.group_id != s.group
        || Some(&r.root_message_id) != s.root.as_ref()
        || r.depth != 0
        || r.parent_run_id.is_some()
    {
        return Ok(false);
    }
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events e JOIN run_events v ON v.run_id=e.run_id
           JOIN messages m ON m.id=?2 AND m.group_id=?3 AND m.sender_member_id=?4
           WHERE e.run_id=?1 AND e.kind='wave_step' AND v.kind='version_binding'
             AND NOT EXISTS(SELECT 1 FROM run_events other WHERE other.run_id=v.run_id
               AND other.kind=v.kind AND other.rowid<>v.rowid)
             AND m.status='completed' AND m.parent_run_id IS NULL
             AND CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.waveId')=?5 AND json_extract(e.payload,'$.stage')=?6 END
             AND CASE WHEN json_valid(v.payload) THEN json_extract(v.payload,'$.versionId')=?7 END
             AND NOT EXISTS(SELECT 1 FROM run_events stop WHERE stop.run_id=e.run_id AND stop.kind='queue_terminated'))",
        params![r.id,r.root_message_id,s.group,s.owner,s.progress.wave_id,stage,s.version],|row|row.get(0)
    ).map_err(|e|e.to_string())
}

// A binding is immutable evidence. Only the currently reserved run may act on it.
fn current(c: &Connection, id: &str) -> AppResult<Option<(Wave, State)>> {
    let wid: Option<String> = c
        .query_row(
            "SELECT w.id FROM run_events e JOIN task_runs t ON t.id=e.run_id
             JOIN waves w ON w.group_id=t.group_id
                AND w.id=CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.waveId') END
             WHERE e.run_id=?1 AND e.kind='wave_step' LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(id_wave) = wid else { return Ok(None) };
    let Ok(w) = get_wave(c, &id_wave) else {
        return Ok(None);
    };
    let Some(state) = load(c, &w)? else {
        return Ok(None);
    };
    if state.progress.run_id.as_deref() != Some(id)
        || matches!(w.status.as_str(), "done" | "skipped")
    {
        return Ok(None);
    }
    Ok(Some((w, state)))
}
fn verify(c: &Connection, s: &State, r: &TaskRun) -> AppResult<Group> {
    if !eligible(c, &s.group, &r.agent_member_id, r)? {
        return Err(STALE.into());
    }
    verify_assignment(c, s, r)
}

// A queue retry can switch an unavailable worker. Validate the replacement
// when it is claimed, after the queue has applied the requested reassignment.
fn verify_assignment(c: &Connection, s: &State, r: &TaskRun) -> AppResult<Group> {
    let w = versions::require_wave(c, &s.progress.wave_id)?;
    require_first(c, &w)?;
    let g = db::get_group(c, &s.group)?;
    access::require_step_owner(c, &g, &s.owner)?;
    if !crate::groups::admin::manager_identity(c, &g.id, &s.admin)?
        || s.generation != approval::generation(c, &s.group)?
        || !eligible(c, &g.id, &s.admin, r)?
        || !bound(c, s, r, &s.progress.stage)?
        || (s.progress.stage != "work" && r.agent_member_id != s.admin)
    {
        return Err(STALE.into());
    }
    Ok(g)
}
pub(super) fn progress(c: &Connection, waves: &[Wave]) -> AppResult<Vec<WaveProgress>> {
    let mut result = vec![];
    for wave in waves {
        let Some(mut s) = load(c, wave)? else {
            continue;
        };
        if let Some(id) = s.progress.run_id.as_deref() {
            let r = run_by_id(c, id)?;
            if r.group_id != s.group {
                return Err(STALE.into());
            }
            s.sync_task(c, &r)?;
            if s.progress.stage == "work" {
                s.task()?.status = r.status.clone();
            }
            if matches!(
                r.status.as_str(),
                "failed" | "cancelled" | "interrupted" | "changes_requested"
            ) {
                s.progress.reason = r
                    .error_message
                    .unwrap_or_else(|| "本轮任务未完成，请先处理队列中的任务。".into());
            }
        }
        result.push(s.progress)
    }
    Ok(result)
}
fn mark(c: &Connection, s: &State, id: &str) -> AppResult<()> {
    let data = serde_json::json!({"waveId":s.progress.wave_id,"stage":s.progress.stage});
    db::insert_run_event(c, id, "wave_step", &data.to_string())
}

pub(crate) fn transfer(c: &Connection, old: &str, new: &str) -> AppResult<()> {
    if !marked(c, old)? {
        return Ok(());
    }
    let (_, mut s) = current(c, old)?.ok_or(STALE)?;
    let prev = run_by_id(c, old)?;
    verify_assignment(c, &s, &prev)?;
    let r = run_by_id(c, new)?;
    if r.group_id != s.group
        || r.root_message_id != prev.root_message_id
        || r.status != "queued"
        || marked(c, new)?
    {
        return Err(STALE.into());
    }
    mark(c, &s, new)?;
    if s.progress.stage == "work" {
        let item = s.task()?;
        item.run_id = Some(new.to_owned());
        item.status = "queued".into();
    }
    s.progress.run_id = Some(new.to_owned());
    s.save(c)
}

pub(crate) fn ready(c: &Connection, id: &str) -> AppResult<bool> {
    if !marked(c, id)? {
        return Ok(true);
    }
    let r = run_by_id(c, id)?;
    if r.status != "queued" {
        return Ok(false);
    }
    if let Some((w, s)) = current(c, id)? {
        if w.play_state != "playing" {
            return Ok(false);
        }
        if verify(c, &s, &r).is_ok() {
            return Ok(true);
        }
        abandon(c, id, STALE)?;
    }
    db::cancel_run_in_tx(c, id)?;
    Ok(false)
}
pub(crate) fn prompt(c: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    if !marked(c, &run.id)? {
        return Ok(None);
    }
    let (_, s) = current(c, &run.id)?.ok_or(STALE)?;
    verify(c, &s, run)?;
    protocol::context(c, &s).map(Some)
}

pub(crate) use engine::{abandon, publish, start};

/// Human review sees a validated projection of the exact pending output.
pub(crate) fn review_preview(c: &Connection, id: &str, text: &str) -> AppResult<Option<String>> {
    let Some((_, s)) = current(c, id)? else {
        return Ok(None);
    };
    let run = run_by_id(c, id)?;
    if run.status != "awaiting_review"
        || run.review_status.as_deref() != Some("pending")
        || verify(c, &s, &run).is_err()
        || protocol::output(c, &run).as_deref() != Ok(text)
    {
        return Ok(None);
    }
    let preview = match s.progress.stage.as_str() {
        "plan" => match protocol::plan(c, &s, text) {
            Ok(plan) => {
                let mut lines = vec![format!("待审核的本轮计划 {}", plan.title)];
                for (i, task) in plan.tasks.iter().enumerate() {
                    let member = db::get_member(c, &task.member_id)?;
                    lines.push(format!(
                        "{}. {} · {}",
                        i + 1,
                        member.display_name,
                        task.instruction
                    ));
                }
                lines.join("\n")
            }
            Err(e) => format!("计划无法执行，{e}"),
        },
        "check" => match protocol::check(text) {
            Ok(check) => {
                let decision = match check.decision.as_str() {
                    "next" => "本轮通过，继续下一轮",
                    "complete" => "本轮通过，完成计划",
                    _ => "驳回本轮工作",
                };
                format!("待审核的验收意见\n{decision}\n{}", check.reason)
            }
            Err(e) => format!("验收意见无效，{e}"),
        },
        _ => return Ok(None),
    };
    Ok(Some(preview))
}
