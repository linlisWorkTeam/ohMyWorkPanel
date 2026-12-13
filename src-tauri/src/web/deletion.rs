use super::{session::session_error, AppState};
use crate::{
    auth::WebSession,
    db,
    groups::deletion::{self, Error, Preview, Receipt},
};
use axum::{
    extract::{Path, RawQuery, State},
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
        Error::Changed | Error::Blocked | Error::Linked => StatusCode::CONFLICT,
        Error::Storage => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, error.message())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    name: String,
    confirmation: String,
}

pub(super) async fn preview(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(id): Path<String>,
) -> Result<Json<Preview>, Failure> {
    let mut c = db::open_db(&state.db_path).map_err(|_| failure(Error::Storage))?;
    deletion::preview(&mut c, Some(&session), &id)
        .map(Json)
        .map_err(failure)
}

pub(super) async fn apply(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<Receipt>, Failure> {
    const INVALID: Failure = (StatusCode::BAD_REQUEST, "请输入项目群名称并重新确认。");
    if query.is_some_and(|s| !s.is_empty()) || !input.is_object() {
        return Err(INVALID);
    }
    let change: Input = serde_json::from_value(input).map_err(|_| INVALID)?;
    let mut c = db::open_db(&state.db_path).map_err(|_| failure(Error::Storage))?;
    let applied = deletion::apply(
        &mut c,
        Some(&session),
        &id,
        &change.name,
        &change.confirmation,
    )
    .map_err(failure)?;
    let viewers = applied.viewers.clone();
    let receipt = applied.finish(&state.sched);
    for user in viewers {
        let _ = state.tx.send(
            serde_json::json!({"kind":"group_deleted","groupId":id,"userId":user,"ts":db::now()})
                .to_string(),
        );
    }
    Ok(Json(receipt))
}
