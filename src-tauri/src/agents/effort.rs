//! Per-member reasoning effort. An absent row preserves native CLI defaults.
use super::cli_switch::{self, Error};
use crate::db;
use rusqlite::{Connection, Transaction};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    pub expected_adapter: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub effort: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub member_id: String,
    pub adapter: String,
    pub effort: Option<String>,
}

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    adapter: String,
    effort: String,
}

fn key(member: &str) -> String {
    format!("worker.effort.{member}")
}

fn supported(adapter: &str, effort: &str) -> bool {
    matches!(adapter, "codex" | "claude-code" | "opencode")
        && matches!(effort, "low" | "medium" | "high")
}

pub(crate) fn opencode_model(model: &str) -> bool {
    model.contains('/')
        && !model.starts_with('-')
        && !model.contains('#')
        && !model
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        && model.split('/').all(|part| !part.is_empty())
}

// Check the adapter at use time as well. A stale or corrupt record must not
// silently turn an explicit choice into a provider default.
pub(crate) fn load(c: &Connection, member: &str, adapter: &str) -> db::AppResult<Option<String>> {
    let Some(raw) = db::get_setting_str(c, &key(member))? else {
        return Ok(None);
    };
    let stored: Stored =
        serde_json::from_str(&raw).map_err(|_| "推理强度设置损坏，请清除后重新配置。")?;
    if stored.adapter != adapter || !supported(adapter, &stored.effort) {
        return Err("推理强度与当前工具不匹配，请清除后重新配置。".into());
    }
    Ok(Some(stored.effort))
}

pub(crate) fn clear(tx: &Transaction<'_>, member: &str) -> db::AppResult<()> {
    let key = key(member);
    tx.execute("DELETE FROM app_settings WHERE key=?1", [&key])
        .map_err(|e| e.to_string())?;
    if db::get_setting_str(tx, &key)?.is_some() {
        return Err("未能清除成员推理强度。".into());
    }
    Ok(())
}

pub(crate) fn get(tx: &Transaction<'_>, group: &str, member: &str) -> Result<View, Error> {
    let (adapter, _) = cli_switch::inspect(tx, group, member)?;
    let effort = load(tx, member, &adapter).map_err(|_| Error::Storage)?;
    Ok(View {
        member_id: member.into(),
        adapter,
        effort,
    })
}

pub(crate) fn update(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    input: Input,
) -> Result<View, Error> {
    cli_switch::check(tx, group, member, &input.expected_adapter)?;
    if let Some(value) = input.effort.as_ref() {
        let adapter = &input.expected_adapter;
        if !supported(adapter, value) {
            return Err(Error::Invalid);
        }
        if adapter == "opencode" {
            let model: Option<String> = tx.query_row(
                "SELECT model FROM agent_profiles WHERE member_id=?1",
                [member],
                |r| r.get(0),
            )?;
            if !model.as_deref().is_some_and(opencode_model) {
                return Err(Error::Invalid);
            }
        }
        let raw = serde_json::to_string(&Stored {
            adapter: adapter.clone(),
            effort: value.clone(),
        })
        .map_err(|_| Error::Storage)?;
        db::set_setting_str(tx, &key(member), &raw).map_err(|_| Error::Storage)?;
    } else {
        // A reset must work even for malformed settings and legacy models.
        clear(tx, member).map_err(|_| Error::Storage)?;
    }
    let saved = get(tx, group, member)?;
    if saved.adapter != input.expected_adapter || saved.effort != input.effort {
        return Err(Error::Storage);
    }
    Ok(saved)
}
