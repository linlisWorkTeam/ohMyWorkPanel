//! Shared Playground appearance is scoped by group ID, never by workspace.
//! The order of seats is strictly visual. It cannot reorder the scheduler.
pub(crate) mod history;
use super::{guide, guide_access, rules};
use crate::{
    accounts::desktop,
    db::{self, AppResult},
    models::Member,
};
use rusqlite::{Connection, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Room {
    revision: String,
    theme: Theme,
    layout: Layout,
    actors: Vec<Actor>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Actor {
    member_id: String,
    tone: Tone,
    accessory: Accessory,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Theme {
    Default,
    Garden,
    Ocean,
    Sunset,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Layout {
    Zones,
    Rows,
    Circle,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Tone {
    Default,
    Mint,
    Amber,
    Blue,
    Rose,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Accessory {
    Default,
    Headphones,
    Crown,
    Visor,
    Ears,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Error {
    Denied,
    Invalid,
    Conflict,
    Storage,
}
impl Error {
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Denied => "只有本群创建者可以布置可编辑的场景。",
            Self::Invalid => "请检查场景主题、布局和本群角色。",
            Self::Conflict => "场景已更新，请刷新后重新编辑。",
            Self::Storage => "场景保存失败，请稍后重试。",
        }
    }
}

fn key(group: &str) -> String {
    format!("group.scene.v1.{group}")
}

fn visible<'a>(members: &'a [Member], group: &str) -> HashSet<&'a str> {
    members
        .iter()
        .filter(|m| {
            m.group_id == group && m.is_active && matches!(m.kind.as_str(), "agent" | "chatbot")
        })
        .map(|m| m.id.as_str())
        .collect()
}

pub(crate) fn read(conn: &Connection, group: &str, members: &[Member]) -> AppResult<Option<Room>> {
    let Some(raw) = db::get_setting_str(conn, &key(group))? else {
        return Ok(None);
    };
    // A broken cosmetic preference must not block chat or return references to
    // former members. Unconfigured members take their ordinary default seats.
    let Ok(mut room) = serde_json::from_str::<Room>(&raw) else {
        return Ok(None);
    };
    let mut allowed = visible(members, group);
    room.actors.retain(|a| allowed.remove(a.member_id.as_str()));
    Ok(Some(room))
}

pub(crate) fn save(
    tx: &Transaction<'_>,
    group: &str,
    user: Option<&str>,
    mut room: Room,
) -> Result<Room, Error> {
    let storage = |_: String| Error::Storage;
    if group == guide::GROUP
        || guide_access::require_mutable(tx, group).is_err()
        || guide_access::require_visible(tx, group).is_err()
        || !rules::creator(tx, group, user).map_err(storage)?
    {
        return Err(Error::Denied);
    }
    match user {
        Some(id) if !db::user_can_access_group(tx, id, group).map_err(storage)? => {
            return Err(Error::Denied)
        }
        None if !matches!(
            desktop::startup(tx).map_err(storage)?,
            desktop::Startup::Ready { .. }
        ) || guide::access(tx).map_err(storage)? == Some(guide::Access::Empty) =>
        {
            return Err(Error::Denied)
        }
        _ => {}
    }
    let g = db::get_group(tx, group).map_err(storage)?;
    if g.archived || g.is_system {
        return Err(Error::Denied);
    }
    let members = db::get_members(tx, group).map_err(storage)?;
    let revision = read(tx, group, &members)
        .map_err(storage)?
        .map(|s| s.revision)
        .unwrap_or_default();
    if room.revision != revision {
        return Err(Error::Conflict);
    }
    let mut allowed = visible(&members, group);
    if room
        .actors
        .iter()
        .any(|a| !allowed.remove(a.member_id.as_str()))
    {
        return Err(Error::Invalid);
    }
    room.revision = db::id();
    let value = serde_json::to_string(&room).map_err(|_| Error::Storage)?;
    db::set_setting_str(tx, &key(group), &value).map_err(storage)?;
    if db::get_setting_str(tx, &key(group))
        .map_err(storage)?
        .as_ref()
        != Some(&value)
    {
        return Err(Error::Storage);
    }
    Ok(room)
}

#[cfg(test)]
mod tests;
