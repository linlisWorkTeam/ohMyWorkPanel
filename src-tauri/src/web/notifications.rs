use super::{session::session_error, AppState};
use crate::{
    auth::WebSession,
    db,
    operations::notifications::{self, Item, Mark},
};
use axum::{extract::State, http::StatusCode, Extension, Json};
use std::sync::Arc;

type Response = Result<Json<Vec<Item>>, (StatusCode, String)>;

pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
) -> Response {
    handle(state, session, None).await
}

pub(super) async fn read(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Json(mark): Json<Mark>,
) -> Response {
    if !mark.valid() {
        return Err((StatusCode::BAD_REQUEST, "请重新打开通知中心。".into()));
    }
    handle(state, session, Some(mark)).await
}

fn unavailable() -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, "通知暂时不可用。".into())
}

async fn handle(state: Arc<AppState>, session: Arc<WebSession>, mark: Option<Mark>) -> Response {
    tokio::task::spawn_blocking(move || {
        let mut c = db::open_db(&state.db_path).map_err(|_| unavailable())?;
        let behavior = if mark.is_some() {
            rusqlite::TransactionBehavior::Immediate
        } else {
            rusqlite::TransactionBehavior::Deferred
        };
        let tx = c
            .transaction_with_behavior(behavior)
            .map_err(|_| unavailable())?;
        session
            .check(&tx)
            .map_err(|e| (session_error(e), "当前会话已失效。".into()))?;
        let items =
            notifications::feed(&tx, Some(&session.claims.sub), mark).map_err(|_| unavailable())?;
        tx.commit().map_err(|_| unavailable())?;
        Ok(Json(items))
    })
    .await
    .map_err(|_| unavailable())?
}

pub(super) async fn target(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<notifications::Target>, (StatusCode, String)> {
    tokio::task::spawn_blocking(move || {
        let mut c = db::open_db(&state.db_path).map_err(|_| unavailable())?;
        let tx = c.transaction().map_err(|_| unavailable())?;
        session
            .check(&tx)
            .map_err(|e| (session_error(e), "当前会话已失效。".into()))?;
        notifications::target(&tx, Some(&session.claims.sub), &id)
            .map_err(|_| unavailable())?
            .map(Json)
            .ok_or_else(|| (StatusCode::NOT_FOUND, "该通知已失效。".into()))
    })
    .await
    .map_err(|_| unavailable())?
}
