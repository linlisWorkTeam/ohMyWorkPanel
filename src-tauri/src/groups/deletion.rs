//! Permanent project deletion. No filesystem operation is performed on the workspace.
//! Signing, ownership checks and the live inventory are shared with archival,
//! but deletion always needs a dedicated confirmation, even for an idle project.
mod records;
mod settings;
#[cfg(test)]
mod tests;

use super::{
    archive_work::{self, Work},
    guide, guide_access, lifecycle, profile,
};
use crate::{
    auth::{SessionError, WebSession},
    db,
    models::Group,
    scheduler::{self, SchedulerState},
};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::atomic::Ordering;

#[derive(Debug)]
pub(crate) enum Error {
    Session(SessionError),
    Denied,
    Changed,
    Blocked,
    Linked,
    Storage,
}
impl Error {
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Session(_) => "无法验证当前会话。",
            Self::Denied => "无权永久删除此项目群。",
            Self::Changed => "群名、工作或确认信息已变化，请重新预览后再确认。",
            Self::Blocked => "当前工作暂时不能中断，请稍后重试。",
            Self::Linked => "项目存在异常关联，无法安全删除。",
            Self::Storage => "项目群删除失败，未提交任何更改。",
        }
    }
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    group_id: String,
    name: String,
    workspace_path: String,
    archived: bool,
    running: usize,
    queued: usize,
    waiting: usize,
    goals: usize,
    confirmation: Option<String>,
    blocked_reason: Option<String>,
}

struct Scope {
    group: Group,
    work: Work,
    digest: String,
}

fn inspect(tx: &Transaction<'_>, session: Option<&WebSession>, id: &str) -> Result<Scope, Error> {
    if let Some(s) = session {
        s.check(tx).map_err(Error::Session)?;
    }
    let user = session.map(|s| s.claims.sub.as_str());
    if id.is_empty()
        || id == guide::GROUP
        || !profile::can_manage(tx, user, id).map_err(|_| Error::Storage)?
    {
        return Err(Error::Denied);
    }
    guide_access::require_mutable(tx, id).map_err(|_| Error::Denied)?;
    db::assert_group_deletable(tx, id).map_err(|_| Error::Denied)?;
    let group = db::get_group(tx, id).map_err(|_| Error::Denied)?;
    if group.group_kind != "project" || group.is_system {
        return Err(Error::Denied);
    }
    records::check(tx, id).map_err(|_| Error::Linked)?;
    let work = archive_work::inspect(tx, id).map_err(|_| Error::Storage)?;
    // Include new plain messages and seats even if there are no live runs.
    // Exclude output deltas, heartbeats and per-viewer unread counters.
    let revision: (i64, i64, i64, i64, i64, i64) = tx
        .query_row(
            "SELECT (SELECT count(*) FROM members WHERE group_id=?1),
                (SELECT coalesce(max(rowid),0) FROM members WHERE group_id=?1),
                (SELECT count(*) FROM messages WHERE group_id=?1),
                (SELECT coalesce(max(rowid),0) FROM messages WHERE group_id=?1),
                (SELECT count(*) FROM task_runs WHERE group_id=?1),
                (SELECT count(*) FROM project_versions WHERE group_id=?1)",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .map_err(|_| Error::Storage)?;
    let binding = session.map(WebSession::session_binding);
    let snapshot = serde_json::to_vec(&(
        "delete-project-v1",
        user,
        binding,
        id,
        group.created_at,
        &group.name,
        &group.workspace_path,
        group.archived,
        &group.owner_member_id,
        &group.admin_member_id,
        revision,
        &work,
    ))
    .map_err(|_| Error::Storage)?;
    Ok(Scope {
        group,
        work,
        digest: format!("{:x}", Sha256::digest(snapshot)),
    })
}

pub(crate) fn preview(
    c: &mut Connection,
    session: Option<&WebSession>,
    id: &str,
) -> Result<Preview, Error> {
    let tx = c.transaction().map_err(|_| Error::Storage)?;
    let Scope {
        group,
        work,
        digest,
    } = inspect(&tx, session, id)?;
    let confirmation = if work.blocked_reason.is_none() {
        Some(
            lifecycle::sign(digest, chrono::Utc::now().timestamp() + 300)
                .map_err(|_| Error::Storage)?,
        )
    } else {
        None
    };
    Ok(Preview {
        group_id: group.id,
        name: group.name,
        workspace_path: group.workspace_path,
        archived: group.archived,
        running: work.running.len(),
        queued: work.queued.len(),
        waiting: work.waiting.len(),
        goals: work.goals.len(),
        confirmation,
        blocked_reason: work.blocked_reason,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub group_id: String,
}

#[derive(Debug)]
pub(crate) struct Applied {
    id: String,
    running: Vec<String>,
    peers: Vec<String>,
    pub viewers: Vec<String>,
}

impl Applied {
    pub(crate) fn finish(self, state: &SchedulerState) -> Receipt {
        {
            let tokens = state
                .cancellations
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for run in self.running {
                if let Some(token) = tokens.get(&run) {
                    token.store(true, Ordering::SeqCst);
                }
            }
        }
        state.mark_live_stopped(&self.id);
        for peer in self.peers {
            if peer != self.id {
                scheduler::schedule_group(state.clone(), peer);
            }
        }
        Receipt { group_id: self.id }
    }
}

pub(crate) fn apply(
    c: &mut Connection,
    session: Option<&WebSession>,
    id: &str,
    name: &str,
    confirmation: &str,
) -> Result<Applied, Error> {
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Error::Storage)?;
    let Scope {
        group,
        work,
        digest,
    } = inspect(&tx, session, id)?;
    if work.blocked_reason.is_some() {
        return Err(Error::Blocked);
    }
    if name.is_empty()
        || name != group.name
        || !lifecycle::matches_confirmation(confirmation, &digest)
    {
        return Err(Error::Changed);
    }
    // The group will no longer exist when the socket processes this event.
    let viewers = tx
        .prepare(
            "SELECT id FROM users WHERE is_admin=1
         UNION SELECT auth_user_id FROM members WHERE group_id=?1 AND kind='user'
           AND is_active=1 AND COALESCE(roster_hidden,0)=0 AND auth_user_id IS NOT NULL",
        )
        .and_then(|mut s| {
            s.query_map([id], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()
        })
        .map_err(|_| Error::Storage)?;
    archive_work::terminate(&tx, id, &work).map_err(|_| Error::Storage)?;
    let peers = settings::purge(&tx, id).map_err(|_| Error::Storage)?;
    records::purge(&tx, id).map_err(|_| Error::Storage)?;
    let gone: bool = tx
        .query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM groups WHERE id=?1)",
            [id],
            |r| r.get(0),
        )
        .map_err(|_| Error::Storage)?;
    if !gone {
        return Err(Error::Storage);
    }
    tx.commit().map_err(|_| Error::Storage)?;
    Ok(Applied {
        id: id.into(),
        running: work.running,
        viewers,
        peers,
    })
}
