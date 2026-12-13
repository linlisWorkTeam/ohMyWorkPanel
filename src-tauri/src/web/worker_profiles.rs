use super::{session::session_error, web_emit, AppState};
use crate::{
    agents::worker_profile::{self, Error, Profile, Public},
    auth::WebSession,
    db,
};
use axum::{
    extract::{Path, RawQuery, State},
    http::StatusCode,
    Extension, Json,
};
use rusqlite::{Transaction, TransactionBehavior};
use std::sync::Arc;

type Failure = (StatusCode, &'static str);
const STORAGE: Failure = (StatusCode::INTERNAL_SERVER_ERROR, "成员资料操作失败。");

fn failure(e: Error) -> Failure {
    let status = match e {
        Error::Denied => StatusCode::FORBIDDEN,
        Error::Invalid => StatusCode::BAD_REQUEST,
        Error::Busy => StatusCode::CONFLICT,
        Error::Storage => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, e.message())
}

fn authorize(
    tx: &Transaction<'_>,
    session: &WebSession,
    query: Option<String>,
    group: &str,
    private: bool,
) -> Result<(), Failure> {
    if query.is_some_and(|q| !q.is_empty()) {
        return Err(failure(Error::Invalid));
    }
    session
        .check(tx)
        .map_err(|e| (session_error(e), "无法验证当前会话。"))?;
    let allowed = if private {
        db::is_admin_user(tx, &session.claims.sub)
    } else {
        db::user_can_access_group(tx, &session.claims.sub, group)
    }
    .map_err(|_| STORAGE)?;
    if !allowed {
        return Err(failure(Error::Denied));
    }
    Ok(())
}

pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(group): Path<String>,
    RawQuery(query): RawQuery,
) -> Result<Json<Vec<Public>>, Failure> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn.transaction().map_err(|_| STORAGE)?;
    authorize(&tx, &session, query, &group, false)?;
    worker_profile::list(&tx, &group).map(Json).map_err(failure)
}

pub(super) async fn get(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
) -> Result<Json<Profile>, Failure> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn.transaction().map_err(|_| STORAGE)?;
    authorize(&tx, &session, query, &group, true)?;
    worker_profile::get(&tx, &group, &member)
        .map(Json)
        .map_err(failure)
}

pub(super) async fn update(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<Profile>, Failure> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| STORAGE)?;
    authorize(&tx, &session, query, &group, true)?;
    if !input.is_object() {
        return Err(failure(Error::Invalid));
    }
    let input = serde_json::from_value(input).map_err(|_| failure(Error::Invalid))?;
    let profile = worker_profile::update(&tx, &group, &member, input).map_err(failure)?;
    tx.commit().map_err(|_| STORAGE)?;
    web_emit(&state.tx, &group, "group_updated", None, None, None, None);
    Ok(Json(profile))
}
