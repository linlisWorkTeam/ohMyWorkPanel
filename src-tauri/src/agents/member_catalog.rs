//! Member-scoped discovery. No cache and no implicit refresh during startup.
//! Drop the SQLite read transaction before any HTTP or native request, then
//! recheck the actor and the exact member profile before returning the list.
use super::{
    cli_switch::{self, Error},
    model_choice,
};
use crate::{
    adapters::{chatbot, AdapterKind},
    db,
};
use rusqlite::Transaction;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod http;
#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
    expected_adapter: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    member_id: String,
    adapter: String,
    source: &'static str,
    models: Vec<String>,
}

// Deliberately not serializable or printable. Keep the stored representation
// here and decrypt it just for the intended member's service.
#[derive(PartialEq, Eq)]
pub(crate) struct Snapshot {
    member_id: String,
    adapter: String,
    bot: bool,
    endpoint: Option<String>,
    secret: Option<String>,
    executable: Option<String>,
    model: Option<String>,
    updated: i64,
}

pub(crate) fn snapshot(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    input: &Input,
) -> Result<Snapshot, Error> {
    let (adapter, _, bot) = cli_switch::inspect_worker(tx, group, member)?;
    if input.expected_adapter.is_empty()
        || input
            .expected_adapter
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(Error::Invalid);
    }
    if input.expected_adapter != adapter {
        return Err(Error::Stale);
    }
    if bot && !chatbot::is_chatbot_adapter(&adapter) {
        return Err(Error::Denied);
    }
    tx.query_row(
        "SELECT api_url,api_key,executable_path,model,updated_at
         FROM agent_profiles WHERE member_id=?1",
        [member],
        |row| {
            Ok(Snapshot {
                adapter,
                bot,
                member_id: member.to_owned(),
                endpoint: row.get(0)?,
                secret: row.get(1)?,
                executable: row.get(2)?,
                model: row.get(3)?,
                updated: row.get(4)?,
            })
        },
    )
    .map_err(Error::from)
}

enum Provider {
    Http(String),
    Native,
    None,
}

impl Snapshot {
    fn provider(&self, desktop: bool) -> Provider {
        let base = self.endpoint.as_deref().filter(|v| !v.is_empty());
        let has_key = self.secret.as_deref().is_some_and(|v| !v.is_empty());
        if base.is_some_and(|url| url.trim() != url) {
            return Provider::None;
        }
        if self.bot {
            return chatbot::resolve_base_url(&self.adapter, base)
                .ok()
                .filter(|_| has_key)
                .map_or(Provider::None, Provider::Http);
        }
        if !desktop {
            return Provider::None;
        }
        if has_key || base.is_some() {
            return match (self.adapter.as_str(), has_key, base) {
                ("codex", true, Some(url)) => Provider::Http(url.trim_end_matches('/').to_owned()),
                _ => Provider::None,
            };
        }
        if !matches!(
            self.adapter.as_str(),
            "codex" | "cursor" | "opencode" | "openclaw"
        ) {
            return Provider::None;
        }
        if let Some(path) = self.executable.as_deref().filter(|v| !v.is_empty()) {
            let default = AdapterKind::parse(&self.adapter)
                .ok()
                .and_then(|kind| kind.default_executable());
            if default != Some(path) {
                return Provider::None;
            }
        }
        Provider::Native
    }

    pub(crate) async fn fetch(&self, desktop: bool) -> Vec<String> {
        let ids = match self.provider(desktop) {
            Provider::Http(url) => {
                let Some(key) = self
                    .secret
                    .as_deref()
                    .and_then(|v| db::decrypt_secret(v).ok())
                else {
                    return vec![];
                };
                http::get(&url, &key).await.unwrap_or_default()
            }
            Provider::Native => super::model_catalog::native_models(&self.adapter).await,
            Provider::None => vec![],
        };
        candidates(ids)
    }

    pub(crate) fn finish(self, current: Self, models: Vec<String>) -> Result<Catalog, Error> {
        if self != current {
            return Err(Error::ModelChanged);
        }
        Ok(Catalog {
            member_id: self.member_id,
            adapter: self.adapter,
            source: if models.is_empty() {
                "fallback"
            } else {
                "live"
            },
            models,
        })
    }
}

fn candidates(ids: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    ids.into_iter()
        .filter(|id| {
            !id.chars().any(char::is_whitespace)
                && matches!(model_choice::normalize(Some(id)), Ok(Some(_)))
                && seen.insert(id.clone())
        })
        .take(500)
        .collect()
}
