//! Account history is scoped to the caller's original, still-active seats.
//! Page rows and whole-history totals come from one authenticated snapshot.
use super::{session::session_error, AppState};
use crate::{
    auth::WebSession,
    db::{self, AppResult},
    groups::{delivery, personal_runs},
};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    Extension, Json,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Paging {
    offset: usize,
    limit: usize,
}

impl Default for Paging {
    fn default() -> Self {
        Self {
            offset: 0,
            limit: 20,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct History {
    total_runs: usize,
    known_tokens: Option<u64>,
    unknown_runs: usize,
    runs: Vec<Run>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    run_id: String,
    group_id: String,
    group_name: String,
    agent_name: String,
    status: String,
    created_at: i64,
    tokens: Option<u64>,
}

fn page(conn: &Connection, ids: &[String]) -> AppResult<Vec<Run>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let selected = serde_json::to_string(ids).map_err(|e| e.to_string())?;
    let mut statement = conn
        .prepare(
            "SELECT t.id,t.group_id,g.name,a.display_name,t.status,t.created_at
             FROM json_each(?1) i
             JOIN task_runs t ON t.id=i.value
             JOIN groups g ON g.id=t.group_id
             JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
             ORDER BY i.key",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([selected], |row| {
            Ok(Run {
                run_id: row.get(0)?,
                group_id: row.get(1)?,
                group_name: row.get(2)?,
                agent_name: row.get(3)?,
                status: row.get(4)?,
                created_at: row.get(5)?,
                tokens: None,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

fn history(conn: &Connection, user: &str, paging: Paging) -> AppResult<History> {
    let ids = personal_runs::owned(conn, user)?;
    let remaining = ids.get(paging.offset..).unwrap_or_default();
    let mut runs = page(conn, &remaining[..paging.limit.min(remaining.len())])?;
    // Keep token slots for at most one page while folding the entire history.
    let mut slots: HashMap<_, _> = runs
        .iter_mut()
        .map(|run| (run.run_id.as_str(), &mut run.tokens))
        .collect();
    let mut known_tokens: Option<u64> = None;
    let mut unknown_runs = ids.len();
    delivery::measured_tokens(conn, &ids, |id, value| {
        known_tokens = Some(known_tokens.unwrap_or(0).saturating_add(value));
        unknown_runs -= 1;
        if let Some(slot) = slots.remove(id) {
            *slot = Some(value);
        }
    })?;
    Ok(History {
        total_runs: ids.len(),
        known_tokens,
        unknown_runs,
        runs,
    })
}

pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Query(paging): Query<Paging>,
) -> Result<Json<History>, (StatusCode, &'static str)> {
    const STORAGE: (StatusCode, &str) =
        (StatusCode::INTERNAL_SERVER_ERROR, "个人任务记录读取失败。");
    if !(1..=50).contains(&paging.limit) {
        return Err((StatusCode::BAD_REQUEST, "每页条数应在 1 至 50 之间。"));
    }
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn.transaction().map_err(|_| STORAGE)?;
    session
        .check(&tx)
        .map_err(|e| (session_error(e), "无法验证当前会话。"))?;
    history(&tx, &session.claims.sub, paging)
        .map(Json)
        .map_err(|_| STORAGE)
}
