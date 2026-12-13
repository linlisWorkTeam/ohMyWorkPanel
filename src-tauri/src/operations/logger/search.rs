//! An append-only log has a stable rowid ceiling until a clear. Pin the
//! ceiling's identity too, since SQLite can reuse a rowid after deletion.
#[cfg(any(feature = "gui", test))]
pub(crate) mod export;

use super::{privacy, LogEntry, LogLevel};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Query {
    text: Option<String>,
    source: Option<String>,
    level: Option<LogLevel>,
    offset: Option<u32>,
    limit: Option<u32>,
    snapshot: Option<String>,
}

impl Query {
    pub(crate) fn valid(&self) -> bool {
        self.limit.is_none_or(|limit| (1..=500).contains(&limit))
            && [&self.source, &self.text]
                .into_iter()
                .flatten()
                .all(|s| s.chars().count() <= 128)
            && self.snapshot.as_ref().is_none_or(|s| s.len() <= 96)
    }
}

#[derive(Default, Serialize)]
pub struct Page {
    pub entries: Vec<LogEntry>,
    pub total: usize,
    pub snapshot: String,
    pub expired: bool,
}

fn anchor(row: i64, id: &str) -> String {
    format!("{row}:{:x}", Sha256::digest(id.as_bytes()))
}

fn ceiling(conn: &Connection, requested: Option<&str>) -> rusqlite::Result<Option<(i64, String)>> {
    if let Some(value) = requested {
        if value == anchor(0, "") {
            return Ok(Some((0, value.into())));
        }
        let Some(row) = value
            .split_once(':')
            .and_then(|(s, _)| s.parse::<i64>().ok())
        else {
            return Ok(None);
        };
        let id: Option<String> = conn
            .query_row("SELECT id FROM logs WHERE rowid=?1", [row], |r| r.get(0))
            .optional()?;
        return Ok(id
            .filter(|id| anchor(row, id) == value)
            .map(|_| (row, value.into())));
    }
    let (row, id): (i64, String) = conn
        .query_row(
            "SELECT rowid,id FROM logs ORDER BY rowid DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or_default();
    Ok(Some((row, anchor(row, &id))))
}

fn matches(entry: &LogEntry, term: &str) -> bool {
    [&entry.id, &entry.level, &entry.source, &entry.message]
        .into_iter()
        .chain(entry.details.iter())
        .any(|s| s.to_lowercase().contains(term))
}

/// Both transports supply a single read transaction for ceiling, count and rows.
pub(crate) fn page(conn: &Connection, query: &Query) -> Result<Page, String> {
    if !query.valid() {
        return Err("请检查搜索长度和分页参数。".into());
    }
    select(conn, query).map_err(|_| "日志读取失败。".into())
}

fn select(conn: &Connection, q: &Query) -> rusqlite::Result<Page> {
    let Some((upper, snapshot)) = ceiling(conn, q.snapshot.as_deref())? else {
        return Ok(Page {
            expired: true,
            ..Default::default()
        });
    };
    let mut page = Page {
        snapshot,
        ..Default::default()
    };
    let level = q.level.as_ref().map(ToString::to_string);
    let source = q
        .source
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let text = q.text.as_deref().unwrap_or("").trim().to_lowercase();
    let limit = q.limit.unwrap_or(50) as usize;
    let offset = q.offset.unwrap_or_default() as usize;
    let filter = filter_sql();
    let mut sql=format!("SELECT id,level,source,message,details,created_at {filter} ORDER BY created_at DESC,id DESC");
    let mut values = params![upper, level, source].to_vec();
    // Without a keyword SQLite can count the rows without reading any detail.
    if text.is_empty() {
        page.total = conn.query_row(
            &format!("SELECT COUNT(*) {filter}"),
            values.as_slice(),
            |r| r.get(0),
        )?;
        sql.push_str(" LIMIT ?4 OFFSET ?5");
        values.push(&limit);
        values.push(&offset);
    }
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(values.as_slice(), super::read_entry)?;
    for row in rows {
        let entry = privacy::public(row?);
        if !text.is_empty() {
            // Never use a predicate on the original message or details.
            if !matches(&entry, &text) {
                continue;
            }
            page.total += 1;
            if page.total <= offset || page.entries.len() == limit {
                continue;
            }
        }
        page.entries.push(entry);
    }
    Ok(page)
}

fn filter_sql() -> String {
    format!(
        "FROM {} WHERE position<=?1 AND (?2 IS NULL OR level=?2) AND instr(lower(source),?3)>0",
        privacy::projected()
    )
}
