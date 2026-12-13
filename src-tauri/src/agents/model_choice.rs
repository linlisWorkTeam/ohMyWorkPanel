//! A member model may be absent from every local catalog. Preserve the
//! supplied identifier verbatim after trimming edges and checking arguments.
use super::cli_switch::{self, Error};
use crate::{db, models::Member};
use rusqlite::{OptionalExtension, Transaction};
use serde::Deserialize;

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    expected_adapter: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    expected_model: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    model: Option<String>,
}

pub(crate) fn normalize(model: Option<&str>) -> db::AppResult<Option<&str>> {
    let Some(raw) = model else { return Ok(None) };
    let name = raw.trim();
    if raw.chars().any(char::is_control) || name.starts_with('-') || name.len() > 512 {
        return Err("模型名称不能包含控制字符、以 - 开头或超过 512 字节。".into());
    }
    // Existing built-ins reserve this literal for their own provider default.
    Ok((!name.is_empty() && name != "default").then_some(name))
}

pub(crate) fn initial<'a>(adapter: &str, model: Option<&'a str>) -> db::AppResult<Option<&'a str>> {
    let model = normalize(model)?;
    if model.is_some() && matches!(adapter, "dsh" | "mock") {
        return Err("此执行器不支持指定模型。".into());
    }
    Ok(model)
}

pub(crate) fn update(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    input: Input,
) -> Result<Member, Error> {
    let (adapter, busy, bot) = cli_switch::inspect_worker(tx, group, member)?;
    if adapter != input.expected_adapter {
        return Err(Error::Stale);
    }
    if busy {
        return Err(Error::Busy);
    }
    let current: Option<String> = tx.query_row(
        "SELECT model FROM agent_profiles WHERE member_id=?1",
        [member],
        |row| row.get(0),
    )?;
    if current != input.expected_model {
        return Err(Error::ModelChanged);
    }
    write(tx, member, &adapter, bot, input.model.as_deref())
}

// Older clients do not carry a compare value. Derive the group and adapter
// from the persisted identity and apply the same current authorization.
pub(crate) fn legacy(
    tx: &Transaction<'_>,
    member: &str,
    model: Option<&str>,
) -> Result<Member, Error> {
    let group: String = tx
        .query_row("SELECT group_id FROM members WHERE id=?1", [member], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or(Error::Missing)?;
    let (adapter, busy, bot) = cli_switch::inspect_worker(tx, &group, member)?;
    if busy {
        return Err(Error::Busy);
    }
    write(tx, member, &adapter, bot, model)
}

pub(super) fn write(
    tx: &Transaction<'_>,
    member: &str,
    adapter: &str,
    bot: bool,
    model: Option<&str>,
) -> Result<Member, Error> {
    if bot && !crate::adapters::chatbot::is_chatbot_adapter(adapter) {
        return Err(Error::Denied);
    }
    if matches!(adapter, "mock" | "dsh") {
        return Err(Error::Invalid);
    }
    let model = normalize(model).map_err(|_| Error::Invalid)?;
    if adapter == "opencode"
        && !model.is_some_and(super::effort::opencode_model)
        && super::effort::load(tx, member, adapter)
            .map_err(|_| Error::ClearEffort)?
            .is_some()
    {
        return Err(Error::ClearEffort);
    }
    db::set_member_model(tx, member, model).map_err(|_| Error::Storage)?;
    let saved = db::get_member(tx, member).map_err(|_| Error::Storage)?;
    if saved.adapter.as_deref() != Some(adapter) || saved.model.as_deref() != model {
        return Err(Error::Storage);
    }
    Ok(saved)
}
