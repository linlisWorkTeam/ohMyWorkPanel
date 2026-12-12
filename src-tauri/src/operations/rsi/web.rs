use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
    Json, Router,
};

use crate::web::{AppState, ClaimsExtractor};

use super::{observe, Observation, ObservationError, ObservationQuery};

pub fn routes() -> Router<Arc<AppState>> {
    Router::new().route("/api/groups/{group_id}/rsi/snapshot", get(snapshot))
}

async fn snapshot(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Query(query): Query<ObservationQuery>,
) -> Result<Json<Observation>, (StatusCode, String)> {
    observe(&state.db_path, &claims.sub, &group_id, query)
        .map(Json)
        .map_err(|error| match error {
            ObservationError::Forbidden => (StatusCode::FORBIDDEN, "无权访问该群组。".into()),
            ObservationError::NotFound => (StatusCode::NOT_FOUND, "找不到群聊。".into()),
            ObservationError::InvalidCursor => (
                StatusCode::BAD_REQUEST,
                "beforeCreatedAt 与 beforeId 必须同时提供。".into(),
            ),
            ObservationError::Database(error) => {
                eprintln!("RSI snapshot read failed: {error}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "读取反馈快照失败。".into(),
                )
            }
        })
}
