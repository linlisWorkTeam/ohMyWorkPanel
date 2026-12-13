use super::{session::session_error, web_emit, AppState};
use crate::{
    agents::cli_switch::{self, Error},
    auth::WebSession,
    db,
    models::Member,
};
use axum::{
    extract::{Path, RawQuery, State},
    http::StatusCode,
    Extension, Json,
};
use rusqlite::TransactionBehavior;
use std::sync::Arc;

pub(super) fn failure(e: Error) -> (StatusCode, &'static str) {
    let status = match e {
        Error::Denied => StatusCode::FORBIDDEN,
        Error::Invalid => StatusCode::BAD_REQUEST,
        Error::Busy | Error::Stale => StatusCode::CONFLICT,
        Error::Storage => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, e.message())
}

pub(super) async fn update(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<Member>, (StatusCode, &'static str)> {
    write(
        &state,
        &session,
        group,
        member,
        query,
        body,
        cli_switch::apply,
    )
}

pub(super) async fn setting(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<Member>, (StatusCode, &'static str)> {
    write(
        &state,
        &session,
        group,
        member,
        query,
        body,
        |tx, g, m, input| cli_switch::setting::update(tx, g, m, input, false),
    )
}

fn write<T: serde::de::DeserializeOwned>(
    state: &AppState,
    session: &WebSession,
    group: String,
    member: String,
    query: Option<String>,
    body: serde_json::Value,
    apply: impl FnOnce(&rusqlite::Transaction<'_>, &str, &str, T) -> Result<Member, Error>,
) -> Result<Json<Member>, (StatusCode, &'static str)> {
    let mut c = db::open_db(&state.db_path).map_err(|_| failure(Error::Storage))?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| failure(Error::Storage))?;
    session
        .check(&tx)
        .map_err(|e| (session_error(e), "无法验证当前会话。"))?;
    if !db::is_admin_user(&tx, &session.claims.sub).map_err(|_| failure(Error::Storage))? {
        return Err(failure(Error::Denied));
    }
    if query.is_some_and(|q| !q.is_empty()) || !body.is_object() {
        return Err(failure(Error::Invalid));
    }
    let input = serde_json::from_value(body).map_err(|_| failure(Error::Invalid))?;
    let saved = apply(&tx, &group, &member, input).map_err(failure)?;
    tx.commit().map_err(|_| failure(Error::Storage))?;
    web_emit(&state.tx, &group, "group_updated", None, None, None, None);
    Ok(Json(saved))
}
