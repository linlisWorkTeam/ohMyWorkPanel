//! Treat all free text as private. Rebuild known events from a closed set of
//! labels, canonical IDs and numbers before storage and again for old rows.
use super::LogEntry;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const SOURCES: &[&str] = &[
    "auth",
    "context_seams",
    "group",
    "logs",
    "member",
    "message",
    "perf",
    "run",
    "run_phase",
    "server",
    "slash",
    "updater",
];

pub(super) fn projected() -> String {
    // Filters run on the public labels too. A match count must not disclose
    // a legacy raw source or level. Only compile-time constants enter the SQL.
    let known = SOURCES.join("','");
    format!("(SELECT rowid AS position, id, CASE WHEN level IN ('info','warn','error','debug') THEN level ELSE 'info' END AS level,
      CASE WHEN source IN ('{known}') THEN source ELSE 'other' END AS source,
      message, details, created_at FROM logs) AS projected")
}

fn run_message(message: &str) -> Option<String> {
    let mut parts = message.split_whitespace();
    let prefix = parts.next()?;
    if let Some(id) = prefix.strip_prefix("run=") {
        let id = Uuid::parse_str(id).ok()?;
        let phase = parts.next()?.strip_prefix("phase=")?;
        if !matches!(
            phase,
            "starting"
                | "preparing"
                | "failed"
                | "finalizing"
                | "streaming"
                | "cli_spawn"
                | "awaiting_first_token"
                | "awaiting_review"
                | "completed"
        ) {
            return None;
        }
        let elapsed = parts
            .next()?
            .strip_prefix('+')?
            .strip_suffix("ms")?
            .parse::<u64>()
            .ok()?;
        let total = parts
            .next()?
            .strip_prefix("total=")?
            .strip_suffix("ms")?
            .parse::<u64>()
            .ok()?;
        return Some(format!(
            "run={id} phase={phase} +{elapsed}ms total={total}ms"
        ));
    }
    if prefix != "run" {
        return None;
    }
    let id = Uuid::parse_str(parts.next()?).ok()?;
    let action = match parts.next()? {
        "cancelled" => "cancelled".into(),
        "retried" if parts.next()? == "as" => {
            format!("retried as {}", Uuid::parse_str(parts.next()?).ok()?)
        }
        "human" if parts.next()? == "review:" => match parts.next()? {
            "approved" => "human review: approved".into(),
            "rejected" => "human review: rejected".into(),
            _ => return None,
        },
        _ => return None,
    };
    Some(format!("run {id} {action}"))
}

fn perf(details: &str) -> Option<String> {
    let v: Value = serde_json::from_str(details).ok()?;
    let rss = v.get("rssMb")?.as_f64()?;
    let cpu = v.get("cpuPct")?.as_f64()?;
    let tag = v
        .get("tag")
        .and_then(Value::as_str)
        .filter(|t| matches!(*t, "crit" | "warn" | "ok"))
        .unwrap_or("unknown");
    Some(json!({"rssMb":rss,"cpuPct":cpu,"tag":tag}).to_string())
}

pub(super) fn public(mut row: LogEntry) -> LogEntry {
    if Uuid::parse_str(&row.id).is_err() {
        let digest = Sha256::digest(row.id.as_bytes());
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&digest[..16]);
        row.id = Uuid::from_bytes(bytes).to_string();
    }
    if !SOURCES.contains(&row.source.as_str()) {
        row.source = "other".into();
    }
    row.details = match row.source.as_str() {
        "perf" => row.details.as_deref().and_then(perf),
        _ => None,
    };
    let raw = row.message.as_str();
    let label = match row.source.as_str() {
        "auth" if raw.starts_with("user logged in") => "user logged in",
        "auth" => "login failed",
        "context_seams" => "context sections recorded",
        "group" => "group created",
        "logs" => "logs cleared by user",
        "member" if raw.starts_with("member added") => "member added",
        "member" if raw.contains(" retiring") => "member retiring",
        "member" if raw.contains(" purged") => "member purged",
        "member" => "member removed",
        "message" => "message sent",
        "perf" => "process metrics",
        "run" | "run_phase" => {
            row.message = run_message(raw).unwrap_or_else(|| "run event".into());
            return row;
        }
        "server" => "ohMyWorkPanel Web Server started",
        "slash" => "slash command handled",
        "updater" if raw.starts_with("check: all sources failed") => "check: all sources failed",
        "updater" => "update check",
        _ => "details withheld",
    };
    row.message = label.into();
    row
}
