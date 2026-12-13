use super::{session::session_error, web_emit, AppState};
use crate::{
    auth::WebSession,
    db,
    groups::profile::{self, Error, Profile},
};
use axum::{
    extract::{Path, Query, RawQuery, State},
    http::StatusCode,
    Extension, Json,
};
use rusqlite::TransactionBehavior;
use std::sync::Arc;

type Failure = (StatusCode, &'static str);
const STORAGE: Failure = (StatusCode::INTERNAL_SERVER_ERROR, "群资料操作失败。");

fn failure(error: Error) -> Failure {
    let status = match error {
        Error::Denied => StatusCode::FORBIDDEN,
        Error::Invalid => StatusCode::BAD_REQUEST,
        Error::Storage => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, error.message())
}

pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    RawQuery(query): RawQuery,
) -> Result<Json<Vec<Profile>>, Failure> {
    if query.is_some_and(|q| !q.is_empty()) {
        return Err(failure(Error::Invalid));
    }
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn.transaction().map_err(|_| STORAGE)?;
    session
        .check(&tx)
        .map_err(|e| (session_error(e), "无法验证当前会话。"))?;
    profile::list(&tx, Some(&session.claims.sub))
        .map(Json)
        .map_err(|_| STORAGE)
}

pub(super) async fn update(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<Profile>, Failure> {
    if query.is_some_and(|q| !q.is_empty()) || !input.is_object() {
        return Err(failure(Error::Invalid));
    }
    let change = serde_json::from_value(input).map_err(|_| failure(Error::Invalid))?;
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| STORAGE)?;
    session
        .check(&tx)
        .map_err(|e| (session_error(e), "无法验证当前会话。"))?;
    let saved = profile::update(&tx, Some(&session.claims.sub), &id, change).map_err(failure)?;
    tx.commit().map_err(|_| STORAGE)?;
    web_emit(&state.tx, &id, "group_updated", None, None, None, None);
    Ok(Json(saved))
}

pub(super) async fn update_scene(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<crate::groups::scene::Room>, Failure> {
    use crate::groups::scene::{self, Error as SceneError};
    if query.is_some_and(|q| !q.is_empty()) || !input.is_object() {
        return Err((StatusCode::BAD_REQUEST, SceneError::Invalid.message()));
    }
    let change = serde_json::from_value(input)
        .map_err(|_| (StatusCode::BAD_REQUEST, SceneError::Invalid.message()))?;
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| STORAGE)?;
    session
        .check(&tx)
        .map_err(|e| (session_error(e), "无法验证当前会话。"))?;
    let saved = scene::save(&tx, &id, Some(&session.claims.sub), change).map_err(|error| {
        let code = match error {
            SceneError::Denied => StatusCode::FORBIDDEN,
            SceneError::Conflict => StatusCode::CONFLICT,
            SceneError::Invalid => StatusCode::BAD_REQUEST,
            SceneError::Storage => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (code, error.message())
    })?;
    tx.commit().map_err(|_| STORAGE)?;
    web_emit(&state.tx, &id, "group_updated", None, None, None, None);
    Ok(Json(saved))
}

pub(super) async fn scene_history(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(id): Path<String>,
    Query(page): Query<crate::groups::scene::history::Page>,
) -> Result<Json<crate::groups::scene::history::History>, Failure> {
    use crate::groups::scene::history::{self, Error};
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn.transaction().map_err(|_| STORAGE)?;
    session
        .check(&tx)
        .map_err(|e| (session_error(e), "无法验证当前会话。"))?;
    history::load(&tx, &id, Some(&session.claims.sub), page)
        .map(Json)
        .map_err(|e| {
            let status = match e {
                Error::Denied => StatusCode::FORBIDDEN,
                Error::Invalid => StatusCode::BAD_REQUEST,
                Error::Storage => StatusCode::INTERNAL_SERVER_ERROR,
            };
            (status, e.message())
        })
}
