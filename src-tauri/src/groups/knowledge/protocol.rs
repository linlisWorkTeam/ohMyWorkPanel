//! The user names the operation and target. The administrator supplies
//! content, never an experience ID, revision, actor or destination.
use crate::goals::work::protocol::sensitive;
use serde::{Deserialize, Serialize};

#[derive(Debug)]
pub(super) struct Request {
    pub action: &'static str,
    pub target: Option<(String, i64)>,
    pub body: String,
}

pub(super) fn request(text: &str) -> Option<Request> {
    let (line, body) = text.split_once('\n')?;
    let header = line.strip_suffix('\r').unwrap_or(line);
    let body = body.trim();
    if body.is_empty()
        || !crate::goals::scheduler_adapter::intervention::eligible(body)
        || body.contains("[PROJECT_KNOWLEDGE]")
        || body.lines().any(|s| s.trim_start().starts_with('!'))
    {
        return None;
    }
    let (action, target) = if header == "请新增项目知识" {
        ("create", None)
    } else {
        let (verb, params) = header.split_once(' ')?;
        let action = match verb {
            "请修改项目知识" => "update",
            "请删除项目知识" => "delete",
            _ => return None,
        };
        let (id, revision) = params.split_once(' ')?;
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return None;
        }
        let updated = revision.parse::<i64>().ok()?;
        if updated < 0 || updated.to_string() != revision {
            return None;
        }
        (action, Some((id.into(), updated)))
    };
    Some(Request {
        action,
        target,
        body: body.into(),
    })
}

pub(crate) fn control(text: &str) -> bool {
    text.contains("!knowledge")
        && super::super::handoff::command_lines(text, "!knowledge").any(|(_, cmd)| {
            cmd.is_some_and(|tail| {
                tail.is_empty() || tail.starts_with(char::is_whitespace) || tail.starts_with('{')
            })
        })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub title: String,
    pub content: String,
    pub tags: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Write {
    request_id: String,
    action: String,
    title: String,
    content: String,
    tags: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Delete {
    request_id: String,
    action: String,
}

pub(super) struct Reply {
    pub request_id: String,
    pub action: String,
    pub entry: Option<Entry>,
}

pub(super) fn plain(s: &str, max: usize) -> bool {
    s.chars().count() <= max
        && !sensitive(s)
        && !s
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        && !s.contains("[PROJECT_KNOWLEDGE]")
        && !s.contains("!knowledge")
}

pub(super) fn reply(text: &str) -> Option<Reply> {
    let line = text.trim_end_matches(['\n', '\r']);
    let raw = line.strip_prefix("!knowledge ")?;
    if !raw.starts_with('{') || raw.len() > 64000 || raw.contains(['\r', '\n']) {
        return None;
    }
    if let Ok(Delete { action, request_id }) = serde_json::from_str(raw) {
        return (action == "delete" && !request_id.trim().is_empty()).then_some(Reply {
            request_id,
            action,
            entry: None,
        });
    }
    let Write {
        request_id,
        action,
        title,
        content,
        tags,
    } = serde_json::from_str(raw).ok()?;
    if !matches!(action.as_str(), "create" | "update") || request_id.trim().is_empty() {
        return None;
    }
    let title = title.trim();
    let content = content.trim();
    let tags = tags.trim();
    if title.is_empty()
        || content.is_empty()
        || title.contains(['\n', '\r'])
        || tags.contains(['\n', '\r'])
        || !plain(title, 120)
        || !plain(content, 8000)
        || !plain(tags, 240)
        || [title, content, tags].iter().any(|s| {
            s.contains(&request_id) || s.lines().any(|line| line.trim_start().starts_with('!'))
        })
    {
        return None;
    }
    Some(Reply {
        request_id,
        action,
        entry: Some(Entry {
            title: title.into(),
            content: content.into(),
            tags: tags.into(),
        }),
    })
}

pub(crate) fn preview(text: &str) -> String {
    let Some(reply) = reply(text) else {
        return super::FAILED.into();
    };
    if let Some(entry) = reply.entry {
        let verb = if reply.action == "create" {
            "新增"
        } else {
            "修改"
        };
        format!(
            "拟{verb}项目知识「{}」\n{}\n标签 {}",
            entry.title, entry.content, entry.tags
        )
    } else {
        "拟删除用户请求中指定的项目知识。".into()
    }
}

pub(super) fn plain_reply(text: &str, id: &str) -> bool {
    plain(text, 8000)
        && !text.contains(id)
        && !text.contains("requestId")
        && !text.contains("项目知识已")
        && !text.trim().is_empty()
        && !text.lines().any(|s| s.trim_start().starts_with('!'))
}
