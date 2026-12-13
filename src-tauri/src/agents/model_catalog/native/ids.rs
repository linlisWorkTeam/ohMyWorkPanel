//! Allow only identifiers from each tool's model column. Labels, account
//! details, path-like log lines, and diagnostics are not candidates.
use super::MAX_ITEMS;
use std::collections::HashSet;

fn plausible(id: &str) -> bool {
    if !(1..=512).contains(&id.len())
        || id == "default"
        || !id
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || b"/-_.:+[],=".contains(&x))
        || (id.contains('=') && !(id.contains('[') && id.ends_with(']')))
    {
        return false;
    }
    id.split('/').all(|part| {
        if !part
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        {
            return false;
        }
        let key = part.to_ascii_lowercase();
        !matches!(
            key.as_str(),
            "warn"
                | "warning"
                | "error"
                | "debug"
                | "stderr"
                | "info"
                | "trace"
                | "secret"
                | "bearer"
                | "token"
                | "password"
        ) && ![
            "sk-",
            "sk_",
            "ghp_",
            "github_pat_",
            "xoxb-",
            "eyj",
            "akia",
            "api_key",
            "api-key",
            "secret-",
            "token-",
            "password:",
        ]
        .iter()
        .any(|prefix| key.starts_with(prefix))
    })
}

fn ids<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .filter(|id| plausible(id) && seen.insert(*id))
        .take(MAX_ITEMS)
        .map(str::to_owned)
        .collect()
}

pub(in crate::agents::model_catalog) fn cursor(text: &str) -> Vec<String> {
    ids(text.lines().filter_map(|line| {
        let (id, label) = line
            .trim()
            .split_once(" - ")
            .or_else(|| line.trim().split_once(" — "))?;
        (!label.is_empty()).then_some(id.trim())
    }))
}

pub(super) fn parse(adapter: &str, text: &str) -> Option<Vec<String>> {
    match adapter {
        "cursor" => Some(cursor(text)),
        "opencode" => Some(ids(text
            .lines()
            .map(str::trim)
            .filter(|id| id.contains('/')))),
        "openclaw" => {
            let catalog: serde_json::Value = serde_json::from_str(text).ok()?;
            let rows = catalog.get("models")?.as_array()?;
            Some(ids(rows
                .iter()
                .filter(|row| {
                    row.get("available").is_none_or(|v| v == true)
                        && row.get("missing").is_none_or(|v| v == false)
                })
                .filter_map(|row| row.get("key")?.as_str())))
        }
        _ => None,
    }
}

pub(super) fn codex(rows: &[serde_json::Value]) -> Vec<String> {
    ids(rows
        .iter()
        .filter(|row| row.get("hidden").is_none_or(|v| v == false))
        .filter_map(|row| row.get("model").or_else(|| row.get("id"))?.as_str()))
}
