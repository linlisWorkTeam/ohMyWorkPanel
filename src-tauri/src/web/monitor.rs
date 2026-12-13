use super::{map_acl_err, require_admin, session::session_error, AppState};
use crate::operations::monitor::alerts;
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
    authorize(&tx, session)?;
    read(&tx).map(Json)
}

fn authorize(tx: &rusqlite::Transaction<'_>, session: &WebSession) -> Result<(), Failure> {
    session
        .check(tx)
        .map_err(|e| (session_error(e), "当前会话已失效。".into()))?;
    require_admin(tx, &session.claims.sub).map_err(map_acl_err)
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

pub(super) async fn host(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
) -> Result<Json<crate::operations::host::Sample>, Failure> {
    let Json(()) = with_admin(&state, &session, |_| Ok(()))?;
    let sample = crate::operations::host::sample(&state.db_path)
        .await
        .map_err(|_| unavailable())?;
    with_admin(&state, &session, |_| Ok(sample))
}

pub(super) async fn runtime(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
) -> Result<Json<crate::operations::runtime::Report>, Failure> {
    let Json(inventory) = with_admin(&state, &session, |tx| {
        crate::operations::runtime::inventory(tx, true).map_err(|_| unavailable())
    })?;
    let report = inventory.inspect().await.map_err(|_| unavailable())?;
    let users = state.presence.candidates();
    with_admin(&state, &session, |tx| {
        let mut count = 0;
        for user in users {
            match user.check(tx) {
                Ok(()) => count += 1,
                Err(crate::auth::SessionError::Invalid) => continue,
                Err(crate::auth::SessionError::Unavailable) => return Err(unavailable()),
            }
        }
        Ok(report.with_users(count))
    })
}

pub(super) async fn alerts(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
) -> Result<Json<alerts::Alerts>, Failure> {
    let Json(()) = with_admin(&state, &session, |_| Ok(()))?;
    let sample = crate::operations::host::sample(&state.db_path)
        .await
        .map_err(|_| unavailable())?;
    with_admin(&state, &session, |tx| {
        alerts::snapshot(tx, sample, db::now()).map_err(|_| unavailable())
    })
}

pub(super) async fn save_limits(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Json(edit): Json<alerts::Edit>,
) -> Result<Json<alerts::Limits>, Failure> {
    let mut c = db::open_db(&state.db_path).map_err(|_| unavailable())?;
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| unavailable())?;
    authorize(&tx, &session)?;
    let result = alerts::save(&tx, edit).map_err(|err| {
        let code = match err {
            alerts::Failure::Invalid => StatusCode::BAD_REQUEST,
            alerts::Failure::Changed => StatusCode::CONFLICT,
            alerts::Failure::Unavailable => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (code, err.message())
    })?;
    tx.commit().map_err(|_| unavailable())?;
    Ok(Json(result))
}

pub(super) async fn trace(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<monitor::trace::Trace>, Failure> {
    with_admin(&state, &session, |tx| {
        monitor::trace::trace(tx, &id)
            .map_err(|_| unavailable())?
            .ok_or((StatusCode::NOT_FOUND, "未找到运行。".into()))
    })
}
