//! A CLI switch replaces one local adapter, never the member or shared login.
use crate::{
    adapters::AdapterKind,
    db,
    groups::{conversation::session, guide_access, retirement, team},
    models::Member,
};
use rusqlite::{params, OptionalExtension, Transaction};
use serde::Deserialize;

pub(crate) mod setting;
#[cfg(test)]
mod tests;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    pub expected_adapter: String,
    pub adapter: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Denied,
    Missing,
    Invalid,
    ClearEffort,
    Busy,
    Stale,
    ToolsChanged,
    ModelChanged,
    LimitsChanged,
    LimitsIncompatible,
    Storage,
}

impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}

impl Error {
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Missing => "成员不存在。",
            Self::Denied => "无权修改此成员的 CLI 配置。",
            Self::Invalid => "请检查 CLI 配置和所选工具。",
            Self::ClearEffort => "请先清除推理强度，再选择该模型。",
            Self::Busy => "该成员有正在运行或排队的任务，请等待任务结束。",
            Self::LimitsChanged => "成员的 CLI 限制已变更，请刷新后重新确认。",
            Self::LimitsIncompatible => "目标 CLI 不支持当前限制，请先明确解除 CLI 限制。",
            Self::ModelChanged => "成员的模型已变更，请刷新后重新确认。",
            Self::ToolsChanged => "面板工具权限已变更，请刷新后重新确认。",
            Self::Stale => "成员的 CLI 已变更，请刷新后重新确认。",
            Self::Storage => "未能保存成员的 CLI 配置。",
        }
    }
}

// The caller holds an immediate transaction from authorization through commit.
// Adapter identity comes from the member row, never a client-supplied command.
pub(super) fn inspect(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
) -> Result<(String, bool), Error> {
    let (source, busy, bot) = inspect_worker(tx, group, member)?;
    if bot {
        return Err(Error::Denied);
    }
    Ok((source, busy))
}

pub(super) fn inspect_worker(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
) -> Result<(String, bool, bool), Error> {
    guide_access::require_mutable(tx, group).map_err(|_| Error::Denied)?;
    let (source, busy, bot): (String, bool, bool) = tx
        .query_row(
            "SELECT p.adapter, EXISTS(SELECT 1 FROM task_runs t
             WHERE t.group_id=m.group_id AND t.agent_member_id=m.id
               AND t.status IN ('running','queued')), m.kind='chatbot'
         FROM members m JOIN groups g ON g.id=m.group_id
         JOIN agent_profiles p ON p.member_id=m.id
         WHERE m.group_id=?1 AND m.id=?2 AND m.kind IN ('agent','chatbot')
           AND m.is_active=1 AND m.roster_hidden=0 AND p.system_locked=0
           AND g.archived=0 AND g.is_system=0
           AND NOT EXISTS(SELECT 1 FROM connecter_provider_profiles WHERE member_id=m.id)",
            params![group, member],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(Error::Denied)?;
    if !bot {
        let kind = AdapterKind::parse(&source).map_err(|_| Error::Denied)?;
        if !(team::is_project_cli(kind) || kind == AdapterKind::OpenClaw) {
            return Err(Error::Denied);
        }
    }
    if retirement::pending(tx, member).map_err(|_| Error::Storage)? {
        return Err(Error::Denied);
    }
    Ok((source, busy, bot))
}

pub(crate) fn check(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    expected: &str,
) -> Result<(), Error> {
    let (source, busy) = inspect(tx, group, member)?;
    if source != expected {
        return Err(Error::Stale);
    }
    if busy {
        return Err(Error::Busy);
    }
    Ok(())
}

pub(crate) fn apply(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    input: Input,
) -> Result<Member, Error> {
    check(tx, group, member, &input.expected_adapter)?;
    // No PATH, network, executable or runner check here. The selected tool
    // may be installed later, so invalidate the old detection status.
    if !AdapterKind::parse(&input.adapter).is_ok_and(team::is_project_cli) {
        return Err(Error::Invalid);
    }
    if input.adapter != input.expected_adapter {
        if super::cli_limits::restricted(tx, member).map_err(|_| Error::Storage)?
            && !super::cli_limits::supported(&input.adapter)
        {
            return Err(Error::LimitsIncompatible);
        }
        session::forget_member(tx, group, member).map_err(|_| Error::Storage)?;
        super::effort::clear(tx, member).map_err(|_| Error::Storage)?;
        let changed = tx.execute(
            "UPDATE agent_profiles SET adapter=?1, api_key=NULL, api_url=NULL, model=NULL,
                executable_path=NULL, cli_session_id=NULL, runtime_status='unknown',
                warm_status='cold', last_heartbeat_at=NULL, updated_at=?2
             WHERE member_id=?3 AND adapter=?4",
            params![input.adapter, db::now(), member, input.expected_adapter],
        )?;
        let clean: bool = tx.query_row(
            "SELECT adapter=?1 AND api_key IS NULL AND api_url IS NULL AND model IS NULL
                AND executable_path IS NULL AND cli_session_id IS NULL AND runtime_status='unknown'
                AND warm_status='cold' AND last_heartbeat_at IS NULL
             FROM agent_profiles WHERE member_id=?2",
            params![input.adapter, member],
            |r| r.get(0),
        )?;
        if changed != 1 || !clean {
            return Err(Error::Storage);
        }
    }
    db::get_member(tx, member).map_err(|_| Error::Storage)
}
