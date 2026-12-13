/// Codex talks Responses API; we bridge via local shim to DeepSeek-model upstream
/// (OpenCode Zen Go by default — hosts deepseek-* with the host API key).
/// Override with `OHMYWORKPANEL_CODEX_BASE_URL` (e.g. `https://api.deepseek.com/v1` when you have a DeepSeek key).
pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:18888/v1";
pub const DEFAULT_MODEL: &str = "deepseek-v4-flash";

pub fn base_url() -> String {
    std::env::var("OHMYWORKPANEL_CODEX_BASE_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
}

/// Only a local panel setting may select the recipient. Never accept userinfo,
/// query strings or fragments that could carry credentials into preview/argv.
pub(crate) fn validate_destination(url: &str) -> Result<(), String> {
    let invalid =
        || "Codex 服务地址无效，请使用不含登录信息或查询参数的 HTTP(S) 地址。".to_string();
    let uri = url.parse::<axum::http::Uri>().map_err(|_| invalid())?;
    if !matches!(uri.scheme_str(), Some("http" | "https"))
        || uri.host().is_none_or(str::is_empty)
        || url.contains(['@', '?', '#', '\\', '"'])
        || url.chars().any(char::is_whitespace)
    {
        return Err(invalid());
    }
    Ok(())
}

/// Per-invocation auth avoids changing global process settings or CLI files.
/// Do not derive Debug: these variants may contain a secret.
pub(crate) enum Auth {
    Legacy(Option<String>),
    Native,
    Panel { url: String, key: String },
}

impl Auth {
    pub(crate) fn for_member(
        conn: &rusqlite::Connection,
        id: &str,
        web: bool,
    ) -> Result<Self, String> {
        use crate::{db, groups::guide};
        if !web && guide::access(conn)?.is_some() {
            let key = db::get_agent_api_key(conn, id);
            if !matches!(&key, Ok(Some(k)) if !k.trim().is_empty())
                && guide::confirmed(conn)?.iter().any(|cli| cli == "codex")
            {
                return Ok(Self::Native);
            }
            let key = key?.ok_or_else(|| "请先确认 Codex 登录或配置密钥。".to_string())?;
            if let Some(url) = db::get_agent_api_url(conn, id)? {
                validate_destination(&url)?;
                return Ok(Self::Panel { url, key });
            }
            // Settings saved before endpoint previews keep their original proxy.
            return Ok(Self::Legacy(Some(key)));
        }
        Ok(Self::Legacy(db::get_agent_api_key(conn, id)?))
    }

    pub(crate) fn args(&self, prompt: &str, model: Option<&str>) -> Option<Vec<String>> {
        let mut args = build_args_with_mode(prompt, model, true);
        match self {
            Self::Legacy(_) => return None,
            Self::Native => {}
            Self::Panel { url, .. } => {
                let base = serde_json::Value::String(url.clone());
                args.pop();
                args.extend([
                    "-c".into(),
                    r#"model_provider="ohmyworkpanel""#.into(),
                    "-c".into(),
                    r#"model_providers.ohmyworkpanel.name="ohMyWorkPanel""#.into(),
                    "-c".into(),
                    format!("model_providers.ohmyworkpanel.base_url={base}"),
                    "-c".into(),
                    r#"model_providers.ohmyworkpanel.env_key="OHMYWORKPANEL_MEMBER_API_KEY""#
                        .into(),
                    "-c".into(),
                    r#"model_providers.ohmyworkpanel.wire_api="responses""#.into(),
                    prompt.into(),
                ]);
            }
        }
        Some(args)
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Resolve OPENAI_API_KEY for Codex child processes (systemd often lacks shell env).
/// Order: member/explicit → `OHMYWORKPANEL_CODEX_API_KEY` → `OPENAI_API_KEY` → `~/.codex/auth.json`.
pub fn resolve_api_key(explicit: Option<&str>) -> Option<String> {
    resolve_api_key_with(
        explicit,
        || {
            non_empty(std::env::var("OHMYWORKPANEL_CODEX_API_KEY").ok())
                .or_else(|| non_empty(std::env::var("OPENAI_API_KEY").ok()))
        },
        || read_openai_key_from_auth_path(&default_auth_path()),
    )
}

pub(crate) fn resolve_api_key_with(
    explicit: Option<&str>,
    env_key: impl FnOnce() -> Option<String>,
    auth_file_key: impl FnOnce() -> Option<String>,
) -> Option<String> {
    non_empty(explicit.map(|s| s.to_string()))
        .or_else(env_key)
        .or_else(auth_file_key)
}

fn default_auth_path() -> std::path::PathBuf {
    // CODEX_HOME points at the `.codex` dir itself (matches the Node shim & Codex CLI).
    if let Some(home) = std::env::var_os("CODEX_HOME") {
        return std::path::PathBuf::from(home).join("auth.json");
    }
    #[cfg(windows)]
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(std::path::PathBuf::from));
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    home.unwrap_or_else(|| std::path::PathBuf::from("/root"))
        .join(".codex")
        .join("auth.json")
}

pub(crate) fn read_openai_key_from_auth_path(path: &std::path::Path) -> Option<String> {
    let raw = std::fs::read_to_string(path).ok()?;
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    non_empty(
        value
            .get("OPENAI_API_KEY")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    )
}

pub(crate) fn native_auth_enabled() -> bool {
    std::env::var("OHMYWORKPANEL_CODEX_NATIVE_AUTH")
        .ok()
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false)
}

fn build_args_with_mode(prompt: &str, model: Option<&str>, native_auth: bool) -> Vec<String> {
    let mut args = vec![
        "exec".into(),
        "--json".into(),
        "--skip-git-repo-check".into(),
    ];
    if native_auth {
        if let Some(model) = model
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "default")
        {
            args.push("-m".into());
            args.push(model.to_string());
        }
        args.push(prompt.into());
        return args;
    }

    let base = base_url();
    args.extend([
        "-c".into(),
        "model_provider=\"deepseek\"".into(),
        "-c".into(),
        format!("model_providers.deepseek.base_url=\"{base}\""),
        "-c".into(),
        "model_providers.deepseek.env_key=\"OPENAI_API_KEY\"".into(),
        "-c".into(),
        "model_providers.deepseek.name=\"deepseek\"".into(),
    ]);
    let model = model
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "default")
        .unwrap_or(DEFAULT_MODEL);
    // Keep explicit choices even if the provider rejects the requested model.
    args.push("-m".into());
    args.push(model.to_string());
    // Explicit argv prompt; keep stdin null at spawn so Codex does not block on stdin.
    args.push(prompt.into());
    args
}

/// Codex CLI args. The default keeps the DeepSeek-compatible Responses proxy. Set
/// `OHMYWORKPANEL_CODEX_NATIVE_AUTH=1` to reuse the Codex CLI's own signed-in session.
pub fn build_args(prompt: &str, model: Option<&str>) -> Vec<String> {
    build_args_with_mode(prompt, model, native_auth_enabled())
}

/// Auth variants share the same exec options. Keep the explicit prompt last.
pub(super) fn resume(mut args: Vec<String>, session: Option<&str>) -> Vec<String> {
    if let Some(id) = session {
        args.insert(1, "resume".into());
        args.insert(args.len() - 1, id.into());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn forces_deepseek_provider_and_default_model() {
        let args = build_args("hi", None);
        assert!(args
            .windows(2)
            .any(|w| w[0] == "-c" && w[1].contains("model_provider")));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "-c" && w[1].contains("18888")));
        assert!(args
            .windows(2)
            .any(|w| w[0] == "-m" && w[1] == "deepseek-v4-flash"));
        assert_eq!(args.last().map(String::as_str), Some("hi"));
    }

    #[test]
    fn legacy_auth_preserves_explicit_model_ids() {
        for name in ["gpt-5", "o3", "o4-mini", "gpt-4.1", "deepseek-chat"] {
            let args = build_args_with_mode("x", Some(name), false);
            assert!(args.windows(2).any(|pair| pair == ["-m", name]), "{name}");
        }
        for default in [None, Some(""), Some("default")] {
            let args = build_args_with_mode("x", default, false);
            assert!(args.windows(2).any(|pair| pair == ["-m", DEFAULT_MODEL]));
        }
    }

    #[test]
    fn native_auth_mode_preserves_the_cli_login_provider() {
        let args = build_args_with_mode("hi", None, true);
        assert_eq!(args, vec!["exec", "--json", "--skip-git-repo-check", "hi"]);
        let explicit = build_args_with_mode("hi", Some("gpt-5.6-sol"), true);
        assert!(explicit
            .windows(2)
            .any(|pair| pair[0] == "-m" && pair[1] == "gpt-5.6-sol"));
        assert!(!explicit.iter().any(|arg| arg.contains("model_provider")));
    }

    #[test]
    fn resolve_api_key_prefers_explicit_then_env_then_auth_file() {
        assert_eq!(
            resolve_api_key_with(
                Some("  member-key  "),
                || Some("env-key".into()),
                || Some("file-key".into()),
            )
            .as_deref(),
            Some("member-key")
        );
        assert_eq!(
            resolve_api_key_with(None, || Some("env-key".into()), || Some("file-key".into()))
                .as_deref(),
            Some("env-key")
        );
        assert_eq!(
            resolve_api_key_with(Some("  "), || None, || Some("file-key".into())).as_deref(),
            Some("file-key")
        );
        assert_eq!(resolve_api_key_with(None, || None, || None), None);
    }

    #[test]
    fn reads_openai_key_from_auth_json() {
        let dir = std::env::temp_dir().join(format!("linlis-codex-auth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("auth.json");
        let mut f = std::fs::File::create(&path).unwrap();
        write!(
            f,
            r#"{{"OPENAI_API_KEY":"sk-from-file","auth_mode":"apikey"}}"#
        )
        .unwrap();
        assert_eq!(
            read_openai_key_from_auth_path(&path).as_deref(),
            Some("sk-from-file")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
