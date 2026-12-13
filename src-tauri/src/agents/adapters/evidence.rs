//! Structured delivery data supplied by one adapter invocation.
use super::AdapterKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Evidence {
    // Internal signal only. Free-form reports cannot set it.
    #[serde(skip)]
    pub cli_login_expired: bool,
    pub files: Vec<String>,
    pub diff: Option<String>,
    pub tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usd_micros: Option<u64>,
    pub tests: Vec<String>,
    pub artifacts: Vec<String>,
}

const MAX_FILES: usize = 32;
const MAX_PATH_BYTES: usize = 512;
const MAX_DIFF_BYTES: usize = 16 * 1024;

// OpenAI-compatible ChatBot responses can omit the total. Both counters
// are required in that case. Some local proxies send all-zero placeholders.
pub(super) fn chatbot(value: &Value) -> Evidence {
    Evidence {
        usd_micros: usd_micros(&value["usage"]["cost_usd"]),
        tokens: usage(&value["usage"], "prompt_tokens", "completion_tokens", &[]),
        ..Evidence::default()
    }
}

// Only explicitly USD-denominated numeric fields are accepted. Bound
// individual values to avoid saturating a cast on malformed provider data.
fn usd_micros(value: &Value) -> Option<u64> {
    let amount = value.as_f64()?;
    if !(0.0..=1_000_000_000.0).contains(&amount) {
        return None;
    }
    Some((amount * 1_000_000.0).round() as u64)
}

fn usage(value: &Value, input: &str, output: &str, extra: &[&str]) -> Option<u64> {
    if let Some(total) = value.get("total_tokens") {
        return total.as_u64().filter(|n| *n > 0);
    }
    let mut count = value[input]
        .as_u64()?
        .checked_add(value[output].as_u64()?)?;
    for field in extra {
        if let Some(item) = value.get(*field) {
            count = count.checked_add(item.as_u64()?)?;
        }
    }
    (count > 0).then_some(count)
}

// This is display metadata only. Normalize provider paths lexically without
// inspecting the (possibly shared) checkout or opening the named files.
fn relative_path(workspace: &Path, path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let root = workspace.to_str()?.replace('\\', "/");
    let path = normalized
        .strip_prefix(root.trim_end_matches('/'))
        .and_then(|s| s.strip_prefix('/'))
        .unwrap_or(&normalized);
    let path = path.strip_prefix("./").unwrap_or(path);
    if path.len() > MAX_PATH_BYTES
        || path.trim().is_empty()
        || path.contains(':')
        || path.chars().any(char::is_control)
        || path.split('/').any(|s| matches!(s, "" | "." | ".."))
    {
        return None;
    }
    Some(path.to_string())
}

/// Scoped to one invocation. Newly observed file names are deltas, while
/// provider usage and the combined explicit patches are replacement snapshots.
/// None of these wire formats identifies test results or deliverable files.
/// Commands, tool text and assistant prose must not be promoted to either.
#[derive(Default)]
pub(super) struct Collector {
    files: Vec<String>,
    patches: Vec<String>,
    tokens: u64,
    usd_micros: Option<u64>,
}

impl Collector {
    pub(super) fn observe(
        &mut self,
        kind: AdapterKind,
        value: &Value,
        workspace: &Path,
    ) -> Option<Evidence> {
        let v = &value["usage"];
        let ty = value["type"].as_str()?;
        if kind != AdapterKind::Mock
            && matches!(ty, "error" | "turn.failed")
            && matches!(
                value["error"]["code"].as_str(),
                Some("login_expired" | "session_expired" | "refresh_token_expired")
            )
        {
            return Some(Evidence {
                cli_login_expired: true,
                ..Evidence::default()
            });
        }
        let cost = match (kind, ty) {
            (AdapterKind::ClaudeCode, "result") => usd_micros(&value["total_cost_usd"]),
            _ => None,
        };
        let tokens = match (kind, ty) {
            (AdapterKind::Codex, "item.completed") => {
                return self.file_change(&value["item"], workspace)
            }
            // Codex input_tokens already includes cached_input_tokens.
            (AdapterKind::Codex, "turn.completed") => {
                usage(v, "input_tokens", "output_tokens", &[])
            }
            // Claude's cache reads and writes are separate from ordinary input.
            // Only the result envelope is cumulative; ignore assistant chunks.
            (AdapterKind::ClaudeCode, "result") => usage(
                v,
                "input_tokens",
                "output_tokens",
                &["cache_creation_input_tokens", "cache_read_input_tokens"],
            ),
            // Cursor result usage is a single snapshot in stream-json.
            (AdapterKind::Cursor, "result") => usage(v, "inputTokens", "outputTokens", &[]),
            _ => None,
        };
        let next = tokens.filter(|&n| n > self.tokens);
        let price = cost.filter(|n| self.usd_micros.is_none_or(|prior| *n > prior));
        if next.is_none() && price.is_none() {
            return None;
        }
        if let Some(value) = next {
            self.tokens = value;
        }
        if price.is_some() {
            self.usd_micros = price;
        }
        Some(Evidence {
            tokens: next,
            usd_micros: price,
            ..Evidence::default()
        })
    }

    fn file_change(&mut self, item: &Value, workspace: &Path) -> Option<Evidence> {
        if item["type"] != "file_change" || item.get("status").is_some_and(|s| s != "completed") {
            return None;
        }
        let mut delta = Evidence::default();
        let had_patches = self.patches.len();
        let combined = item["diff"].as_str();
        let changes = item["changes"].as_array()?;
        let mut all_in_scope = !changes.is_empty();
        for change in changes {
            let Some(path) = change["path"]
                .as_str()
                .and_then(|p| relative_path(workspace, p))
            else {
                all_in_scope = false;
                continue;
            };
            if !self.files.contains(&path) {
                if self.files.len() == MAX_FILES {
                    all_in_scope = false;
                    continue;
                }
                self.files.push(path.clone());
                delta.files.push(path);
            }
            if combined.is_none() {
                if let Some(diff) = change["diff"].as_str() {
                    self.push_patch(diff);
                }
            }
        }
        // An aggregate patch cannot be safely split by path.
        if let Some(diff) = combined.filter(|_| all_in_scope) {
            self.push_patch(diff);
        }
        if self.patches.len() != had_patches {
            delta.diff = Some(self.patches.join("\n"));
        }
        (!delta.files.is_empty() || delta.diff.is_some()).then_some(delta)
    }

    fn push_patch(&mut self, diff: &str) {
        if self.patches.len() >= MAX_FILES
            || diff.len() > MAX_DIFF_BYTES
            || diff.trim().is_empty()
            || self.patches.iter().any(|d| d == diff)
        {
            return;
        }
        let used: usize = self.patches.iter().map(|patch| patch.len() + 1).sum();
        if used + diff.len() <= MAX_DIFF_BYTES {
            self.patches.push(diff.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{manifest::SpawnSpec, parse_stream_event};
    use super::*;
    use serde_json::json;

    #[test]
    fn login_expired_requires_an_explicit_error_code() {
        let mut collector = Collector::default();
        for event in [
            json!({"type":"item.completed","item":{"type":"agent_message","text":"login_expired"},"error":{"code":"login_expired"}}),
            json!({"type":"error","error":{"message":"401 login_expired","code":"invalid_api_key"}}),
            json!({"type":"error","error":{"message":"session_expired"}}),
        ] {
            assert!(observe(&mut collector, AdapterKind::Codex, &event).is_none());
        }
        for code in ["login_expired", "session_expired", "refresh_token_expired"] {
            let event = json!({"type":"turn.failed","error":{"message":"private","code":code}});
            let e = observe(&mut collector, AdapterKind::Codex, &event).unwrap();
            assert!(e.cli_login_expired);
            assert!(observe(&mut collector, AdapterKind::Mock, &event).is_none());
            assert_eq!(
                serde_json::to_value(&e).unwrap(),
                serde_json::to_value(Evidence::default()).unwrap()
            );
        }
    }

    #[test]
    fn explicit_cost_is_independent_of_token_and_message_content() {
        let mut collector = Collector::default();
        let event = json!({"type":"result","total_cost_usd":0.0012345});
        let cost = observe(&mut collector, AdapterKind::ClaudeCode, &event).unwrap();
        assert_eq!(cost.usd_micros, Some(1235));
        assert_eq!(cost.tokens, None);
        assert!(observe(&mut collector, AdapterKind::ClaudeCode, &event).is_none());
        assert!(observe(
            &mut collector,
            AdapterKind::ClaudeCode,
            &json!({"type":"assistant","total_cost_usd":1})
        )
        .is_none());
        assert_eq!(
            chatbot(&json!({"usage":{"cost_usd":0}})).usd_micros,
            Some(0)
        );
        for input in [
            json!({"cost":2}),
            json!({"cost_usd":-1}),
            json!({"cost_usd":"9"}),
            json!({"cost_usd":1e14}),
        ] {
            assert_eq!(
                chatbot(&json!({"usage":input,"content":"total_cost_usd 9"})).usd_micros,
                None
            );
        }
    }

    #[test]
    fn stream_callback_precedes_text_filter_and_respects_manifest_origin() {
        let manifest = SpawnSpec::Manifest(
            serde_json::from_value(json!({
                "id":"codex","executables":["codex"],"args":[]
            }))
            .unwrap(),
        );
        let builtin = SpawnSpec::Builtin(AdapterKind::Codex);
        let mut collector = Collector::default();
        let line = r#"{"type":"turn.completed","usage":{"total_tokens":30}}"#;
        let mut callbacks = Vec::new();
        for spec in [&manifest, &builtin, &builtin] {
            let parsed = parse_stream_event(
                spec,
                line,
                Path::new("/workspace"),
                &mut collector,
                &mut None,
                &mut |ev| {
                    callbacks.push(ev);
                    Ok(())
                },
            )
            .unwrap();
            assert!(parsed.text.is_empty());
            if matches!(spec, SpawnSpec::Manifest(_)) {
                assert!(callbacks.is_empty());
            }
        }
        assert_eq!(callbacks.len(), 1);
        assert_eq!(callbacks[0].tokens, Some(30));
        let err = parse_stream_event(
            &builtin,
            line,
            Path::new("/workspace"),
            &mut Collector::default(),
            &mut None,
            &mut |_| Err("write rejected".to_string()),
        )
        .unwrap_err();
        assert_eq!(err, "write rejected");
    }

    #[test]
    fn file_limit_and_windows_workspace_are_checked_without_accessing_disk() {
        let mut collector = Collector::default();
        let root = Path::new(r"C:\project");
        let mut changes = vec![
            json!({"path": r"C:\project\..\private"}),
            json!({"path": r"D:\project\other"}),
            json!({"path": r"C:\project\app\one.rs"}),
        ];
        changes.extend((0..40).map(|index| json!({"path":format!("f-{index}")})));
        let value = json!({"type":"item.completed","item":{
            "type":"file_change","status":"completed","changes":changes,
            "diff":"测".repeat(6000)
        }});
        let first = collector.observe(AdapterKind::Codex, &value, root).unwrap();
        assert_eq!(first.files.len(), 32);
        assert_eq!(first.files[0], "app/one.rs");
        assert!(first.diff.is_none());
        assert!(collector
            .observe(AdapterKind::Codex, &value, root)
            .is_none());
    }

    #[test]
    fn rejects_an_aggregate_patch_if_any_path_is_outside_the_project() {
        let event = json!({"type":"item.completed","item":{
            "type":"file_change","status":"completed","changes":[
                {"path":"src/a.rs"},{"path":"/elsewhere/private"}
            ],"diff":"+private"
        }});
        let delta = observe(&mut Collector::default(), AdapterKind::Codex, &event).unwrap();
        assert_eq!(delta.files, ["src/a.rs"]);
        assert_eq!(delta.diff, None);
    }

    #[test]
    fn cursor_only_uses_result_snapshots() {
        let first =
            json!({"type":"result","usage":{"inputTokens":3,"outputTokens":7,"cacheReadTokens":2}});
        let mut collector = Collector::default();
        assert_eq!(
            observe(&mut collector, AdapterKind::Cursor, &first)
                .unwrap()
                .tokens,
            Some(10)
        );
        let second = json!({"type":"result","usage":{"inputTokens":13,"outputTokens":7}});
        assert_eq!(
            observe(&mut collector, AdapterKind::Cursor, &second)
                .unwrap()
                .tokens,
            Some(20)
        );
        assert!(observe(&mut collector, AdapterKind::Cursor, &first).is_none());
        for kind in [
            AdapterKind::OpenClaw,
            AdapterKind::OpenCode,
            AdapterKind::Mock,
            AdapterKind::Dsh,
        ] {
            assert!(observe(&mut Collector::default(), kind, &first).is_none());
        }
    }

    fn observe(collector: &mut Collector, kind: AdapterKind, value: &Value) -> Option<Evidence> {
        collector.observe(kind, value, Path::new("/workspace"))
    }

    #[test]
    fn codex_empty_text_usage_is_a_snapshot_and_replay_is_ignored() {
        let mut collector = Collector::default();
        let event = json!({"type":"turn.completed","usage":{
            "input_tokens":12, "cached_input_tokens":5, "output_tokens":3
        }});
        assert!(
            crate::agents::adapters::parse::parse_agent_event(&event.to_string())
                .text
                .is_empty()
        );
        let first = observe(&mut collector, AdapterKind::Codex, &event).unwrap();
        assert_eq!(
            first,
            Evidence {
                tokens: Some(15),
                ..Default::default()
            }
        );
        assert_eq!(observe(&mut collector, AdapterKind::Codex, &event), None);
        assert_eq!(observe(&mut collector, AdapterKind::Dsh, &event), None);
        assert_eq!(observe(&mut collector, AdapterKind::Cursor, &event), None);
        assert_eq!(
            observe(&mut Collector::default(), AdapterKind::Codex, &event),
            Some(first)
        );
    }

    #[test]
    fn completed_changes_are_bounded_relative_and_deduplicated() {
        let mut collector = Collector::default();
        let event = json!({"type":"item.completed","item":{
            "id":"i", "type":"file_change","status":"completed","changes":[
                {"path":"/workspace/src/a.rs","kind":"update","diff":"-before\n+after"},
                {"path":"src\\a.rs","kind":"update"},
                {"path":"src/b.rs","kind":"add"},
                {"path":"../outside"}, {"path":"/workspace2/private"}, {"path":"C:\\private"},
                {"path":"bad\nline"}, {"path":"过".repeat(200)}
            ]
        }});
        let first = observe(&mut collector, AdapterKind::Codex, &event).unwrap();
        assert_eq!(first.files, ["src/a.rs", "src/b.rs"]);
        assert_eq!(first.diff.as_deref(), Some("-before\n+after"));
        let second = json!({"type":"item.completed","item":{
            "id":"j","type":"file_change","status":"completed","changes":[{"path":"src/c.rs","kind":"add"}],
            "diff":"+more"
        }});
        let next = observe(&mut collector, AdapterKind::Codex, &second).unwrap();
        assert_eq!(next.files, ["src/c.rs"]);
        assert_eq!(next.diff.as_deref(), Some("-before\n+after\n+more"));
        assert_eq!(observe(&mut collector, AdapterKind::Codex, &event), None);
    }

    #[test]
    fn ignores_invalid_tool_metadata_and_assistant_claims() {
        let mut collector = Collector::default();
        for event in [
            json!({"type":"item.completed","item":{"type":"file_change","status":"failed","changes":[{"path":"a"}],"diff":"x"}}),
            json!({"type":"item.started","item":{"type":"file_change","changes":[{"path":"a"}]}}),
            json!({"type":"item.completed","item":{"type":"command_execution","command":"cargo test","exit_code":0,"aggregated_output":"PASS","artifacts":["f"]}}),
            json!({"type":"item.completed","item":{"type":"agent_message","changes":[{"path":"a"}],"usage":{"total_tokens":5}}}),
            json!({"type":"turn.completed","usage":{"input_tokens":0,"output_tokens":0}}),
            json!({"type":"turn.completed","usage":{"input_tokens":u64::MAX,"output_tokens":2}}),
        ] {
            assert_eq!(observe(&mut collector, AdapterKind::Codex, &event), None);
        }
    }

    #[test]
    fn chatbot_uses_top_level_provider_usage_and_never_estimates() {
        let message = json!({"content":"long response","usage":{"total_tokens":900}});
        for (usage, expected) in [
            (
                json!({"total_tokens":30, "prompt_tokens":7, "completion_tokens":9}),
                Some(30),
            ),
            (json!({"prompt_tokens":7,"completion_tokens":9}), Some(16)),
            (json!({"prompt_tokens":7}), None),
            (json!({"total_tokens":0}), None),
            (json!({"total_tokens":-2}), None),
            (json!({"total_tokens":"30"}), None),
            (Value::Null, None),
        ] {
            let actual =
                chatbot(&json!({"choices":[{"message":message}],"usage":usage,"files":["a"]}));
            assert_eq!(
                actual,
                Evidence {
                    tokens: expected,
                    ..Default::default()
                }
            );
        }
    }

    #[test]
    fn claude_result_only_counts_each_cache_category_once() {
        let mut collector = Collector::default();
        let usage = json!({"input_tokens":3,"output_tokens":7,"cache_read_input_tokens":20,
            "cache_creation_input_tokens":8,"cache_creation":{"ephemeral_5m_input_tokens":8}});
        let partial = json!({"type":"assistant","message":{"usage":usage}});
        assert_eq!(
            observe(&mut collector, AdapterKind::ClaudeCode, &partial),
            None
        );
        let event = json!({"type":"result","subtype":"success","usage":usage});
        let first = observe(&mut collector, AdapterKind::ClaudeCode, &event).unwrap();
        assert_eq!(first.tokens, Some(38));
        assert_eq!(
            observe(&mut collector, AdapterKind::ClaudeCode, &event),
            None
        );
    }
}
