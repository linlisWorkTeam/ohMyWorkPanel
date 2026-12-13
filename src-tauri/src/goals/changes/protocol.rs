//! Treat the sole top-level control as a proposal. Only display projected prose.
use super::*;
use crate::goals::work::protocol::sensitive;
use crate::groups::handoff::command_lines;
use serde::Deserializer;
const PREFIX: &str = "!goal-change ";

fn optional<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    pub request_id: String,
    pub goal_id: String,
    pub action: String,
    pub plan: String,
    #[serde(default, deserialize_with = "optional")]
    pub objective: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    pub criteria: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    pub constraints: Option<String>,
}

pub(crate) fn control(text: &str) -> bool {
    command_lines(text, "!goal-change").any(|(_, s)| s.is_some())
}

pub(super) fn plain(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 2000
        && !sensitive(s)
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && ![
            "!goal-",
            "[GOAL",
            "[EVIDENCE]",
            "requestId",
            "goalId",
            "decisionId",
        ]
        .iter()
        .any(|w| s.contains(w))
}

pub(super) fn parse(text: &str) -> Option<Request> {
    let mut payload = None;
    for (raw, line) in command_lines(text, "!") {
        if raw.trim().is_empty() {
            continue;
        }
        if payload.is_some()
            || raw.trim_start().starts_with("[GOAL")
            || raw.trim_start().starts_with("[EVIDENCE]")
        {
            return None;
        }
        if line.is_some() {
            payload = Some(raw.strip_prefix(PREFIX)?.trim_end());
        }
    }
    let raw = payload?;
    if raw.len() > 64 * 1024 {
        return None;
    }
    let req: Request = serde_json::from_str(raw).ok()?;
    let editable = matches!(req.action.as_str(), "pause" | "revise");
    if (!editable && !matches!(req.action.as_str(), "resume" | "abort"))
        || req.request_id.is_empty()
        || req.goal_id.is_empty()
        || (!editable
            && (req.objective.is_some() || req.criteria.is_some() || req.constraints.is_some()))
    {
        return None;
    }
    for field in [
        Some(&req.plan),
        req.objective.as_ref(),
        req.criteria.as_ref(),
        req.constraints.as_ref(),
    ]
    .into_iter()
    .flatten()
    {
        if !plain(field)
            || field.contains(req.request_id.as_str())
            || field.contains(req.goal_id.as_str())
            || field
                .split(|ch: char| !ch.is_ascii_hexdigit() && ch != '-')
                .any(|word| uuid::Uuid::parse_str(word).is_ok())
        {
            return None;
        }
    }
    Some(req)
}

pub(crate) fn preview(text: &str) -> String {
    let Some(r) = parse(text) else {
        return "未生成有效的目标调整建议。".into();
    };
    let action = match r.action.as_str() {
        "pause" => "暂停",
        "resume" => "恢复",
        "revise" => "修订并暂停",
        _ => "终止",
    };
    let mut lines = vec![format!("建议{action}目标。计划为{}", r.plan)];
    for (label, field) in [
        ("目标", r.objective),
        ("验收标准", r.criteria),
        ("约束", r.constraints),
    ] {
        if let Some(next) = field {
            lines.push(format!("{label}改为{next}"))
        }
    }
    lines.join("\n")
}
