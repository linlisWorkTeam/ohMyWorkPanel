//! The legacy catalog remains static. Native catalogs belong to a single
//! user-initiated desktop request and are never cached across members.
use crate::adapters::models as static_models;
use serde::Serialize;
use std::collections::HashMap;

mod native;
pub(crate) use native::native_models;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentModelsResponse {
    pub adapters: HashMap<String, Vec<String>>,
    pub cursor_source: String,
    pub cursor_synced_at: Option<i64>,
    /// Legacy clients expose these limitations of the group-wide catalog.
    pub todos: Vec<String>,
}

/// Extract model IDs only. Never return a command's labels or diagnostics.
pub fn parse_cursor_list_models(output: &str) -> Vec<String> {
    native::cursor(output)
}

fn static_adapter_models(adapter: &str) -> Vec<String> {
    static_models::models_for_adapter(adapter)
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

pub fn catalog_response() -> AgentModelsResponse {
    let mut adapters = HashMap::new();
    for key in [
        "codex",
        "cursor",
        "claude-code",
        "opencode",
        "openclaw",
        "chatbot-deepseek",
        "chatbot-opencode-go",
        "mock",
    ] {
        let models = static_adapter_models(key);
        if !models.is_empty() || matches!(key, "mock" | "cursor") {
            adapters.insert(key.to_string(), models);
        }
    }

    AgentModelsResponse {
        adapters,
        cursor_source: "fallback".into(),
        cursor_synced_at: None,
        todos: vec![
            "Codex, Cursor, OpenCode and OpenClaw use explicit member refresh on desktop.".into(),
            "Claude Code uses built-in suggestions.".into(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_list_models_sample() {
        let raw = r#"Available models

auto - Auto (default)
cursor-grok-4.6-high-fast - Cursor Grok 4.6 Fast
cursor-grok-4.6-xhigh - Cursor Grok 4.6 Extra High
composer-2.5 - Composer 2.5

Tip: use --model <id>
"#;
        let ids = parse_cursor_list_models(raw);
        assert_eq!(
            ids,
            vec![
                "auto",
                "cursor-grok-4.6-high-fast",
                "cursor-grok-4.6-xhigh",
                "composer-2.5",
            ]
        );
    }

    #[test]
    fn catalog_includes_cursor_and_todos() {
        let resp = catalog_response();
        assert_eq!(resp.cursor_source, "fallback");
        assert!(resp.cursor_synced_at.is_none());
        assert_eq!(resp.adapters["cursor"], static_adapter_models("cursor"));
        assert!(resp.adapters.contains_key("codex"));
        assert!(resp.todos.iter().any(|t| t.contains("Codex")));
    }
}
