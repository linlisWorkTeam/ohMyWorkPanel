//! Parse one plan from the approved final channel. A normal verdict can
//! change a plan, but only DELEGATE may authorize a task.
use crate::groups::handoff::command_lines;
use serde::{Deserialize, Deserializer};
pub(super) const INVALID: &str = "计划格式无效或混入其他操作。请只提供一份有效计划和一条末行判决。";
pub(super) const DELEGATE: &str = "[GOAL:DELEGATE]";

fn normal() -> String {
    "normal".into()
}
// A supplied null is not an omitted assignment field.
fn supplied<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::goals) struct Plan {
    pub plan: String,
    #[serde(default = "normal")]
    pub priority: String,
    #[serde(default, deserialize_with = "supplied")]
    pub action: Option<String>,
    #[serde(default, deserialize_with = "supplied")]
    pub member_id: Option<String>,
    #[serde(default, deserialize_with = "supplied")]
    pub instruction: Option<String>,
}

pub(crate) fn sensitive(s: &str) -> bool {
    let lower = s.to_ascii_lowercase().replace('：', ":").replace('＝', "=");
    let compact = lower
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>();
    [
        "authorization:",
        "authorization=",
        "bearer ",
        "api_key",
        "api-key",
        "apikey=",
        "apikey:",
        "password=",
        "password:",
        "private key",
        "secret=",
        "secret:",
        "token=",
        "token:",
        "cookie:",
        "ghp_",
        "github_pat_",
        "-----begin",
        "session_id=",
        "access_token",
        "\"apikey\"",
        "\"password\"",
        "\"token\"",
        "密钥=",
        "密码=",
    ]
    .iter()
    .any(|x| lower.contains(x) || compact.contains(x))
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .any(|t| t.starts_with("sk-") || t.starts_with("sk_"))
        || lower.split_whitespace().any(|word| word == "bearer")
        || [
            "密钥:",
            "密码:",
            "令牌:",
            "口令:",
            "bearer:",
            "opencode_go_",
        ]
        .iter()
        .any(|key| compact.contains(key))
        || lower
            .split_whitespace()
            .any(|part| part.contains("://") && part.contains('@'))
}

fn plain(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= max
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && !sensitive(s)
}

pub(in crate::goals) fn read(text: &str) -> Result<Option<Plan>, &'static str> {
    let mut plan = None;
    for (raw, line) in command_lines(text, "!") {
        let Some(cmd) = line else { continue };
        if cmd.starts_with("review @") || cmd.starts_with("delivery ") {
            continue;
        }
        if !raw.starts_with("!goal-plan ") || plan.is_some() {
            return Err(INVALID);
        }
        let json = cmd.strip_prefix("goal-plan ").ok_or(INVALID)?;
        if json.len() > 32 * 1024 {
            return Err(INVALID);
        }
        let item: Plan = serde_json::from_str(json).map_err(|_| INVALID)?;
        if !plain(&item.plan, 2000) || !matches!(item.priority.as_str(), "high" | "normal" | "low")
        {
            return Err(INVALID);
        }
        plan = Some(item);
    }
    let delegate = super::super::driver::final_marker(text) == Some(DELEGATE);
    if let Some(p) = &plan {
        match (&p.action, &p.member_id, &p.instruction) {
            (Some(a), Some(m), Some(i))
                if delegate
                    && matches!(a.as_str(), "assign" | "retry" | "reassign")
                    && plain(m, 200)
                    && plain(i, 2000) => {}
            (None, None, None) if !delegate => (),
            _ => return Err(INVALID),
        }
    } else if delegate {
        return Err(INVALID);
    }
    if delegate && command_lines(text, "[EVIDENCE]").any(|(_, v)| v.is_some()) {
        return Err(INVALID);
    }
    Ok(plan)
}

pub(super) fn body(text: &str) -> String {
    if sensitive(text) {
        return "内容疑似包含凭据，已隐藏。".into();
    }
    let mut parts = Vec::new();
    for (raw, cmd) in command_lines(text, "!") {
        if cmd.is_some() {
            continue;
        }
        let line = raw.trim_end();
        let value = line.trim_start();
        if value.starts_with("[GOAL:") || value.starts_with("!goal-plan") {
            continue;
        }
        parts.push(value.strip_prefix("[EVIDENCE] ").unwrap_or(line));
    }
    parts.join("\n").trim().chars().take(2000).collect()
}
