use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;

use super::{Attachment, MAX_BYTES};
use crate::web::{AppState, ClaimsExtractor};

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route(
            "/api/groups/{group_id}/messages/{message_id}/attachments",
            post(upload),
        )
        .route(
            "/api/groups/{group_id}/messages/{message_id}/attachments/{attachment_id}",
            get(download),
        )
        .layer(DefaultBodyLimit::max(MAX_BYTES))
}

#[derive(Deserialize)]
struct UploadQuery {
    name: String,
}

fn authorize(
    state: &AppState,
    user: &str,
    group: &str,
    administrator: bool,
) -> Result<(), (StatusCode, String)> {
    let conn = crate::db::open_db(&state.db_path)
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "读取授权失败".into()))?;
    crate::db::require_group_access(&conn, user, group)
        .map_err(|_| (StatusCode::FORBIDDEN, "无权访问该群组".into()))?;
    if administrator {
        crate::db::require_admin(&conn, user)
            .map_err(|_| (StatusCode::FORBIDDEN, "发布附件需要管理员权限".into()))?;
    }
    Ok(())
}

async fn upload(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group, message)): Path<(String, String)>,
    Query(query): Query<UploadQuery>,
    bytes: Bytes,
) -> Result<Json<Attachment>, (StatusCode, String)> {
    authorize(&state, &claims.sub, &group, true)?;
    let attachment = super::publish(
        &state.db_path,
        &claims.sub,
        &group,
        &message,
        &query.name,
        &bytes,
    )
    .map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            "附件发布失败：请核对消息、文件名、大小与存储状态".into(),
        )
    })?;
    let event = serde_json::json!({"kind":"message_updated","groupId":group,"messageId":message});
    let _ = state.tx.send(event.to_string());
    Ok(Json(attachment))
}

async fn download(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group, message, id)): Path<(String, String, String)>,
) -> Result<(HeaderMap, Vec<u8>), (StatusCode, String)> {
    authorize(&state, &claims.sub, &group, false)?;
    let download = super::download(&state.db_path, &group, &message, &id)
        .map_err(|_| (StatusCode::NOT_FOUND, "附件不可用或完整性校验失败".into()))?;
    let encoded: String = download
        .attachment
        .name
        .bytes()
        .map(|byte| format!("%{byte:02X}"))
        .collect();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&format!(
            "attachment; filename=\"download\"; filename*=UTF-8''{encoded}"
        ))
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "文件名编码失败".into()))?,
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        "X-Content-Type-Options",
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        "X-Content-SHA256",
        HeaderValue::from_str(&download.attachment.sha256)
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "摘要无效".into()))?,
    );
    Ok((headers, download.bytes))
}
