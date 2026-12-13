pub mod chatbot;
mod claude;
pub(crate) mod codex;
pub(crate) const RETIRED: &str =
    "远程和自定义执行器已停用，请移除旧成员后重新添加本地 CLI 或 ChatBot。";
mod cursor;
mod dsh;
pub(crate) mod evidence;
mod invocation;
pub(crate) use invocation::{validate_options, Invocation};
pub mod manifest;
mod mock;
pub mod models;
mod openclaw;
mod opencode;
pub mod parse;
pub(in crate::agents) mod process;
mod session;
#[cfg(test)]
mod session_tests;
pub(crate) use session::{valid_session_id, INVALID_SESSION};
#[cfg(test)]
pub(crate) use session_tests::fixture_cli;
#[cfg(test)]
mod process_tests;
pub(crate) mod runner;

use crate::db::AppResult;
use manifest::SpawnSpec;
use parse::{parse_openclaw_mixed_output, DeltaMode, ParsedEvent};
use std::{
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    time::sleep,
};

pub use mock::STREAM_EVENTS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterKind {
    Mock,
    Codex,
    ClaudeCode,
    OpenCode,
    OpenClaw,
    Cursor,
    Dsh,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AdapterDescriptor {
    key: &'static str,
    label: &'static str,
    needs_member_api_key: bool,
    spawnable: bool,
}

impl AdapterKind {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "mock" => Ok(Self::Mock),
            "codex" => Ok(Self::Codex),
            "claude-code" => Ok(Self::ClaudeCode),
            "opencode" => Ok(Self::OpenCode),
            "openclaw" => Ok(Self::OpenClaw),
            "cursor" => Ok(Self::Cursor),
            "dsh" => Ok(Self::Dsh),
            other => Err(format!("不支持的 Agent 适配器：{other}")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mock => "mock",
            Self::Codex => "codex",
            Self::ClaudeCode => "claude-code",
            Self::OpenCode => "opencode",
            Self::OpenClaw => "openclaw",
            Self::Cursor => "cursor",
            Self::Dsh => "dsh",
        }
    }

    #[cfg(test)]
    const ALL: [AdapterKind; 7] = [
        Self::Mock,
        Self::Codex,
        Self::ClaudeCode,
        Self::OpenCode,
        Self::OpenClaw,
        Self::Cursor,
        Self::Dsh,
    ];

    #[cfg(test)]
    fn descriptor(self) -> AdapterDescriptor {
        let label = match self {
            Self::Mock => "模拟 Agent",
            Self::Codex => "Codex CLI",
            Self::ClaudeCode => "Claude Code",
            Self::OpenCode => "OpenCode",
            Self::OpenClaw => "OpenClaw",
            Self::Cursor => "Cursor CLI",
            Self::Dsh => "DeepSeek Harness",
        };
        AdapterDescriptor {
            key: self.as_str(),
            label,
            needs_member_api_key: false,
            spawnable: !self.candidate_executables().is_empty(),
        }
    }

    pub fn candidate_executables(self) -> &'static [&'static str] {
        match self {
            Self::Mock => &[],
            Self::Codex => &["codex"],
            Self::ClaudeCode => &["claude"],
            Self::OpenCode => &["opencode"],
            Self::OpenClaw => openclaw::candidate_executables(),
            Self::Dsh => dsh::candidate_executables(),
            Self::Cursor => cursor::candidate_executables(),
        }
    }

    pub fn default_executable(self) -> Option<&'static str> {
        self.candidate_executables().first().copied()
    }

    /// Resolve the executable to launch. Configured path wins; otherwise prefer the first
    /// candidate found on PATH, else the preferred default name (for detect/spawn errors).
    pub fn resolve_executable(self, configured: Option<&str>) -> Result<String, String> {
        self.resolve_with(configured, find_executable_on_path)
    }

    fn resolve_with(
        self,
        configured: Option<&str>,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<String, String> {
        // Gateway URLs are not spawnable binaries (common OpenClaw misconfig).
        if let Some(path) = configured
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .filter(|s| !s.starts_with("http://") && !s.starts_with("https://"))
        {
            return Ok(path.to_string());
        }
        let candidates = self.candidate_executables();
        if candidates.is_empty() {
            return Err("此适配器暂未提供运行器。".into());
        }
        for name in candidates {
            if let Some(path) = lookup(name) {
                return Ok(path);
            }
        }
        Ok(self
            .default_executable()
            .unwrap_or(candidates[0])
            .to_string())
    }

    pub fn build_args(
        self,
        prompt: &str,
        session_id: Option<&str>,
        model: Option<&str>,
    ) -> Vec<String> {
        let session_id = session_id.filter(|id| valid_session_id(self.as_str(), id));
        match self {
            Self::Mock => Vec::new(),
            Self::Codex => codex::resume(codex::build_args(prompt, model), session_id),
            Self::ClaudeCode => claude::build_args(prompt, session_id, model),
            Self::OpenCode => opencode::build_args(prompt, session_id, model),
            Self::OpenClaw => openclaw::build_args(prompt, session_id, model),
            Self::Cursor => cursor::build_args(prompt, session_id, model),
            Self::Dsh => dsh::build_args(prompt, session_id, model),
        }
    }

    pub fn parse_event(self, line: &str) -> ParsedEvent {
        session::parse(self.as_str(), Some(self), line)
    }
}

pub(crate) fn candidate_exists(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.is_file()
}

pub(crate) fn find_executable_path(name: &str) -> Option<String> {
    std::env::var("PATH").ok().and_then(|paths| {
        for dir in std::env::split_paths(&paths) {
            #[cfg(windows)]
            {
                // Windows: only match files with executable extensions.
                // Bare names (e.g. Unix scripts without extension) will fail
                // at CreateProcess with "not a valid Win32 application".
                for ext in ["exe", "cmd", "bat", "ps1"] {
                    let full = dir.join(format!("{name}.{ext}"));
                    if candidate_exists(&full) {
                        return Some(full.to_string_lossy().to_string());
                    }
                }
            }
            #[cfg(not(windows))]
            {
                if candidate_exists(&dir.join(name)) {
                    return Some(dir.join(name).to_string_lossy().to_string());
                }
            }
        }
        None
    })
}

/// Public wrapper for agent-config / provisioning: whether a CLI executable (or a Windows
/// shim extension of it) is findable on PATH (incl. npm global on Windows).
pub fn find_executable_on_path(name: &str) -> Option<String> {
    let found = find_executable_path(name);
    #[cfg(windows)]
    {
        found.or_else(|| find_in_npm(name))
    }
    #[cfg(not(windows))]
    {
        found
    }
}

#[cfg(windows)]
pub(crate) fn find_in_npm(name: &str) -> Option<String> {
    let appdata = std::env::var("APPDATA").ok()?;
    let npm_dir = std::path::Path::new(&appdata).join("npm");
    for ext in ["cmd", "exe", "bat", "ps1"] {
        let full = npm_dir.join(format!("{name}.{ext}"));
        if candidate_exists(&full) {
            return Some(full.to_string_lossy().to_string());
        }
    }
    None
}

/// Windows helper: wraps .cmd/.bat through cmd.exe, .ps1 through powershell.exe,
/// so scripts that aren't valid PE executables still work.
#[cfg(windows)]
fn prepare_command(executable: &str) -> Command {
    let lower = executable.to_lowercase();
    if lower.ends_with(".ps1") {
        let mut cmd = Command::new("powershell.exe");
        cmd.arg("-ExecutionPolicy")
            .arg("Bypass")
            .arg("-File")
            .arg(executable);
        cmd
    } else if lower.ends_with(".cmd") || lower.ends_with(".bat") {
        let mut cmd = Command::new("cmd.exe");
        cmd.arg("/c").arg(executable);
        cmd
    } else {
        Command::new(executable)
    }
}

#[cfg(not(windows))]
fn prepare_command(executable: &str) -> Command {
    Command::new(executable)
}

pub async fn run_mock_stream<F, Fut>(
    token: &Arc<AtomicBool>,
    mut on_delta: F,
) -> AppResult<Option<String>>
where
    F: FnMut(String, String, bool) -> Fut,
    Fut: std::future::Future<Output = AppResult<()>>,
{
    for (channel, chunk) in STREAM_EVENTS {
        if token.load(Ordering::SeqCst) {
            return Ok(None);
        }
        on_delta((*channel).to_string(), (*chunk).to_string(), false).await?;
        tokio::select! {
            biased;
            _ = process::cancelled(token) => return Ok(None),
            _ = sleep(Duration::from_millis(280)) => (),
        }
    }
    Ok(None)
}

/// Run adapter process. `on_delta(channel, text, replace)`. Returns captured CLI session id if any.
pub(crate) async fn run_streaming<F, Fut>(
    launch: &Invocation<'_>,
    prompt: &str,
    session_id: Option<&str>,
    token: &Arc<AtomicBool>,
    mut on_delta: F,
    mut on_evidence: impl FnMut(evidence::Evidence) -> AppResult<()>,
) -> AppResult<Option<String>>
where
    F: FnMut(String, String, bool) -> Fut,
    Fut: std::future::Future<Output = AppResult<()>>,
{
    let Invocation {
        spec,
        executable,
        workspace,
        runner,
        timeout_secs,
        auth,
        ..
    } = *launch;
    let adapter = spec.id().to_string();
    let kind = spec.builtin_kind();
    if session_id.is_some_and(|id| !spec.persists_session() || !valid_session_id(spec.id(), id)) {
        return Err("此 CLI 不支持该会话标识，已停止续接。".into());
    }
    // OpenClaw's --agent main can resolve an unrelated default chat. Even
    // isolated runs use a fresh explicit key, trusted only after a matching reply.
    let isolated = (kind == Some(AdapterKind::OpenClaw) && session_id.is_none())
        .then(|| uuid::Uuid::new_v4().to_string());
    let requested = session_id.or(isolated.as_deref());
    let mut capture = session::Capture::new(requested, session_id.is_some());
    if runner.is_none() && (workspace == Path::new("/") || !workspace.exists()) {
        return Err(format!(
            "工作目录无效：{}。请把群工作目录设为具体项目路径（不能是 /）。",
            workspace.display()
        ));
    }
    let args = launch.args(prompt, requested)?;
    let mut command = if let Some(runner) = runner {
        runner.command(executable)?
    } else {
        let executable = executable
            .to_str()
            .ok_or("Agent CLI 路径必须是 Unicode。")?;
        let mut command = prepare_command(executable);
        command.current_dir(workspace);
        command
    };
    command
        .env_remove("OHMYWORKPANEL_GIT_TARGETS_FILE")
        .args(args)
        .stdin(Stdio::null());
    match auth {
        codex::Auth::Native => {
            command.env_remove("OPENAI_API_KEY");
        }
        codex::Auth::Panel { key, .. } => {
            command.env("OHMYWORKPANEL_MEMBER_API_KEY", key);
        }
        codex::Auth::Legacy(member_key)
            if kind == Some(AdapterKind::Codex) && !codex::native_auth_enabled() =>
        {
            let api_key = member_key.as_deref();
            // systemd units usually omit shell OPENAI_API_KEY; fall back to ~/.codex/auth.json
            // (same key OpenCode Zen Go / local Codex CLI already use).
            let key = if runner.is_some() {
                api_key.map(str::to_owned)
            } else {
                codex::resolve_api_key(api_key)
            };
            match key {
                Some(key) => {
                    command.env("OPENAI_API_KEY", key);
                }
                None if runner.is_some() => {
                    return Err("Web Runner 的 Codex 需要为该成员配置 API Key。".into());
                }
                None => {
                    return Err(
                    "Codex 缺少 OPENAI_API_KEY：请在成员 API Key、环境变量 OHMYWORKPANEL_CODEX_API_KEY/OPENAI_API_KEY，或 ~/.codex/auth.json 中配置（OpenCode Go 所用密钥）。"
                        .into(),
                );
                }
            }
        }
        _ => {}
    }

    let manual_openclaw = kind == Some(AdapterKind::OpenClaw)
        && crate::agents::model_choice::normalize(launch.model)?.is_some();
    let mut pending_answer = None;
    let mut openclaw_got_final = false;
    let mut last_failure_hint = None;
    let mut collector = evidence::Collector::default();
    let reported_root = if runner.is_some() {
        Path::new(runner::SANDBOX_WORKSPACE)
    } else {
        workspace
    };
    let output = process::run(
        &mut command,
        runner.is_none(),
        timeout_secs,
        token,
        async |stdout| {
            let mut lines = BufReader::new(stdout).lines();
            let mut openclaw_buf = String::new();
            loop {
                let line = lines
                    .next_line()
                    .await
                    .map_err(|e| format!("读取 Agent 输出失败：{e}"))?;
                // Buffered output can remain immediately ready across many polls.
                if token.load(Ordering::SeqCst) {
                    break;
                }
                let eof = line.is_none();
                if line.as_deref().is_some_and(|s| capture.observe(s)) {
                    tokio::task::yield_now().await;
                    continue;
                }
                let mut event = if kind == Some(AdapterKind::OpenClaw) {
                    // OpenClaw emits pretty-printed objects across multiple lines.
                    if let Some(line) = line {
                        if !openclaw_buf.is_empty() {
                            openclaw_buf.push('\n');
                        }
                        openclaw_buf.push_str(&line);
                        if serde_json::from_str::<serde_json::Value>(openclaw_buf.trim()).is_err() {
                            tokio::task::yield_now().await;
                            continue;
                        }
                    } else if openclaw_buf.trim().is_empty() {
                        break;
                    }
                    let event = spec.parse_event(openclaw_buf.trim());
                    openclaw_buf.clear();
                    event
                } else if let Some(line) = line {
                    parse_stream_event(
                        spec,
                        &line,
                        reported_root,
                        &mut collector,
                        &mut last_failure_hint,
                        &mut on_evidence,
                    )?
                } else {
                    break;
                };
                capture.record(&mut event)?;
                if !event.text.is_empty() {
                    let replace = event.mode == DeltaMode::Replace;
                    if kind == Some(AdapterKind::OpenClaw) && event.channel == "final" {
                        openclaw_got_final = true;
                    }
                    // OpenClaw can print an embedded reply even on failure.
                    // Wait for the exit status before displaying that answer.
                    if manual_openclaw && event.channel == "final" {
                        pending_answer = Some((event.text, replace));
                    } else {
                        on_delta(event.channel, event.text, replace).await?;
                    }
                }
                if eof {
                    break;
                }
                tokio::task::yield_now().await;
            }
            Ok(())
        },
    )
    .await?;
    let Some(output) = output else {
        return Ok(None);
    };
    let status = output.status;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if capture.invalid(&stderr, status.success()) && !token.load(Ordering::SeqCst) {
        return Err(INVALID_SESSION.into());
    }
    if capture.failed() {
        return Err("CLI 报告会话错误且包含其他输出，请先检查执行记录。".into());
    }
    if manual_openclaw && !status.success() {
        return Err("OpenClaw 未能使用指定模型完成请求，请检查模型和 CLI 配置。".into());
    }
    if let Some((text, replace)) = pending_answer {
        on_delta("final".into(), text, replace).await?;
    }
    // OpenClaw 2026.3 often prints the JSON envelope on stderr (stdout empty),
    // especially after gateway→embedded fallback. Recover payloads[].text.
    if kind == Some(AdapterKind::OpenClaw) && !openclaw_got_final {
        if let Some(mut event) = parse_openclaw_mixed_output(&stderr) {
            capture.record(&mut event)?;
            if !event.text.is_empty() {
                let replace = event.mode == DeltaMode::Replace;
                on_delta(event.channel, event.text, replace).await?;
                openclaw_got_final = true;
            }
        }
    }
    if !status.success() {
        // Prefer a clean payload over dumping gateway noise + raw JSON.
        if kind == Some(AdapterKind::OpenClaw) && openclaw_got_final {
            return Ok(capture.finish());
        }
        return Err(capture.redact(&format_cli_failure(
            &adapter,
            &status.to_string(),
            &stderr,
            last_failure_hint.as_deref(),
        )));
    }
    if kind == Some(AdapterKind::OpenClaw) && !openclaw_got_final {
        return Err(format!(
            "{adapter} 未解析到回复（stdout 空且 stderr 无 payloads）。stderr 摘要：{}",
            capture
                .redact(&stderr)
                .chars()
                .take(280)
                .collect::<String>()
        ));
    }
    Ok(capture.finish())
}

/// Fold adapter stdout/stderr into the user-visible **final** text.
/// Used by contract tests (and mirrors OpenClaw stderr recovery in `run_streaming`).
#[cfg(test)]
fn resolve_adapter_final_text(kind: AdapterKind, stdout: &str, stderr: &str) -> Option<String> {
    let mut final_text = String::new();
    let mut got_final = false;

    if kind == AdapterKind::OpenClaw {
        let trimmed = stdout.trim();
        if !trimmed.is_empty() {
            if serde_json::from_str::<serde_json::Value>(trimmed).is_ok() {
                let event = kind.parse_event(trimmed);
                if event.channel == "final" && !event.text.is_empty() {
                    final_text = event.text;
                    got_final = true;
                }
            } else if let Some(event) = parse_openclaw_mixed_output(stdout) {
                if !event.text.is_empty() {
                    final_text = event.text;
                    got_final = true;
                }
            }
        }
        if !got_final {
            if let Some(event) = parse_openclaw_mixed_output(stderr) {
                if !event.text.is_empty() {
                    final_text = event.text;
                    got_final = true;
                }
            }
        }
        return got_final.then_some(final_text);
    }

    for line in stdout.lines() {
        let event = kind.parse_event(line);
        if event.channel != "final" || event.text.is_empty() {
            continue;
        }
        got_final = true;
        match event.mode {
            DeltaMode::Replace => final_text = event.text,
            DeltaMode::Append => final_text.push_str(&event.text),
        }
    }
    got_final.then_some(final_text)
}

// Parse built-in JSON once. Usage-only envelopes can have empty display text.
fn parse_stream_event(
    spec: &SpawnSpec,
    line: &str,
    workspace: &Path,
    collector: &mut evidence::Collector,
    last_hint: &mut Option<String>,
    on_evidence: &mut impl FnMut(evidence::Evidence) -> AppResult<()>,
) -> AppResult<ParsedEvent> {
    let Some(kind) = spec.builtin_kind() else {
        return Ok(spec.parse_event(line));
    };
    let Ok(value) = serde_json::from_str(line) else {
        return Ok(spec.parse_event(line));
    };
    if kind == AdapterKind::Codex {
        if let Some(hint) = codex_failure_hint(&value) {
            *last_hint = Some(hint);
        }
    }
    if let Some(evidence) = collector.observe(kind, &value, workspace) {
        on_evidence(evidence)?;
    }
    Ok(session::parse_value(kind.as_str(), Some(kind), value))
}

fn codex_failure_hint(value: &serde_json::Value) -> Option<String> {
    let ty = value.get("type")?.as_str()?.to_ascii_lowercase();
    if ty != "error" && ty != "turn.failed" {
        return None;
    }
    value
        .pointer("/error/message")
        .and_then(|v| v.as_str())
        .or_else(|| value.get("message").and_then(|v| v.as_str()))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn format_cli_failure(adapter: &str, status: &str, stderr: &str, hint: Option<&str>) -> String {
    let cleaned = stderr
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.eq_ignore_ascii_case("Reading additional input from stdin...")
                && !line.starts_with("thread 'main'")
                && !line.starts_with("note: run with")
                && !line.starts_with("failed printing to stdout")
        })
        .collect::<Vec<_>>()
        .join("\n");
    if let Some(h) = hint.filter(|s| !s.is_empty()) {
        if cleaned.is_empty() {
            return format!("{adapter} 异常退出：{h}");
        }
        return format!("{adapter} 异常退出：{h}\n{cleaned}");
    }
    if cleaned.is_empty() {
        format!("{adapter} 异常退出（{status}）。")
    } else {
        format!("{adapter} 异常退出：{cleaned}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_final_response_contracts() {
        // Acceptance: each adapter fixture must yield the expected user-visible token,
        // not envelopes / gateway noise / empty 「已完成。」 placeholders.
        let cases: &[(AdapterKind, &str, &str, &str)] = &[
            (
                AdapterKind::OpenClaw,
                "",
                r#"Gateway agent failed; falling back to embedded: Error: gateway closed (1006)
{
  "payloads": [{ "text": "PONG_OPENCLAW", "mediaUrl": null }],
  "meta": { "agentMeta": { "sessionId": "s-oc" } }
}
"#,
                "PONG_OPENCLAW",
            ),
            (
                AdapterKind::OpenClaw,
                r#"{"runId":"r1","status":"ok","result":{"payloads":[{"text":"PONG_OPENCLAW_STDOUT"}]}}"#,
                "ignored stderr noise",
                "PONG_OPENCLAW_STDOUT",
            ),
            (
                AdapterKind::Cursor,
                r#"{"type":"system","session_id":"c1"}
{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"PONG_CURSOR"}]},"session_id":"c1"}
{"type":"result","subtype":"success","result":"PONG_CURSOR","session_id":"c1"}"#,
                "",
                "PONG_CURSOR",
            ),
            (
                AdapterKind::Codex,
                r#"{"type":"thread.started","thread_id":"t1"}
{"type":"turn.started"}
{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"PONG_CODEX"}}
{"type":"turn.completed"}"#,
                "",
                "PONG_CODEX",
            ),
            (
                AdapterKind::ClaudeCode,
                r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"PONG_CLAUDE"}]},"session_id":"cl1"}
{"type":"result","subtype":"success","result":"PONG_CLAUDE","session_id":"cl1"}"#,
                "",
                "PONG_CLAUDE",
            ),
            (
                AdapterKind::OpenCode,
                r#"{"type":"text","text":"PONG_OPENCODE"}"#,
                "",
                "PONG_OPENCODE",
            ),
            (AdapterKind::Dsh, "PONG_DSH\n", "", "PONG_DSH"),
        ];

        for (kind, stdout, stderr, expected) in cases {
            let got = resolve_adapter_final_text(*kind, stdout, stderr)
                .unwrap_or_else(|| panic!("{kind:?}: expected final text, got None"));
            assert_eq!(got, *expected, "{kind:?} final text mismatch");
            assert!(
                !got.contains("\"runId\"") && !got.contains("\"payloads\""),
                "{kind:?} must not leak envelope JSON"
            );
            assert!(
                !got.contains("Gateway agent failed"),
                "{kind:?} must not leak gateway stderr"
            );
        }
    }

    #[test]
    fn openclaw_empty_streams_yield_no_final() {
        assert!(
            resolve_adapter_final_text(AdapterKind::OpenClaw, "", "gateway only, no json")
                .is_none()
        );
    }

    #[test]
    fn build_args_match_cli_contracts() {
        assert_eq!(
            AdapterKind::Codex.build_args("do work", None, None),
            vec![
                "exec",
                "--json",
                "--skip-git-repo-check",
                "-c",
                "model_provider=\"deepseek\"",
                "-c",
                "model_providers.deepseek.base_url=\"http://127.0.0.1:18888/v1\"",
                "-c",
                "model_providers.deepseek.env_key=\"OPENAI_API_KEY\"",
                "-c",
                "model_providers.deepseek.name=\"deepseek\"",
                "-m",
                "deepseek-v4-flash",
                "do work"
            ]
        );
        assert_eq!(
            AdapterKind::Codex
                .build_args("do work", None, Some("o3"))
                .into_iter()
                .skip_while(|a| a != "-m")
                .take(2)
                .collect::<Vec<_>>(),
            vec!["-m", "o3"]
        );
        assert_eq!(
            AdapterKind::ClaudeCode.build_args("do work", None, None),
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "do work"
            ]
        );
        assert_eq!(
            AdapterKind::OpenCode.build_args("do work", None, None),
            vec!["run", "do work", "--format", "json"]
        );
        assert_eq!(
            AdapterKind::Cursor.build_args("do work", None, None),
            vec![
                "--trust",
                "-p",
                "do work",
                "--output-format",
                "stream-json",
                "--stream-partial-output"
            ]
        );
        assert_eq!(
            AdapterKind::Cursor.build_args("do work", Some("chat-abc"), Some("gpt-5")),
            vec![
                "--trust",
                "--resume",
                "chat-abc",
                "--model",
                "gpt-5",
                "-p",
                "do work",
                "--output-format",
                "stream-json",
                "--stream-partial-output"
            ]
        );
        assert_eq!(
            AdapterKind::OpenClaw.build_args("do work", None, None),
            vec!["agent", "--agent", "main", "--message", "do work", "--json"]
        );
        assert_eq!(
            AdapterKind::OpenClaw.build_args("do work", Some("sess-1"), None),
            vec![
                "agent",
                "--session-id",
                "sess-1",
                "--message",
                "do work",
                "--json"
            ]
        );
        assert_eq!(
            AdapterKind::Dsh.build_args("do work", None, None),
            vec!["--profile", "headless", "do work"]
        );
        assert_eq!(
            AdapterKind::Dsh.build_args("do work", Some("sess-1"), Some("gpt-5")),
            vec!["--profile", "headless", "do work"]
        );
    }

    #[test]
    fn openclaw_ignores_http_executable_path() {
        let resolved = AdapterKind::OpenClaw
            .resolve_executable(Some("http://localhost:18789"))
            .expect("resolve");
        assert!(!resolved.starts_with("http"));
        assert!(resolved.contains("openclaw") || resolved == "openclaw");
    }

    #[test]
    fn cursor_prefers_configured_path() {
        let resolved = AdapterKind::Cursor
            .resolve_executable(Some("C:\\tools\\agent.exe"))
            .unwrap();
        assert_eq!(resolved, "C:\\tools\\agent.exe");
    }

    #[test]
    fn cursor_candidate_order_is_agent_then_cursor_agent() {
        assert_eq!(
            AdapterKind::Cursor.candidate_executables(),
            &["agent", "cursor-agent"]
        );
    }

    #[test]
    fn resolve_falls_back_to_preferred_name_when_missing() {
        let resolved = AdapterKind::Cursor.resolve_with(None, |_| None).unwrap();
        assert_eq!(resolved, "agent");
    }

    #[test]
    fn parse_rejects_unknown_adapter() {
        assert!(AdapterKind::parse("unknown").is_err());
    }

    #[test]
    fn format_cli_failure_prefers_json_hint_over_stdin_noise() {
        let msg = format_cli_failure(
            "codex",
            "exit status: 1",
            "Reading additional input from stdin...\n",
            Some("unexpected status 401 Unauthorized"),
        );
        assert!(msg.contains("401"));
        assert!(!msg.contains("Reading additional input"));
    }

    #[test]
    fn adapter_registry_all_parse_back_and_describe() {
        // 轻量注册表：ALL 全量、parse/as_str 双射、descriptor 非空。
        assert_eq!(
            AdapterKind::ALL.len(),
            7,
            "新增适配器需同步 ALL/parse/descriptor"
        );
        let mut seen = std::collections::HashSet::new();
        for kind in AdapterKind::ALL {
            let d = kind.descriptor();
            assert_eq!(d.key, kind.as_str());
            assert!(!d.label.is_empty());
            assert!(seen.insert(d.key), "注册表 key 重复: {}", d.key);
            assert_eq!(AdapterKind::parse(d.key).unwrap(), kind);
            assert_eq!(d.spawnable, !kind.candidate_executables().is_empty());
            assert!(
                !d.needs_member_api_key,
                "{} 不应需要成员级 key（当前 CLI 适配器均自取密钥）",
                d.key
            );
        }
    }
}
