//! Project conversations share original user messages. A reply is visible only
//! to the task that quotes it or receives a checked delegation.
use crate::{
    db::{self, AppResult},
    message_content::extract_channel_text,
    models::{Message, TaskRun},
};
use rusqlite::{params, Connection, OptionalExtension};

fn quote_id(text: &str) -> Option<&str> {
    let (line, _) = text.split_once('\n')?;
    let id = line
        .trim_end_matches('\r')
        .strip_prefix("[引用消息 ")?
        .strip_suffix(']')?;
    (!id.is_empty()
        && id.len() <= 128
        && !id.contains(['[', ']'])
        && !id.chars().any(char::is_whitespace))
    .then_some(id)
}

/// The marker is a request to look up a message, never a trusted copy of its content.
pub(crate) fn input(conn: &Connection, run: &TaskRun) -> AppResult<String> {
    let (content, user, active): (String, bool, bool) = conn
        .query_row(
            "SELECT m.content,s.kind='user',s.is_active=1 AND s.roster_hidden=0
         FROM messages m JOIN members s ON s.id=m.sender_member_id AND s.group_id=m.group_id
         WHERE m.group_id=?1 AND m.id=?2 AND m.status='completed'
           AND (m.parent_run_id IS NULL OR EXISTS (
             SELECT 1 FROM task_runs p WHERE p.id=?3 AND p.group_id=m.group_id
             AND p.id=m.parent_run_id AND p.output_message_id=m.id AND p.agent_member_id=s.id
           ))",
            params![run.group_id, run.root_message_id, run.parent_run_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;
    let mut text = extract_channel_text(&content, "final");
    if user && active {
        if let Some(quoted) = quote_id(&text) {
            let reply: Option<String> = conn
                .query_row(
                    "SELECT m.content FROM messages m JOIN members s
                 ON s.id=m.sender_member_id AND s.group_id=m.group_id
                 WHERE m.group_id=?1 AND m.id=?2 AND m.status='completed'
                   AND s.kind IN ('agent','chatbot') AND s.roster_hidden=0
                   AND m.rowid < (SELECT rowid FROM messages WHERE group_id=?1 AND id=?3)",
                    params![run.group_id, quoted, run.root_message_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(content) = reply {
                let reply = extract_channel_text(&content, "final");
                if !reply.trim().is_empty() {
                    text.push_str("\n\n引用的回复：\n");
                    text.push_str(&reply);
                }
            }
        }
    }
    Ok(text)
}

/// Bound by insertion order, including when multiple messages share one timestamp.
/// A queued task must never observe later requests, even on a retry.
pub(crate) fn user_history(
    conn: &Connection,
    run: &TaskRun,
    after: Option<&str>,
    limit: i64,
) -> AppResult<Vec<Message>> {
    let mut stmt=conn.prepare(
        "SELECT m.id,m.group_id,m.sender_member_id,m.parent_run_id,m.content,m.status,m.created_at
         FROM messages m JOIN members s ON s.id=m.sender_member_id AND s.group_id=m.group_id
         WHERE m.group_id=?1 AND s.kind='user' AND m.status='completed' AND m.parent_run_id IS NULL
           AND m.rowid <= (SELECT rowid FROM messages WHERE group_id=?1 AND id=?2)
           AND m.rowid > COALESCE((SELECT rowid FROM messages WHERE group_id=?1 AND id=?3),0)
         ORDER BY m.rowid DESC LIMIT ?4",
    ).map_err(|e|e.to_string())?;
    let mut history = stmt
        .query_map(
            params![run.group_id, run.root_message_id, after, limit],
            db::message_from_row,
        )
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    history.reverse();
    Ok(history)
}

// Legacy summaries mixed every sender's messages. Keep using the existing table
// but only resume explicitly scoped folds whose final message predates this root.
#[derive(serde::Serialize, serde::Deserialize)]
struct UserSummary {
    agent: String,
    through_user_message: String,
    text: String,
}

pub(crate) fn chatbot_window(
    conn: &Connection,
    run: &TaskRun,
    limit: i64,
) -> AppResult<(String, Vec<Message>)> {
    let summary = db::get_chat_context_summary(conn, &run.group_id)?
        .and_then(|row| serde_json::from_str::<UserSummary>(&row.summary_text).ok())
        .filter(|s| s.agent == run.agent_member_id);
    if let Some(s) = summary {
        let earlier: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM messages a JOIN messages b ON a.group_id=b.group_id
             WHERE a.group_id=?1 AND a.id=?2 AND b.id=?3 AND a.rowid<b.rowid)",
                params![run.group_id, s.through_user_message, run.root_message_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if earlier {
            let messages = user_history(conn, run, Some(&s.through_user_message), limit)?;
            return Ok((s.text, messages));
        }
    }
    Ok((String::new(), user_history(conn, run, None, limit)?))
}

pub(crate) fn save_summary(
    conn: &Connection,
    run: &TaskRun,
    through: &Message,
    text: &str,
) -> AppResult<()> {
    let summary = UserSummary {
        agent: run.agent_member_id.clone(),
        through_user_message: through.id.clone(),
        text: text.to_owned(),
    };
    db::upsert_chat_context_summary(
        conn,
        &run.group_id,
        &serde_json::to_string(&summary).map_err(|e| e.to_string())?,
        through.created_at,
    )
}

// Quoted and delegated replies may only enter this task's fresh CLI process.
// Reuse the agent's normal session only when it was created after this boundary.
pub(crate) fn can_resume(run: &TaskRun, root: &str) -> bool {
    run.parent_run_id.is_none() && quote_id(root).is_none()
}

fn session_key(run: &TaskRun) -> String {
    format!("conversation.users.v1.session.{}", run.agent_member_id)
}

pub(crate) fn session(conn: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    let trusted = db::get_setting_str(conn, &session_key(run))?;
    Ok(db::get_cli_session_id(conn, &run.agent_member_id)?
        .filter(|id| trusted.as_ref() == Some(id)))
}

pub(crate) fn save_session(conn: &Connection, run: &TaskRun, id: Option<&str>) -> AppResult<()> {
    db::set_cli_session_id(conn, &run.agent_member_id, id)?;
    db::set_setting_str(conn, &session_key(run), id.unwrap_or_default())
}
