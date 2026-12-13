//! The initial attempt and a verified missing-session rebuild share the
//! same provider, model, authentication and reasoning settings.
use super::{codex, runner::RunnerWorkspace, AdapterKind, SpawnSpec};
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
    pub timeout_secs: Option<u64>,
    pub auth: &'a codex::Auth,
}

/// Resolve by built-in kind. A manifest may use the same ID but has no
/// contract for these flags. Validate before opening a persistent session.
pub(crate) fn validate_effort(
    spec: &SpawnSpec,
    model: Option<&str>,
    level: Option<&str>,
) -> AppResult<()> {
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
        validate_effort(self.spec, self.model, self.effort)?;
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
                Ok(codex::resume(args, session))
            }
            (Some(AdapterKind::ClaudeCode), Some(level)) => {
                let mut args = self.spec.build_args(prompt, session, self.model);
                let pos = args.len() - 1;
                args.splice(pos..pos, ["--effort".into(), level.into()]);
                Ok(args)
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
