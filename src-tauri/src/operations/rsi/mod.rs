//! Read-only feedback projection. This module has no scheduler or model client.

pub mod web;

#[cfg(test)]
mod tests;

use std::path::Path;

use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationQuery {
    pub limit: Option<i64>,
    pub before_created_at: Option<i64>,
    pub before_id: Option<String>,
}

#[derive(Debug)]
pub enum ObservationError {
    Forbidden,
    NotFound,
    InvalidCursor,
    Database(String),
}

impl From<rusqlite::Error> for ObservationError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error.to_string())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    pub runtime: &'static str,
    pub read_only: bool,
    pub group_id: String,
    pub native_run_count: i64,
    pub unlinked_message_count: i64,
    pub runs: Vec<ObservedRun>,
    pub has_more: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservedRun {
    pub id: String,
    pub root_message_id: String,
    pub agent_member_id: String,
    pub status: String,
    pub output_message_id: Option<String>,
    pub review_status: Option<String>,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub completed_at: Option<i64>,
    pub feedback_up: i64,
    pub feedback_down: i64,
    pub final_text: String,
    pub content_omitted: bool,
}

/// Authorization and all reads share one SQLite snapshot. Opening an observer
/// cannot create/migrate the database, recover tasks, or write feedback.
pub fn observe(
    path: &Path,
    user_id: &str,
    group_id: &str,
    query: ObservationQuery,
) -> Result<Observation, ObservationError> {
    if query.before_created_at.is_some() != query.before_id.is_some() {
        return Err(ObservationError::InvalidCursor);
    }
    let mut connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let transaction = connection.transaction()?;
    crate::db::require_group_access(&transaction, user_id, group_id)
        .map_err(|_| ObservationError::Forbidden)?;
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM groups WHERE id=?1)",
        [group_id],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(ObservationError::NotFound);
    }
    let native_run_count = transaction.query_row(
        "SELECT COUNT(*) FROM task_runs WHERE group_id=?1",
        [group_id],
        |row| row.get(0),
    )?;
    // Unlinked includes human requests and bridge notices; do not label every
    // such message as a bridge event or count it as a completed execution.
    let unlinked_message_count = transaction.query_row(
        "SELECT COUNT(*) FROM messages WHERE group_id=?1 AND parent_run_id IS NULL",
        [group_id],
        |row| row.get(0),
    )?;
    let limit = query.limit.unwrap_or(20).clamp(1, 50) as usize;
    let mut statement = transaction.prepare(
        "SELECT r.id,r.root_message_id,r.agent_member_id,r.status,m.id,
                r.review_status,r.created_at,r.started_at,r.completed_at,
                (SELECT COUNT(*) FROM message_feedback f WHERE f.message_id=m.id AND f.vote='up'),
                (SELECT COUNT(*) FROM message_feedback f WHERE f.message_id=m.id AND f.vote='down'),
                CASE WHEN length(m.content)<=1048576 THEN m.content END,
                COALESCE(length(m.content)>1048576,0)
         FROM task_runs r
         LEFT JOIN messages m ON m.id=r.output_message_id AND m.group_id=r.group_id
         WHERE r.group_id=?1 AND (?2 IS NULL OR r.created_at<?2 OR (r.created_at=?2 AND r.id<?3))
         ORDER BY r.created_at DESC,r.id DESC LIMIT ?4",
    )?;
    let mut runs = statement
        .query_map(
            params![
                group_id,
                query.before_created_at,
                query.before_id,
                limit + 1
            ],
            |row| {
                let content: Option<String> = row.get(11)?;
                let full = crate::message_content::extract_channel_text(
                    content.as_deref().unwrap_or_default(),
                    "final",
                );
                let mut characters = full.chars();
                let final_text: String = characters.by_ref().take(16384).collect();
                let truncated = characters.next().is_some();
                Ok(ObservedRun {
                    id: row.get(0)?,
                    root_message_id: row.get(1)?,
                    agent_member_id: row.get(2)?,
                    status: row.get(3)?,
                    output_message_id: row.get(4)?,
                    review_status: row.get(5)?,
                    created_at: row.get(6)?,
                    started_at: row.get(7)?,
                    completed_at: row.get(8)?,
                    feedback_up: row.get(9)?,
                    feedback_down: row.get(10)?,
                    final_text,
                    content_omitted: row.get::<_, bool>(12)? || truncated,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let has_more = runs.len() > limit;
    runs.truncate(limit);
    Ok(Observation {
        runtime: "ohMyRsiAgent",
        read_only: true,
        group_id: group_id.into(),
        native_run_count,
        unlinked_message_count,
        runs,
        has_more,
    })
}
