use super::{session::session_error, web_emit, AppState};
use crate::{
    auth::WebSession,
    db,
    groups::lifecycle::{self, Error, Preview},
    models::Group,
};
use axum::{
    extract::{Path, Query, RawQuery, State},
    http::StatusCode,
    Extension, Json,
};
use serde::Deserialize;
use std::sync::Arc;

type Failure = (StatusCode, &'static str);

fn failure(error: Error) -> Failure {
    let status = match error {
        Error::Session(e) => session_error(e),
        Error::Denied => StatusCode::FORBIDDEN,
        Error::Changed | Error::Blocked => StatusCode::CONFLICT,
        Error::Storage => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, error.message())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Direction {
    archived: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    archived: bool,
    confirmation: Option<String>,
}

pub(super) async fn preview(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(id): Path<String>,
    Query(direction): Query<Direction>,
) -> Result<Json<Preview>, Failure> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| failure(Error::Storage))?;
    lifecycle::preview(&mut conn, Some(&session), &id, direction.archived)
        .map(Json)
        .map_err(failure)
}

pub(super) async fn apply(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<Group>, Failure> {
    const INVALID: Failure = (StatusCode::BAD_REQUEST, "归档请求格式有误。");
    if query.is_some_and(|q| !q.is_empty()) || !input.is_object() {
        return Err(INVALID);
    }
    let change: Change = serde_json::from_value(input).map_err(|_| INVALID)?;
    let conn = db::open_db(&state.db_path).map_err(|_| failure(Error::Storage))?;
    let applied = lifecycle::apply(
        &conn,
        Some(&session),
        &id,
        change.archived,
        change.confirmation.as_deref(),
    )
    .map_err(failure)?;
    let group = applied.signal(&state.sched.cancellations);
    web_emit(&state.tx, &id, "group_updated", None, None, None, None);
    Ok(Json(group))
}
