//! Per-executor profile. Only the platform administrator can read the prompt.
use crate::db::{self, AppResult};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub display_name: String,
    pub role_description: String,
    pub system_prompt: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub avatar: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Public {
    pub member_id: String,
    pub avatar: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Denied,
    Invalid,
    Busy,
    Storage,
}

#[cfg(test)]
mod tests;

impl Error {
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Denied => "无权查看或更改该执行成员资料。",
            Self::Busy => "该成员正在执行任务，请等待本次运行结束。",
            Self::Invalid => "请检查名称、角色、系统提示和头像。名称不可与群内活跃成员重复。",
            Self::Storage => "成员资料操作失败。",
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}

pub(crate) fn system_prompt(c: &Connection, member: &str) -> AppResult<String> {
    Ok(db::get_setting_str(c, &format!("worker.prompt.{member}"))?.unwrap_or_default())
}

// This projection never reads the private prompt or adapter credentials.
pub(crate) fn list(tx: &Transaction<'_>, group: &str) -> Result<Vec<Public>, Error> {
    db::get_group(tx, group).map_err(|_| Error::Denied)?;
    let mut stmt = tx.prepare(
        "SELECT m.id,a.value FROM members m
        LEFT JOIN app_settings a ON a.key='worker.avatar.'||m.id
        WHERE m.group_id=?1 AND m.is_active=1 AND m.roster_hidden=0
          AND m.kind IN ('agent','chatbot') ORDER BY m.created_at,m.id",
    )?;
    let rows = stmt.query_map([group], |row| {
        Ok(Public {
            member_id: row.get(0)?,
            avatar: row.get(1)?,
        })
    })?;
    rows.collect::<rusqlite::Result<_>>().map_err(Error::from)
}

pub(crate) fn get(tx: &Transaction<'_>, group: &str, member: &str) -> Result<Profile, Error> {
    crate::groups::guide_access::require_visible(tx, group).map_err(|_| Error::Denied)?;
    let mut value = tx
        .query_row(
            "SELECT m.display_name,m.role_description,a.value FROM members m
        JOIN groups g ON g.id=m.group_id
        LEFT JOIN app_settings a ON a.key='worker.avatar.'||m.id
        WHERE m.group_id=?1 AND m.id=?2 AND m.is_active=1 AND m.roster_hidden=0
          AND m.kind IN ('agent','chatbot')",
            params![group, member],
            |row| {
                Ok(Profile {
                    display_name: row.get(0)?,
                    role_description: row.get(1)?,
                    system_prompt: String::new(),
                    avatar: row.get(2)?,
                })
            },
        )
        .optional()?
        .ok_or(Error::Denied)?;
    value.system_prompt = system_prompt(tx, member).map_err(|_| Error::Storage)?;
    Ok(value)
}

fn normalize(mut input: Profile) -> Result<Profile, Error> {
    if input.display_name.chars().any(char::is_control)
        || !(1..=64).contains(&input.display_name.trim().chars().count())
        || input.role_description.chars().count() > 4000
        || input.system_prompt.chars().count() > 8000
        || input.role_description.contains('\0')
        || input.system_prompt.contains('\0')
    {
        return Err(Error::Invalid);
    }
    input.display_name = input.display_name.trim().to_string();
    if let Some(url) = input.avatar {
        input.avatar = Some(crate::accounts::avatar::normalize(&url).ok_or(Error::Invalid)?);
    }
    Ok(input)
}

fn save(c: &Connection, key: &str, value: Option<&str>) -> Result<(), Error> {
    match value {
        Some(text) => db::set_setting_str(c, key, text).map_err(|_| Error::Storage)?,
        None => {
            c.execute("DELETE FROM app_settings WHERE key=?1", [key])?;
        }
    }
    Ok(())
}

// Only called on a physical removal. Soft-deleted historical identities
// remain attached to the project until its own deletion.
pub(crate) fn clear(tx: &Transaction<'_>, member: &str) -> AppResult<()> {
    for key in [
        format!("worker.prompt.{member}"),
        format!("worker.avatar.{member}"),
    ] {
        save(tx, &key, None).map_err(|e| e.message().to_owned())?;
        if db::get_setting_str(tx, &key)?.is_some() {
            return Err(Error::Storage.message().into());
        }
    }
    Ok(())
}

// The caller acquires an immediate transaction before checking permissions.
// Never replace the member row, re-bind the adapter, or clear a CLI session.
pub(crate) fn update(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    input: Profile,
) -> Result<Profile, Error> {
    crate::groups::guide_access::require_mutable(tx, group).map_err(|_| Error::Denied)?;
    let (name,running):(String,bool)=tx.query_row(
        "SELECT m.display_name, EXISTS(SELECT 1 FROM task_runs WHERE group_id=?1 AND agent_member_id=?2 AND status='running')
         FROM members m JOIN groups g ON g.id=m.group_id
         LEFT JOIN agent_profiles p ON p.member_id=m.id
         WHERE m.group_id=?1 AND m.id=?2 AND m.kind IN ('agent','chatbot')
           AND m.is_active=1 AND m.roster_hidden=0 AND COALESCE(p.system_locked,0)=0
           AND g.archived=0 AND g.is_system=0",
        params![group,member],|r|Ok((r.get(0)?, r.get(1)?))
    ).optional()?.ok_or(Error::Denied)?;
    if crate::groups::retirement::pending(tx, member).map_err(|_| Error::Storage)? {
        return Err(Error::Denied);
    }
    if running {
        return Err(Error::Busy);
    }
    let input = normalize(input)?;
    // Older groups can already have duplicate names. An unchanged name
    // must not block a role, avatar or prompt update.
    if name != input.display_name {
        let duplicate: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM members WHERE group_id=?1 AND id<>?2
           AND is_active=1 AND display_name=?3 COLLATE NOCASE)",
            params![group, member, input.display_name],
            |r| r.get(0),
        )?;
        if duplicate {
            return Err(Error::Invalid);
        }
    }
    if tx.execute(
        "UPDATE members SET display_name=?3,role_description=?4 WHERE group_id=?1 AND id=?2",
        params![group, member, input.display_name, input.role_description],
    )? != 1
    {
        return Err(Error::Storage);
    }
    save(
        tx,
        &format!("worker.avatar.{member}"),
        input.avatar.as_deref(),
    )?;
    save(
        tx,
        &format!("worker.prompt.{member}"),
        (!input.system_prompt.is_empty()).then_some(input.system_prompt.as_str()),
    )?;
    if get(tx, group, member)? != input {
        return Err(Error::Storage);
    }
    Ok(input)
}
