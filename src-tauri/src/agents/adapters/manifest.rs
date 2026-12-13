//! Built-in CLI catalog. The internal manifest schema remains available
//! to deterministic adapter fixtures; no user or host directory is loaded.

use super::{
    find_executable_path,
    parse::{DeltaMode, ParsedEvent},
    session, AdapterKind,
};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StreamDialect {
    #[default]
    Jsonl,
    Plain,
    #[serde(rename = "cursor-stream-json")]
    CursorStreamJson,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterManifest {
    pub id: String,
    #[serde(default)]
    pub display_name: String,
    pub executables: Vec<String>,
    pub args: Vec<String>,
    #[serde(default)]
    pub stream: StreamDialect,
    #[serde(default)]
    pub resume_flag: Option<String>,
    #[serde(default)]
    pub model_flag: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterCatalogItem {
    pub id: String,
    pub display_name: String,
    pub source: String,
}

#[derive(Debug, Clone)]
pub enum SpawnSpec {
    Builtin(AdapterKind),
    Manifest(AdapterManifest),
}

#[cfg(test)]
fn id_ok(id: &str) -> bool {
    let b = id.as_bytes();
    if b.is_empty() {
        return false;
    }
    let mut start = true;
    for &c in b {
        if start {
            if !c.is_ascii_lowercase() && !c.is_ascii_digit() {
                return false;
            }
            start = false;
            continue;
        }
        if c == b'-' {
            start = true;
            continue;
        }
        if !c.is_ascii_lowercase() && !c.is_ascii_digit() {
            return false;
        }
    }
    !start && id.is_ascii()
}

#[cfg(test)]
fn looks_like_shell(arg: &str) -> bool {
    let lower = arg.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "sh" | "bash" | "zsh" | "cmd" | "cmd.exe" | "powershell" | "powershell.exe" | "-c" | "/c"
    ) || arg.contains("&&")
        || arg.contains("||")
        || arg.contains(';')
        || arg.contains('|')
        || arg.contains('`')
        || arg.contains("$(")
}

fn implicit_resume(arg: &str) -> bool {
    matches!(
        arg.trim().split('=').next(),
        Some("--last" | "--continue" | "continue")
    )
}

#[cfg(test)]
fn session_flag(arg: &str) -> bool {
    matches!(
        arg.trim().split('=').next(),
        Some("--resume" | "--session" | "--session-id")
    )
}

#[cfg(test)]
pub fn validate_manifest(m: &AdapterManifest) -> Result<(), String> {
    let resume = m
        .resume_flag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if resume.is_some_and(|s| {
        implicit_resume(s)
            || looks_like_shell(s)
            || s.contains('=')
            || s.contains(char::is_whitespace)
    }) || m
        .model_flag
        .as_deref()
        .is_some_and(|s| implicit_resume(s) || session_flag(s))
        || m.args.iter().enumerate().any(|(i, arg)| {
            implicit_resume(arg)
                || ((session_flag(arg) || Some(arg.as_str()) == resume)
                    && (arg.contains('=')
                        || m.args.get(i + 1).map(String::as_str) != Some("{session}")))
        })
    {
        return Err("清单必须使用独立的会话占位符或恢复参数，不能指定固定或最近的会话。".into());
    }
    if !id_ok(&m.id) {
        return Err(format!("适配器 id 非法：{}", m.id));
    }
    if m.executables.is_empty() {
        return Err("executables 不能为空".into());
    }
    for exe in &m.executables {
        let base = Path::new(exe)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(exe);
        if exe.trim().is_empty() || looks_like_shell(exe) || looks_like_shell(base) {
            return Err(format!("拒绝以 shell 作为可执行文件：{exe}"));
        }
    }
    if m.args.iter().all(|a| a != "{prompt}") {
        return Err("args 必须包含独立的 {prompt} 元素".into());
    }
    for a in &m.args {
        if looks_like_shell(a) {
            return Err(format!("拒绝 shell argv：{a}"));
        }
        if a == "{prompt}" || a == "{model}" || a == "{session}" {
            continue;
        }
        if a.contains('{') || a.contains('}') {
            return Err("占位符必须单独占一个 argv 元素".into());
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn parse_manifest_bytes(raw: &[u8]) -> Result<AdapterManifest, String> {
    let mut m: AdapterManifest =
        serde_json::from_slice(raw).map_err(|e| format!("解析 adapter.json：{e}"))?;
    if m.display_name.trim().is_empty() {
        m.display_name = m.id.clone();
    }
    validate_manifest(&m)?;
    Ok(m)
}

pub fn expand_args(
    m: &AdapterManifest,
    prompt: &str,
    model: Option<&str>,
    session: Option<&str>,
) -> Vec<String> {
    let model = model
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "default");
    let session = session.map(str::trim).filter(|s| !s.is_empty());
    let mut out = Vec::new();
    for a in &m.args {
        match a.as_str() {
            "{prompt}" => out.push(prompt.to_string()),
            "{model}" => {
                if let Some(model) = model {
                    out.push(model.to_string());
                } else if out.last().map(|s| s.starts_with('-')).unwrap_or(false) {
                    out.pop();
                }
            }
            "{session}" => {
                if let Some(session) = session {
                    out.push(session.to_string());
                } else if out.last().map(|s| s.starts_with('-')).unwrap_or(false) {
                    out.pop();
                }
            }
            other => out.push(other.to_string()),
        }
    }
    if let Some(flag) = m
        .model_flag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(model) = model.filter(|_| !m.args.iter().any(|a| a == "{model}")) {
            out.push(flag.to_string());
            out.push(model.to_string());
        }
    }
    if let Some(flag) = m
        .resume_flag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(session) = session.filter(|_| !m.args.iter().any(|a| a == "{session}")) {
            // insert after first arg-ish: prepend flag+session like cursor --resume
            let sid = session.to_string();
            if !out.iter().any(|x| x == flag) {
                out.insert(0, flag.to_string());
                out.insert(1, sid);
            }
        }
    }
    out
}

/// Kept for callers of reload_cli_adapter_manifests. The built-in catalog
/// is immutable and reload must never consult environment variables or files.
pub fn reload_manifests() {}

pub fn resolve_adapter(name: &str) -> Result<SpawnSpec, String> {
    AdapterKind::parse(name.trim()).map(SpawnSpec::Builtin)
}

pub fn candidates(name: &str) -> Result<Vec<String>, String> {
    Ok(resolve_adapter(name)?.candidates())
}

pub fn catalog() -> Vec<AdapterCatalogItem> {
    builtin_catalog()
}

pub fn builtin_catalog() -> Vec<AdapterCatalogItem> {
    [
        ("mock", "模拟 Agent（推荐体验）"),
        ("codex", "Codex CLI"),
        ("openclaw", "OpenClaw"),
        ("cursor", "Cursor CLI（agent/cursor-agent）"),
        ("claude-code", "Claude Code"),
        ("opencode", "OpenCode"),
        ("dsh", "DeepSeek Harness（dsh）"),
    ]
    .into_iter()
    .map(|(id, display_name)| AdapterCatalogItem {
        id: id.into(),
        display_name: display_name.into(),
        source: "builtin".into(),
    })
    .collect()
}

impl SpawnSpec {
    /// Resolve the executable from the same specification as the checked flags.
    pub(crate) fn candidates(&self) -> Vec<String> {
        match self {
            Self::Builtin(kind) => kind
                .candidate_executables()
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            Self::Manifest(m) => m.executables.clone(),
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Self::Builtin(k) => k.as_str(),
            Self::Manifest(m) => &m.id,
        }
    }

    pub fn builtin_kind(&self) -> Option<AdapterKind> {
        match self {
            Self::Builtin(k) => Some(*k),
            Self::Manifest(_) => None,
        }
    }

    pub fn persists_session(&self) -> bool {
        match self {
            Self::Builtin(k) => !matches!(k, AdapterKind::Mock | AdapterKind::Dsh),
            Self::Manifest(m) => {
                m.stream != StreamDialect::Plain
                    && (m.args.iter().any(|arg| arg == "{session}")
                        || m.resume_flag
                            .as_deref()
                            .is_some_and(|flag| !flag.trim().is_empty() && !implicit_resume(flag)))
            }
        }
    }

    pub fn timeout_secs(&self, fallback: u64) -> u64 {
        match self {
            Self::Manifest(m) => m.timeout_secs.unwrap_or(fallback),
            _ => fallback,
        }
    }

    pub fn build_args(
        &self,
        prompt: &str,
        session_id: Option<&str>,
        model: Option<&str>,
    ) -> Vec<String> {
        match self {
            Self::Builtin(k) => k.build_args(prompt, session_id, model),
            Self::Manifest(m) => expand_args(
                m,
                prompt,
                model,
                session_id
                    .filter(|id| self.persists_session() && super::valid_session_id(self.id(), id)),
            ),
        }
    }

    pub fn parse_event(&self, line: &str) -> ParsedEvent {
        match self {
            Self::Builtin(k) => k.parse_event(line),
            Self::Manifest(m) => match m.stream {
                StreamDialect::Plain => ParsedEvent {
                    channel: "final".into(),
                    text: line.to_string(),
                    session_id: None,
                    mode: DeltaMode::Append,
                },
                StreamDialect::Jsonl | StreamDialect::CursorStreamJson => {
                    let mut event = session::parse(&m.id, None, line);
                    if !self.persists_session() {
                        event.session_id = None;
                    }
                    event
                }
            },
        }
    }

    pub fn resolve_executable(&self, configured: Option<&str>) -> Result<String, String> {
        match self {
            Self::Builtin(k) => k.resolve_executable(configured),
            Self::Manifest(m) => resolve_from_candidates(&m.executables, configured),
        }
    }
}

pub fn resolve_from_candidates(
    candidates: &[String],
    configured: Option<&str>,
) -> Result<String, String> {
    if let Some(path) = configured
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|s| !s.starts_with("http://") && !s.starts_with("https://"))
    {
        return Ok(path.to_string());
    }
    if candidates.is_empty() {
        return Err("此适配器暂未提供运行器。".into());
    }
    for name in candidates {
        if let Some(full) = find_executable_path(name) {
            return Ok(full);
        }
        #[cfg(windows)]
        {
            if let Some(npm_path) = super::find_in_npm(name) {
                return Ok(npm_path);
            }
        }
    }
    Ok(candidates[0].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_json() -> String {
        r#"{
          "id": "acme-cli",
          "displayName": "Acme CLI",
          "executables": ["acme", "acme-cli"],
          "args": ["run", "{prompt}", "--json"],
          "stream": "jsonl"
        }"#
        .into()
    }

    #[test]
    fn parse_accepts_p0_shape() {
        let m = parse_manifest_bytes(sample_json().as_bytes()).unwrap();
        assert_eq!(m.id, "acme-cli");
        assert_eq!(m.executables[0], "acme");
    }

    #[test]
    fn prompt_is_own_argv_element() {
        let m = parse_manifest_bytes(sample_json().as_bytes()).unwrap();
        let args = expand_args(&m, "do work", None, None);
        assert_eq!(args, vec!["run", "do work", "--json"]);
        assert_eq!(args.iter().filter(|a| *a == "do work").count(), 1);
    }

    #[test]
    fn interpolated_placeholder_rejected() {
        let raw = r#"{
          "id": "bad-cli",
          "executables": ["bad"],
          "args": ["run {prompt}", "{prompt}"]
        }"#;
        let err = parse_manifest_bytes(raw.as_bytes()).unwrap_err();
        assert!(err.contains("占位符"), "{err}");
    }

    #[test]
    fn shell_c_rejected() {
        let raw = r#"{
          "id": "evil-cli",
          "executables": ["sh"],
          "args": ["-c", "{prompt}"]
        }"#;
        let err = parse_manifest_bytes(raw.as_bytes()).unwrap_err();
        assert!(err.contains("shell") || err.contains("拒绝"), "{err}");
    }

    #[test]
    fn unknown_id_still_errors() {
        let err = resolve_adapter("unknown").unwrap_err();
        assert!(err.contains("不支持"), "{err}");
    }

    #[test]
    fn builtin_cursor_still_resolves() {
        match resolve_adapter("cursor").unwrap() {
            SpawnSpec::Builtin(AdapterKind::Cursor) => {}
            other => panic!("expected builtin cursor, got {}", other.id()),
        }
    }

    #[test]
    fn an_internal_manifest_does_not_register_a_provider() {
        let m = parse_manifest_bytes(sample_json().as_bytes()).unwrap();
        let spec = SpawnSpec::Manifest(m);
        assert_eq!(spec.id(), "acme-cli");
        assert_eq!(spec.candidates(), ["acme", "acme-cli"]);
        assert!(resolve_adapter("acme-cli").is_err());
        assert!(catalog().iter().all(|i| i.source == "builtin"));
    }

    #[test]
    fn omits_optional_model_placeholder() {
        let raw = r#"{
          "id": "acme-cli",
          "executables": ["acme"],
          "args": ["run", "{prompt}", "--model", "{model}"]
        }"#;
        let m = parse_manifest_bytes(raw.as_bytes()).unwrap();
        assert_eq!(expand_args(&m, "x", None, None), vec!["run", "x"]);
        assert_eq!(
            expand_args(&m, "x", Some("grok"), None),
            vec!["run", "x", "--model", "grok"]
        );
    }
}
