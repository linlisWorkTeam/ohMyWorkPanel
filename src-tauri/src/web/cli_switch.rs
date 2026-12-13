use super::{session::session_error, web_emit, AppState};
use crate::{
    agents::cli_switch::{self, Error},
    agents::{cli_limits, effort, panel_tools},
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
        Error::Missing => StatusCode::NOT_FOUND,
        Error::Denied => StatusCode::FORBIDDEN,
        Error::Invalid | Error::ClearEffort => StatusCode::BAD_REQUEST,
        Error::Busy
        | Error::Stale
        | Error::ModelChanged
        | Error::ToolsChanged
        | Error::LimitsChanged
        | Error::LimitsIncompatible => StatusCode::CONFLICT,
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

pub(super) async fn model_choice(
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
        crate::agents::model_choice::update,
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

fn authorize(
    tx: &rusqlite::Transaction<'_>,
    session: &WebSession,
    query: Option<String>,
) -> Result<(), (StatusCode, &'static str)> {
    session
        .check(tx)
        .map_err(|e| (session_error(e), "无法验证当前会话。"))?;
    if !db::is_admin_user(tx, &session.claims.sub).map_err(|_| failure(Error::Storage))? {
        return Err(failure(Error::Denied));
    }
    if query.is_some_and(|q| !q.is_empty()) {
        return Err(failure(Error::Invalid));
    }
    Ok(())
}

pub(super) async fn get_effort(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
) -> Result<Json<effort::View>, (StatusCode, &'static str)> {
    read(&state, &session, &group, &member, query, effort::get)
}

pub(super) async fn set_effort(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<effort::View>, (StatusCode, &'static str)> {
    write(&state, &session, group, member, query, body, effort::update)
}

pub(super) async fn get_cli_limits(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
) -> Result<Json<cli_limits::View>, (StatusCode, &'static str)> {
    read(&state, &session, &group, &member, query, cli_limits::get)
}

pub(super) async fn set_cli_limits(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<cli_limits::View>, (StatusCode, &'static str)> {
    write(
        &state,
        &session,
        group,
        member,
        query,
        body,
        cli_limits::update,
    )
}

pub(super) async fn get_panel_tools(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
) -> Result<Json<panel_tools::Permissions>, (StatusCode, &'static str)> {
    read(&state, &session, &group, &member, query, panel_tools::get)
}

pub(super) async fn set_panel_tools(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<panel_tools::Permissions>, (StatusCode, &'static str)> {
    write(
        &state,
        &session,
        group,
        member,
        query,
        body,
        panel_tools::update_checked,
    )
}

fn read<R>(
    state: &AppState,
    session: &WebSession,
    group: &str,
    member: &str,
    query: Option<String>,
    get: impl FnOnce(&rusqlite::Transaction<'_>, &str, &str) -> Result<R, Error>,
) -> Result<Json<R>, (StatusCode, &'static str)> {
    let mut c = db::open_db(&state.db_path).map_err(|_| failure(Error::Storage))?;
    let tx = c.transaction().map_err(|_| failure(Error::Storage))?;
    authorize(&tx, session, query)?;
    get(&tx, group, member).map(Json).map_err(failure)
}

fn write<T: serde::de::DeserializeOwned, R>(
    state: &AppState,
    session: &WebSession,
    group: String,
    member: String,
    query: Option<String>,
    body: serde_json::Value,
    apply: impl FnOnce(&rusqlite::Transaction<'_>, &str, &str, T) -> Result<R, Error>,
) -> Result<Json<R>, (StatusCode, &'static str)> {
    let mut c = db::open_db(&state.db_path).map_err(|_| failure(Error::Storage))?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| failure(Error::Storage))?;
    authorize(&tx, session, query)?;
    if !body.is_object() {
        return Err(failure(Error::Invalid));
    }
    let input = serde_json::from_value(body).map_err(|_| failure(Error::Invalid))?;
    let saved = apply(&tx, &group, &member, input).map_err(failure)?;
    tx.commit().map_err(|_| failure(Error::Storage))?;
    web_emit(&state.tx, &group, "group_updated", None, None, None, None);
    Ok(Json(saved))
}

pub(super) async fn model_catalog(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path((group, member)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<crate::agents::member_catalog::Catalog>, (StatusCode, &'static str)> {
    use crate::agents::member_catalog;
    let read = || {
        let mut c = db::open_db(&state.db_path).map_err(|_| failure(Error::Storage))?;
        let tx = c.transaction().map_err(|_| failure(Error::Storage))?;
        authorize(&tx, &session, query.clone())?;
        if !body.is_object() {
            return Err(failure(Error::Invalid));
        }
        let input = serde_json::from_value(body.clone()).map_err(|_| failure(Error::Invalid))?;
        member_catalog::snapshot(&tx, &group, &member, &input).map_err(failure)
    };
    let initial = read()?;
    let models = initial.fetch(false).await;
    initial.finish(read()?, models).map(Json).map_err(failure)
}

pub(super) async fn detect(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(member): Path<String>,
    RawQuery(query): RawQuery,
    body: axum::body::Bytes,
) -> Result<Json<String>, (StatusCode, &'static str)> {
    use crate::agents::availability;
    let mut c = db::open_db(&state.db_path).map_err(|_| failure(Error::Storage))?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| failure(Error::Storage))?;
    authorize(&tx, &session, query)?;
    if !body.is_empty()
        && !matches!(serde_json::from_slice(&body), Ok(serde_json::Value::Object(fields)) if fields.is_empty())
    {
        return Err(failure(Error::Invalid));
    }
    // The web probe performs only local configuration checks and a lookup
    // under the runner's trusted roots. It never executes a host program.
    let probe = availability::probe(&tx, &member).map_err(|_| failure(Error::Denied))?;
    let status = probe
        .save(&tx, &member, probe.web_ready())
        .map_err(|_| failure(Error::Storage))?;
    tx.commit().map_err(|_| failure(Error::Storage))?;
    web_emit(
        &state.tx,
        &probe.group,
        "group_updated",
        None,
        None,
        None,
        None,
    );
    Ok(Json(status))
}
