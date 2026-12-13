//! One snapshot for the actor, page and all-time totals. No prompt, output,
//! error text, tool log or foreign group reference is part of the response.
use super::{desktop, guide, guide_access};
use crate::{db, groups::delivery};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const PAGE_SIZE: usize = 20;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Page {
    member_id: String,
    before_run_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    total_runs: usize,
    completed: usize,
    running: usize,
    queued: usize,
    known_tokens: Option<u64>,
    unknown_runs: usize,
    has_more: bool,
    runs: Vec<Entry>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    run_id: String,
    created_at: i64,
    elapsed_ms: Option<i64>,
    status: String,
    tokens: Option<u64>,
}

#[derive(Debug)]
pub(crate) enum Error {
    Denied,
    Invalid,
    Storage,
}

impl Error {
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Denied => "无法查看该成员的任务历史。",
            Self::Invalid => "历史记录已变更，请从第一页重新读取。",
            Self::Storage => "读取任务历史失败。",
        }
    }
}

pub(crate) fn load(
    c: &rusqlite::Transaction<'_>,
    group: &str,
    user: Option<&str>,
    page: Page,
) -> Result<History, Error> {
    let storage = |_: String| Error::Storage;
    if guide_access::require_visible(c, group).is_err() {
        return Err(Error::Denied);
    }
    match user {
        Some(id) if !db::user_can_access_group(c, id, group).map_err(storage)? => {
            return Err(Error::Denied)
        }
        None if !matches!(
            desktop::startup(c).map_err(storage)?,
            desktop::Startup::Ready { .. }
        ) || guide::access(c).map_err(storage)? == Some(guide::Access::Empty) =>
        {
            return Err(Error::Denied)
        }
        _ => {}
    }
    let valid: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM members m JOIN groups g ON g.id=m.group_id
         WHERE m.group_id=?1 AND m.id=?2 AND m.is_active=1 AND m.kind IN ('agent','chatbot'))",
            [group, &page.member_id],
            |row| row.get(0),
        )
        .map_err(|_| Error::Storage)?;
    if !valid {
        return Err(Error::Denied);
    }
    collect(c, group, page)
}

fn collect(c: &Connection, group: &str, page: Page) -> Result<History, Error> {
    let storage = |_: rusqlite::Error| Error::Storage;
    let mut statement = c
        .prepare(
            "SELECT id,created_at,status,started_at,completed_at FROM task_runs
         WHERE group_id=?1 AND agent_member_id=?2 ORDER BY created_at DESC, rowid DESC",
        )
        .map_err(storage)?;
    let mut rows = statement.query([group, &page.member_id]).map_err(storage)?;
    let mut ids = Vec::<String>::new();
    let mut runs = Vec::with_capacity(PAGE_SIZE);
    let mut past_cursor = page.before_run_id.is_none();
    let (mut completed, mut running, mut queued) = (0, 0, 0);
    let mut has_more = false;
    while let Some(row) = rows.next().map_err(storage)? {
        let id: String = row.get(0).map_err(storage)?;
        let status: String = row.get(2).map_err(storage)?;
        match status.as_str() {
            "completed" => completed += 1,
            "running" => running += 1,
            "queued" => queued += 1,
            _ => {}
        }
        if !past_cursor {
            past_cursor = page.before_run_id.as_ref() == Some(&id);
        } else if runs.len() == PAGE_SIZE {
            has_more = true;
        } else {
            let start: Option<i64> = row.get(3).map_err(storage)?;
            let end: Option<i64> = row.get(4).map_err(storage)?;
            runs.push(Entry {
                run_id: id.clone(),
                created_at: row.get(1).map_err(storage)?,
                elapsed_ms: start
                    .zip(end)
                    .and_then(|(a, b)| b.checked_sub(a))
                    .filter(|ms| *ms >= 0),
                status,
                tokens: None,
            });
        }
        ids.push(id);
    }
    if !past_cursor {
        return Err(Error::Invalid);
    }
    let mut slots: HashMap<_, _> = runs
        .iter_mut()
        .map(|r| (r.run_id.as_str(), &mut r.tokens))
        .collect();
    let mut known_tokens: Option<u64> = None;
    let mut unknown_runs = ids.len();
    delivery::measured_tokens(c, &ids, |id, value| {
        known_tokens = Some(known_tokens.unwrap_or(0).saturating_add(value));
        unknown_runs -= 1;
        if let Some(slot) = slots.remove(id) {
            *slot = Some(value);
        }
    })
    .map_err(|_| Error::Storage)?;
    Ok(History {
        total_runs: ids.len(),
        completed,
        running,
        queued,
        known_tokens,
        unknown_runs,
        has_more,
        runs,
    })
}
