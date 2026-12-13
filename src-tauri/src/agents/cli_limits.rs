//! Member-specific native CLI restrictions. Panel grants remain independent.
use super::cli_switch::{self, Error};
use crate::{db, groups::conversation::session};
use rusqlite::{Connection, Transaction};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    pub expected_adapter: String,
    pub expected_restricted: bool,
    pub restricted: bool,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub member_id: String,
    pub adapter: String,
    pub restricted: bool,
}

#[cfg(test)]
mod tests;

pub(crate) fn supported(adapter: &str) -> bool {
    matches!(adapter, "codex" | "claude-code" | "cursor")
}

fn key(member: &str) -> String {
    format!("worker.limits.{member}")
}

// Only absence means native defaults. A malformed record must not be
// reinterpreted as an administrator lifting an existing restriction.
pub(crate) fn restricted(c: &Connection, member: &str) -> db::AppResult<bool> {
    match db::get_setting_str(c, &key(member))?.as_deref() {
        None => Ok(false),
        Some("restricted") => Ok(true),
        Some(_) => Err("成员的 CLI 限制设置损坏，无法确认执行权限。".into()),
    }
}

pub(crate) fn clear(tx: &Transaction<'_>, member: &str) -> db::AppResult<()> {
    tx.execute("DELETE FROM app_settings WHERE key=?1", [key(member)])
        .map_err(|e| e.to_string())?;
    if restricted(tx, member)? {
        return Err("未能清除成员的 CLI 限制。".into());
    }
    Ok(())
}

pub(crate) fn get(tx: &Transaction<'_>, group: &str, member: &str) -> Result<View, Error> {
    let (adapter, _) = cli_switch::inspect(tx, group, member)?;
    Ok(View {
        member_id: member.to_owned(),
        adapter,
        restricted: restricted(tx, member).map_err(|_| Error::Storage)?,
    })
}

pub(crate) fn update(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    input: Input,
) -> Result<View, Error> {
    cli_switch::check(tx, group, member, &input.expected_adapter)?;
    let current = restricted(tx, member).map_err(|_| Error::Storage)?;
    if current != input.expected_restricted {
        return Err(Error::LimitsChanged);
    }
    if input.restricted && !supported(&input.expected_adapter) {
        return Err(Error::Invalid);
    }
    if current != input.restricted {
        // A conversation started under either policy cannot be reused after
        // a transition. Retire modern receipts and the older profile handle.
        session::forget_member(tx, group, member).map_err(|_| Error::Storage)?;
        if tx.execute(
            "UPDATE agent_profiles SET cli_session_id=NULL,updated_at=?1 WHERE member_id=?2",
            rusqlite::params![db::now(), member],
        )? != 1
        {
            return Err(Error::Storage);
        }
        if input.restricted {
            db::set_setting_str(tx, &key(member), "restricted").map_err(|_| Error::Storage)?;
        } else {
            clear(tx, member).map_err(|_| Error::Storage)?;
        }
        let cleaned: bool = tx.query_row(
            "SELECT cli_session_id IS NULL FROM agent_profiles WHERE member_id=?1",
            [member],
            |row| row.get(0),
        )?;
        if !cleaned {
            return Err(Error::Storage);
        }
    }
    let saved = get(tx, group, member)?;
    if saved.restricted != input.restricted || saved.adapter != input.expected_adapter {
        return Err(Error::Storage);
    }
    Ok(saved)
}
