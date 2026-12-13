//! Per-member restrictions on the panel's own tools. Business ACLs still apply.
use super::cli_switch::{self, Error};
use crate::db;
use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize)]
pub(crate) enum Tool {
    ContextLookup,
    GitActions,
    CrossGroup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Permissions {
    pub context_lookup: bool,
    pub git_actions: bool,
    pub cross_group: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    context_lookup: bool,
    git_actions: bool,
    cross_group: bool,
    #[serde(default, deserialize_with = "expected_permissions")]
    expected: Option<Permissions>,
}

// Omission preserves older clients. An explicit null or partial snapshot
// must never bypass a comparison the editor tried to request.
fn expected_permissions<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Permissions>, D::Error> {
    let object = serde_json::Map::deserialize(d)?;
    serde_json::from_value(serde_json::Value::Object(object))
        .map(Some)
        .map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests;

// A default grant must keep its original representation until that specific
// permission is revoked. Re-enabling cannot return to the legacy epoch.
#[derive(Clone, Copy, Serialize, Deserialize)]
enum Grant {
    Legacy,
    Denied,
    Epoch(Uuid),
}

impl Grant {
    fn enabled(self) -> bool {
        !matches!(self, Self::Denied)
    }

    fn set(self, allow: bool) -> Self {
        match (self, allow) {
            (_, false) => Self::Denied,
            (Self::Denied, true) => Self::Epoch(Uuid::new_v4()),
            _ => self,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    context: Grant,
    git: Grant,
    cross: Grant,
}

impl Record {
    fn all(grant: Grant) -> Self {
        Self {
            context: grant,
            git: grant,
            cross: grant,
        }
    }

    fn view(&self, bot: bool) -> Permissions {
        Permissions {
            context_lookup: self.context.enabled(),
            git_actions: !bot && self.git.enabled(),
            cross_group: self.cross.enabled(),
        }
    }
}

fn key(member: &str) -> String {
    format!("worker.tools.{member}")
}

// A missing row is a legacy installation. A present but damaged row can
// only be repaired through explicit new grants, never guessed as legacy.
fn read(c: &Connection, member: &str) -> db::AppResult<Record> {
    let value = c
        .query_row(
            "SELECT value FROM app_settings WHERE key=?1",
            [key(member)],
            |r| {
                let raw = r.get_ref(0)?.as_str().unwrap_or_default();
                let parsed = raw
                    .trim_start()
                    .starts_with('{')
                    .then(|| serde_json::from_str::<Record>(raw).ok())
                    .flatten();
                Ok(parsed.filter(|v| {
                    [v.context, v.git, v.cross]
                        .iter()
                        .all(|g| !matches!(g,Grant::Epoch(id) if id.get_version_num()!=4))
                }))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(match value {
        None => Record::all(Grant::Legacy),
        Some(None) => Record::all(Grant::Denied),
        Some(Some(record)) => record,
    })
}

pub(crate) fn seal(
    c: &Connection,
    member: &str,
    tool: Tool,
    original: &str,
) -> db::AppResult<Option<String>> {
    let record = read(c, member)?;
    let grant = match tool {
        Tool::ContextLookup => record.context,
        Tool::CrossGroup => record.cross,
        Tool::GitActions => {
            let agent: bool = c
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM members WHERE id=?1 AND kind='agent')",
                    [member],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if !agent {
                return Ok(None);
            }
            record.git
        }
    };
    match grant {
        Grant::Denied => Ok(None),
        Grant::Legacy => Ok(Some(original.to_owned())),
        Grant::Epoch(epoch) => {
            let bytes =
                serde_json::to_vec(&(member, tool, epoch, original)).map_err(|e| e.to_string())?;
            Ok(Some(format!("{:x}", Sha256::digest(bytes))))
        }
    }
}

pub(crate) fn get(tx: &Transaction<'_>, group: &str, member: &str) -> Result<Permissions, Error> {
    let (_, _, bot) = cli_switch::inspect_worker(tx, group, member)?;
    Ok(read(tx, member).map_err(|_| Error::Storage)?.view(bot))
}

pub(crate) fn update_checked(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    input: Input,
) -> Result<Permissions, Error> {
    // The same immediate transaction protects both the comparison and the
    // persisted grants. A stale editor cannot undo an independent revocation.
    if let Some(expected) = input.expected {
        if get(tx, group, member)? != expected {
            return Err(Error::ToolsChanged);
        }
    }
    update(
        tx,
        group,
        member,
        Permissions {
            context_lookup: input.context_lookup,
            git_actions: input.git_actions,
            cross_group: input.cross_group,
        },
    )
}

pub(crate) fn update(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    input: Permissions,
) -> Result<Permissions, Error> {
    let (_, busy, bot) = cli_switch::inspect_worker(tx, group, member)?;
    if busy {
        return Err(Error::Busy);
    }
    if bot && input.git_actions {
        return Err(Error::Invalid);
    }
    let old = read(tx, member).map_err(|_| Error::Storage)?;
    let record = Record {
        context: old.context.set(input.context_lookup),
        git: old.git.set(input.git_actions),
        cross: old.cross.set(input.cross_group),
    };
    let key = key(member);
    let raw = serde_json::to_string(&record).map_err(|_| Error::Storage)?;
    db::set_setting_str(tx, &key, &raw).map_err(|_| Error::Storage)?;
    if db::get_setting_str(tx, &key)
        .map_err(|_| Error::Storage)?
        .as_ref()
        != Some(&raw)
    {
        return Err(Error::Storage);
    }
    Ok(input)
}

pub(crate) fn clear(tx: &Transaction<'_>, member: &str) -> db::AppResult<()> {
    let key = key(member);
    tx.execute("DELETE FROM app_settings WHERE key=?1", [&key])
        .map_err(|e| e.to_string())?;
    if db::get_setting_str(tx, &key)?.is_some() {
        return Err("未能清除面板工具权限。".into());
    }
    Ok(())
}
