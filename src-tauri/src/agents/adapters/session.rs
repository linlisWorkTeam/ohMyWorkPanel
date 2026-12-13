//! Each CLI owns its session namespace. Never infer a key from text, tool
//! arguments, or nested output, even if those happen to be valid JSON.
use super::{parse::ParsedEvent, AdapterKind};
use serde_json::Value;

pub(crate) const INVALID_SESSION: &str = "CLI 会话不存在或失效。";

pub(crate) fn valid_session_id(adapter: &str, id: &str) -> bool {
    if id.len() > 128
        || !id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || matches!(
            id.to_ascii_lowercase().as_str(),
            "last" | "latest" | "continue"
        )
    {
        return false;
    }
    match adapter {
        // Codex also accepts a chat name. Never let one stand in for a UUID.
        "codex" | "claude-code" => {
            id.len() == 36 && uuid::Uuid::try_parse(id).is_ok_and(|v| !v.is_nil())
        }
        "opencode" => id.starts_with("ses_") && id.len() > 4,
        "mock" | "dsh" | "chatbot" => false,
        _ => true,
    }
}

pub(super) fn parse(adapter: &str, kind: Option<AdapterKind>, line: &str) -> ParsedEvent {
    match serde_json::from_str(line) {
        Ok(value) => parse_value(adapter, kind, value),
        Err(_) => super::parse::parse_agent_event(line),
    }
}

pub(super) fn parse_value(adapter: &str, kind: Option<AdapterKind>, value: Value) -> ParsedEvent {
    let event = value.get("type").and_then(Value::as_str).unwrap_or("");
    let subtype = value.get("subtype").and_then(Value::as_str);
    let stream_init = event == "system" && (subtype.is_none() || subtype == Some("init"));
    let stream_result = event == "result"
        && subtype == Some("success")
        && value.get("is_error") != Some(&Value::Bool(true));
    let id = match kind {
        Some(AdapterKind::Codex) if event == "thread.started" => value.get("thread_id"),
        Some(AdapterKind::ClaudeCode | AdapterKind::Cursor) if stream_init || stream_result => {
            value.get("session_id")
        }
        Some(AdapterKind::OpenCode) if matches!(event, "step_start" | "text" | "step_finish") => {
            value.get("sessionID").filter(|id| {
                value
                    .pointer("/part/sessionID")
                    .is_none_or(|part| part == *id)
            })
        }
        Some(AdapterKind::OpenClaw)
            if value
                .pointer("/result/payloads")
                .is_some_and(Value::is_array) =>
        {
            value.pointer("/result/meta/agentMeta/sessionId")
        }
        Some(AdapterKind::OpenClaw) if value.get("payloads").is_some_and(Value::is_array) => {
            value.pointer("/meta/agentMeta/sessionId")
        }
        // JSONL manifests declare explicit resume support but no provider-specific protocol.
        None if stream_init || stream_result || event == "session.started" => {
            value.get("session_id").or_else(|| value.get("sessionId"))
        }
        _ => None,
    }
    .and_then(Value::as_str)
    .filter(|id| valid_session_id(adapter, id))
    .map(str::to_owned);
    let mut parsed = super::parse::parse_json_event(value);
    parsed.session_id = id;
    parsed
}

/// A resume error may be retried only when it is the entire diagnostic and
/// there are *no other events*, including tool starts without display text.
pub(super) struct Capture<'a> {
    expected: Option<&'a str>,
    captured: Option<String>,
    has_output: bool,
    invalid_event: bool,
    resuming: bool,
}

impl<'a> Capture<'a> {
    pub(super) fn new(expected: Option<&'a str>, resuming: bool) -> Self {
        Self {
            expected,
            captured: None,
            has_output: false,
            invalid_event: false,
            resuming,
        }
    }

    pub(super) fn observe(&mut self, line: &str) -> bool {
        if self.resuming && !self.has_output && line.contains("error") {
            if let Ok(event) = serde_json::from_str::<Failure>(line) {
                if event.kind == "error" && self.missing(&event.message) {
                    self.invalid_event = true;
                    return true;
                }
            }
        }
        self.has_output |= !line.trim().is_empty();
        false
    }

    fn missing(&self, message: &str) -> bool {
        let Some(id) = self.expected else {
            return false;
        };
        let text = message.trim();
        let text = text.strip_prefix("Error: ").unwrap_or(text);
        let Some(prefix) = text.strip_suffix(id) else {
            return false;
        };
        matches!(
            prefix.to_ascii_lowercase().as_str(),
            "session not found: "
                | "session not found for id: "
                | "invalid session id: "
                | "no conversation found with session id: "
                | "no rollout found for thread id "
                | "no rollout found for session id "
                | "thread not found: "
                | "chat not found: "
                | "no chat found with id: "
        )
    }

    pub(super) fn invalid(&self, stderr: &str, success: bool) -> bool {
        self.resuming
            && !self.has_output
            && ((!success && self.missing(stderr))
                || (self.invalid_event && stderr.trim().is_empty()))
    }

    pub(super) fn failed(&self) -> bool {
        self.invalid_event
    }

    pub(super) fn record(&mut self, event: &mut ParsedEvent) -> Result<(), String> {
        if let Some(id) = event.session_id.take() {
            if self.expected.is_some_and(|prev| prev != id)
                || self.captured.as_ref().is_some_and(|prev| prev != &id)
            {
                return Err("CLI 返回了不一致的会话标识，已停止续接。".into());
            }
            self.captured = Some(id);
        }
        if !event.text.is_empty() {
            event.text = self.redact(&event.text);
        }
        Ok(())
    }

    pub(super) fn redact(&self, text: &str) -> String {
        let mut output = text.to_owned();
        for id in self.expected.into_iter().chain(self.captured.as_deref()) {
            output = output.replace(id, "[会话标识]");
        }
        output
    }

    pub(super) fn finish(self) -> Option<String> {
        self.captured
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Failure {
    #[serde(rename = "type")]
    kind: String,
    message: String,
}
