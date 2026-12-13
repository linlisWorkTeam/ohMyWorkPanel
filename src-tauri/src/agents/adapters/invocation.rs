//! The initial attempt and a verified missing-session rebuild share the
//! same provider, model, authentication, reasoning level and CLI restrictions.
use super::{codex, cursor, runner::RunnerWorkspace, AdapterKind, SpawnSpec};
use crate::{agents::effort, db::AppResult};
use std::path::Path;

// Do not derive Debug: authentication may carry the member's secret.
pub(crate) struct Invocation<'a> {
    pub spec: &'a SpawnSpec,
    pub executable: &'a Path,
    pub workspace: &'a Path,
    pub runner: Option<&'a RunnerWorkspace>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub restricted: bool,
    pub timeout_secs: Option<u64>,
    pub auth: &'a codex::Auth,
}

/// Resolve by built-in kind. A manifest may use the same ID but has no
/// contract for these flags. Validate before opening a persistent session.
pub(crate) fn validate_options(
    spec: &SpawnSpec,
    model: Option<&str>,
    level: Option<&str>,
    restricted: bool,
) -> AppResult<()> {
    if restricted
        && !matches!(
            spec.builtin_kind(),
            Some(AdapterKind::Codex | AdapterKind::ClaudeCode | AdapterKind::Cursor)
        )
    {
        return Err("当前执行工具不能启用原生受限模式，请使用支持的内置 CLI。".into());
    }
    // Legacy databases and imported profiles predate write-side validation.
    // An option in the model slot must never reach any CLI, even unrestricted.
    if !matches!(
        spec.builtin_kind(),
        Some(AdapterKind::Dsh | AdapterKind::Mock)
    ) {
        crate::agents::model_choice::normalize(model)?;
    }
    let Some(level) = level else { return Ok(()) };
    if !matches!(level, "low" | "medium" | "high") {
        return Err("成员推理强度无效，请重新设置。".into());
    }
    match spec.builtin_kind() {
        Some(AdapterKind::ClaudeCode | AdapterKind::Codex) => Ok(()),
        Some(AdapterKind::OpenCode) if model.is_some_and(effort::opencode_model) => Ok(()),
        Some(AdapterKind::OpenCode) => {
            Err("OpenCode 需要明确的 provider/model，不能包含已有变体。".into())
        }
        _ => Err("当前执行工具不支持该推理强度设置。".into()),
    }
}

impl Invocation<'_> {
    pub(super) fn args(&self, prompt: &str, session: Option<&str>) -> AppResult<Vec<String>> {
        validate_options(self.spec, self.model, self.effort, self.restricted)?;
        match (self.spec.builtin_kind(), self.effort) {
            (Some(AdapterKind::Codex), level) => {
                // All three authentication modes put the prompt last.
                let mut args = self
                    .auth
                    .args(prompt, self.model)
                    .unwrap_or_else(|| codex::build_args(prompt, self.model));
                if let Some(level) = level {
                    let pos = args.len() - 1;
                    args.splice(
                        pos..pos,
                        ["-c".into(), format!(r#"model_reasoning_effort="{level}""#)],
                    );
                }
                if self.restricted {
                    let pos = args.len() - 1;
                    args.splice(
                        pos..pos,
                        [
                            "-c".into(),
                            r#"sandbox_mode="read-only""#.into(),
                            "-c".into(),
                            r#"approval_policy="never""#.into(),
                        ],
                    );
                }
                Ok(codex::resume(args, session))
            }
            (Some(AdapterKind::ClaudeCode), level) => {
                let mut args = self.spec.build_args(prompt, session, self.model);
                if let Some(level) = level {
                    let pos = args.len() - 1;
                    args.splice(pos..pos, ["--effort".into(), level.into()]);
                }
                if self.restricted {
                    let pos = args.len() - 1;
                    args.splice(
                        pos..pos,
                        [
                            "--tools".into(),
                            "Read,Glob,Grep".into(),
                            "--strict-mcp-config".into(),
                        ],
                    );
                }
                Ok(args)
            }
            (Some(AdapterKind::Cursor), _) => {
                Ok(cursor::args(prompt, session, self.model, self.restricted))
            }
            (Some(AdapterKind::OpenCode), Some(level)) => {
                let model = self.model.ok_or("请先选择 OpenCode 模型。")?;
                Ok(self
                    .spec
                    .build_args(prompt, session, Some(&format!("{model}#{level}"))))
            }
            _ => Ok(self.spec.build_args(prompt, session, self.model)),
        }
    }
}
