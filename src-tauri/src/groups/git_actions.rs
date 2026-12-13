//! Group-scoped, host-authorized Git actions from signed off CLI responses.
use crate::groups::dispatch::SendError;
use rusqlite::Connection;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    pub can_manage: bool,
    pub items: Vec<Item>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Item {
    pub id: String,
    pub run_id: String,
    pub agent_member_id: String,
    pub action: String,
    pub status: String,
    pub reason: String,
    pub can_retry: bool,
    pub approval: Option<agent::Approval>,
    pub created_at: i64,
}

use super::queue;
use crate::{
    db::{self, AppResult},
    workflow,
    workflow::git_local::agent::{self, Prepared, Request},
};
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use std::path::Path;

mod approval;
pub(super) mod archive;
mod authorization;
#[cfg(test)]
mod tests;
mod worker;
pub(crate) use authorization::{grant, matches_mode, prompt, publish, summary};
#[cfg(test)]
pub(crate) use worker::claim;
pub(crate) use worker::{claim_with_refresh, execute, recover, wakeups, Job};

const LIMIT: usize = 5;
const INVALID: &str = "Git 请求已失效，请核对原任务及项目权限。";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Operation {
    id: String,
    ticket: String,
    grant: authorization::Grant,
    request: Request,
    output: String,
    status: String,
    reason: String,
    retry: bool,
    checking: bool,
    prepared: Option<Prepared>,
    #[serde(default)]
    permit: Option<approval::Permit>,
    followup: Option<String>,
    created_at: i64,
}
fn key(id: &str) -> String {
    format!("group.git.op.{id}")
}
fn encode<T: Serialize + ?Sized>(v: &T) -> AppResult<String> {
    serde_json::to_string(v).map_err(|e| e.to_string())
}
fn load(c: &Connection, id: &str) -> AppResult<Operation> {
    let raw = db::get_setting_str(c, &key(id))?.ok_or(INVALID)?;
    let op: Operation = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if op.id != id {
        return Err(INVALID.into());
    }
    Ok(op)
}
impl Operation {
    fn save(&self, c: &Connection, user: Option<&str>) -> AppResult<()> {
        db::set_setting_str(c, &key(&self.id), &encode(self)?)?;
        db::set_setting_str(
            c,
            &format!("group.git.activity.{}", self.grant.group),
            &db::id(),
        )?;
        let audit = serde_json::json!({"id":self.id,"action":self.request.action(),"status":self.status,"actor":user});
        db::insert_run_event(c, &self.grant.run, "git_state", &audit.to_string())
    }
    fn fail(&mut self, retry: bool, reason: &str) {
        self.status = "failed".into();
        self.reason = reason.into();
        // No frozen write means there is no safe way to retry against the
        // same index and branch. A new request must authorize the new state.
        self.retry = retry
            && (!self.request.writes() || self.prepared.is_some() || self.request.needs_approval());
        if retry && !self.retry {
            self.reason.push_str(" 未固定写入范围，请跳过后重新发起。");
        }
        self.ticket = db::id();
        self.checking = false;
    }
    fn ended(&self) -> bool {
        matches!(self.status.as_str(), "completed" | "skipped" | "rejected")
    }
}
fn actions(c: &Connection, group: &str, active: bool) -> AppResult<Vec<Operation>> {
    let mut stmt=c.prepare(
       "SELECT e.payload,t.id,s.value FROM run_events e JOIN task_runs t ON t.id=e.run_id
        JOIN app_settings s ON s.key='group.git.op.'||e.payload
        WHERE t.group_id=?1 AND e.kind='git_request'
          AND (NOT ?2 OR CASE WHEN json_valid(s.value) THEN json_extract(s.value,'$.status') END NOT IN ('completed','skipped','rejected'))
        ORDER BY e.rowid").map_err(|e|e.to_string())?;
    let mut rows = stmt
        .query(params![group, active])
        .map_err(|e| e.to_string())?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let raw: String = row.get(2).map_err(|e| e.to_string())?;
        let op: Operation = serde_json::from_str(&raw).map_err(|_| INVALID)?;
        if op.grant.group != group
            || op.id != row.get::<_, String>(0).map_err(|e| e.to_string())?
            || op.grant.run != row.get::<_, String>(1).map_err(|e| e.to_string())?
        {
            return Err(INVALID.into());
        }
        result.push(op);
    }
    Ok(result)
}
pub(super) fn blocked(c: &Connection, group: &str) -> AppResult<bool> {
    Ok(!actions(c, group, true)?.is_empty())
}
pub(super) fn ensure_settled(c: &Connection, version: &str) -> AppResult<()> {
    let v = workflow::get_version(c, version)?;
    if actions(c, &v.group_id, true)?
        .iter()
        .any(|o| o.grant.version == version)
    {
        return Err("请先处理本版本的 Agent Git 操作。".into());
    }
    Ok(())
}
fn manage(c: &Connection, group: &str, user: Option<&str>) -> Result<bool, SendError> {
    if let Some(actor) = user {
        db::require_group_access(c, actor, group).map_err(SendError::Denied)?
    }
    let g = db::get_group(c, group).map_err(SendError::Missing)?;
    Ok(workflow::access::require_manager(c, &g, user, None).is_ok())
}
pub(crate) fn list(c: &Connection, group: &str, user: Option<&str>) -> Result<View, SendError> {
    let can_manage = manage(c, group, user)?;
    let mut items = vec![];
    let mut history = 0;
    for o in actions(c, group, false)
        .map_err(SendError::Storage)?
        .into_iter()
        .rev()
    {
        if o.ended() {
            history += 1;
            if history > 20 {
                continue;
            }
        }
        let can_retry = can_manage
            && o.status == "failed"
            && o.retry
            && authorization::valid(c, &o).unwrap_or(false);
        let approval = if can_manage && o.status == approval::WAITING {
            o.preview()
        } else {
            None
        };
        items.push(Item {
            id: o.ticket,
            run_id: o.grant.run,
            agent_member_id: o.grant.agent,
            action: o.request.action().into(),
            status: o.status,
            reason: o.reason,
            can_retry,
            approval,
            created_at: o.created_at,
        });
    }
    Ok(View { can_manage, items })
}
pub(crate) fn decide(
    c: &mut Connection,
    group: &str,
    user: Option<&str>,
    id: &str,
    decision: &str,
) -> Result<View, SendError> {
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if !manage(&tx, group, user)? {
        return Err(SendError::Denied("仅项目群管理者可决定 Git 操作。".into()));
    }
    let mut o = actions(&tx, group, true)
        .map_err(SendError::Storage)?
        .into_iter()
        .find(|o| o.ticket == id)
        .ok_or_else(|| SendError::Missing("没有待决的 Git 操作。".into()))?;
    match decision {
        "approve" | "reject" => {
            o.decision(&tx, user.unwrap_or("seed-user-root"), decision)
                .map_err(SendError::Invalid)?;
        }
        "retry"
            if o.status == "failed"
                && o.retry
                && authorization::valid(&tx, &o).unwrap_or(false) =>
        {
            if o.request.needs_approval() {
                o.prepared = None;
                o.permit = None;
                o.ticket = db::id();
            }
            o.status = "queued".into();
            o.reason.clear();
            o.retry = false;
        }
        "skip" if o.status == "failed" => {
            o.status = "skipped".into();
            o.reason = if o.reason == approval::UNKNOWN {
                "用户已停止处理，推送结果仍需到远端核对。"
            } else {
                "用户已放弃本次操作。"
            }
            .into();
            o.retry = false;
        }
        _ => return Err(SendError::Invalid(INVALID.into())),
    }
    o.save(&tx, Some(user.unwrap_or("seed-user-root")))
        .map_err(SendError::Storage)?;
    let view = list(&tx, group, user)?;
    tx.commit()?;
    Ok(view)
}
