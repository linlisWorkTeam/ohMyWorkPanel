//! The host owns A2A identities and addressing.
use super::*;
use crate::a2a::A2aEnvelope;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub group: String,
    pub scope: String,
    pub question: String,
    #[serde(default = "yield_mode")]
    pub wait: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<String>,
}
pub(super) fn yield_mode() -> String {
    "yield".into()
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reply {
    request_id: String,
    decision: String,
    summary: Option<String>,
    reason: Option<String>,
    priority: Option<String>,
}

// A single non-code final line. In particular do not trim the indentation
// off a code example or accept a second command hidden after a newline.
fn body<'a>(text: &'a str, prefix: &'a str) -> Option<&'a str> {
    if text.len() > 12_000 {
        return None;
    }
    let mut lines = crate::groups::handoff::command_lines(text, prefix)
        .filter(|(line, _)| !line.trim().is_empty());
    let body = lines.next()?.1?;
    lines.next().is_none().then_some(body)
}

pub(super) fn plain(text: &str, max: usize) -> bool {
    let lowered = text.to_ascii_lowercase();
    !text.trim().is_empty()
        && text.trim() == text
        && text.chars().count() <= max
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && ![
            "\\",
            "/",
            "://",
            "@",
            "!git",
            "!collab",
            "!delegate",
            "!handoff",
            "!review",
            "!ask",
            "!wave",
            "authorization:",
            "bearer ",
            "api_key",
            "api-key",
            "password=",
            "token=",
            "secret=",
            "cookie:",
            "sessionid",
            "session_id",
            "ghp_",
            "github_pat_",
            "-----begin",
        ]
        .iter()
        .any(|word| lowered.contains(word))
        && !lowered
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .any(|token| token.starts_with("sk-"))
}

pub(super) fn request(text: &str) -> Option<Request> {
    let request: Request = serde_json::from_str(body(text, "!collab ")?).ok()?;
    (plain(&request.group, 128)
        && request.via.len() <= 2
        && request.via.iter().all(|name| plain(name, 128))
        && plain(&request.question, 500)
        && matches!(request.wait.as_str(), "yield" | "hold")
        && matches!(
            request.scope.as_str(),
            "conversation" | "experience" | "memory" | "roadmap" | "version" | "tasks"
        ))
    .then_some(request)
}
pub(super) enum Decision {
    Forward,
    Share(String),
    Reject,
    Busy,
    Schedule(String),
}
pub(super) fn reply_line(text: &str) -> bool {
    body(text, "!collab-result ").is_some()
}
pub(super) fn decision(text: &str, id: &str) -> Option<Decision> {
    let reply: Reply = serde_json::from_str(body(text, "!collab-result ")?).ok()?;
    if reply.request_id != id {
        return None;
    }
    match (
        reply.decision.as_str(),
        reply.summary,
        reply.reason,
        reply.priority,
    ) {
        ("accept", Some(summary), None, None) if plain(&summary, 2000) => {
            Some(Decision::Share(summary))
        }
        ("forward", None, None, None) => Some(Decision::Forward),
        ("reject", None, Some(reason), None) | ("reject", Some(reason), None, None)
            if !reason.trim().is_empty() && reason.chars().count() <= 500 =>
        {
            Some(Decision::Reject)
        }
        ("busy", None, Some(reason), None)
            if !reason.trim().is_empty() && reason.chars().count() <= 500 =>
        {
            Some(Decision::Busy)
        }
        ("schedule", None, None, Some(priority))
            if matches!(priority.as_str(), "high" | "normal" | "low") =>
        {
            Some(Decision::Schedule(priority))
        }
        _ => None,
    }
}

pub(crate) fn control(text: &str) -> bool {
    text.contains("!collab")
        && crate::groups::handoff::command_lines(text, "!").any(|(_, s)| {
            s.is_some_and(|s| {
                matches!(
                    s.split_whitespace().next(),
                    Some("collab" | "collab-result")
                )
            })
        })
}

impl Record {
    pub(super) fn envelope(&self, reply: bool) -> AppResult<String> {
        let a = &self.grant.source;
        let b = &self.target;
        let (skill, src, dst) = if reply {
            ("group.context.result", b, a)
        } else {
            ("group.context.request", a, b)
        };
        let mut payload = serde_json::json!({
           "scope":self.request.scope, "question":self.request.question, "web":self.grant.web,
           "sourceRunId":self.grant.run, "sourceOutputId":self.output,
           "questionId":self.question_id,"targetRunId":self.target_run,
           "from":src.agent,"to":dst.agent,"fromVersion":src.version,"toVersion":dst.version,
        });
        // Preserve the exact bytes of pre-existing B22 envelopes.
        if self.route.depth > 1 {
            payload["depth"] = serde_json::json!(self.route.depth);
        }
        if self.request.wait == "hold" {
            payload["wait"] = serde_json::json!("hold");
        }
        if self.timing.attempt > 1 {
            payload["attempt"] = serde_json::json!(self.timing.attempt);
        }
        if let Some(priority) = &self.timing.priority {
            payload["priority"] = serde_json::json!(priority);
        }
        if reply {
            payload["decision"] = serde_json::json!(if self.status == "accepted" {
                "accept"
            } else {
                "reject"
            });
            payload["summary"] = serde_json::json!(self.summary);
            payload["followup"] = serde_json::json!(self.followup);
        }
        let env = A2aEnvelope {
            skill: skill.into(),
            group_id: dst.group.clone(),
            session_id: Some(self.id.clone()),
            source: Some(src.group.clone()),
            target: Some(dst.group.clone()),
            payload,
        };
        serde_json::to_string(&env).map_err(|e| e.to_string())
    }
}
