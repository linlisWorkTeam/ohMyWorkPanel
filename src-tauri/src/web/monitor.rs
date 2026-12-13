use super::{map_acl_err, require_admin, session::session_error, AppState};
use crate::{auth::WebSession, db, metrics, operations::monitor};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    Extension, Json,
};
use std::sync::Arc;

type Failure = (StatusCode, String);

fn with_admin<T>(
    state: &AppState,
    session: &WebSession,
    read: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<T, Failure>,
) -> Result<Json<T>, Failure> {
    let mut c = db::open_db(&state.db_path).map_err(|_| unavailable())?;
    let tx = c.transaction().map_err(|_| unavailable())?;
    session
        .check(&tx)
        .map_err(|e| (session_error(e), "当前会话已失效。".into()))?;
    require_admin(&tx, &session.claims.sub).map_err(map_acl_err)?;
    read(&tx).map(Json)
}

fn unavailable() -> Failure {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "监控数据暂时无法读取。".into(),
    )
}

pub(super) async fn latest(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
) -> Result<Json<metrics::Sample>, Failure> {
    with_admin(&state, &session, |tx| {
        metrics::latest_in(tx).ok_or((StatusCode::NOT_FOUND, "no metrics sample yet".into()))
    })
}

pub(super) async fn runs(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Query(window): Query<monitor::Window>,
) -> Result<Json<monitor::Report>, Failure> {
    with_admin(&state, &session, |tx| {
        if !window.valid() {
            return Err((StatusCode::BAD_REQUEST, "请选择有效的监控时间范围。".into()));
        }
        monitor::report(tx, window).map_err(|_| unavailable())
    })
}
