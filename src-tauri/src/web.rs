use axum::{
    extract::ws::{Message as WsMessage, WebSocket},
    extract::{Path, State, WebSocketUpgrade},
    http::{Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{any, delete, get, post, put},
    Json, Router,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::broadcast;

use crate::accounts::{events as audience, invites, web_setup};
use crate::adapters::runner::{RunnerWorkspace, WorkspaceUpdate};
use crate::auth::Claims;
use crate::db::{
    create_feature_db, create_feature_task_db, create_roadmap_item_db, delete_feature_db,
    delete_feature_task_db, delete_roadmap_item_db, get_feature_tasks, get_features,
    get_group as db_get_group, get_groups_for_user, get_members, get_messages_before,
    get_roadmap_items, get_roadmap_state_db, get_runs, get_settings_from, group_state, id,
    is_admin_user, mark_group_read, member_from_row, now, open_db, require_admin,
    require_group_access, update_feature_db, update_feature_task_db, update_group_workspace,
    update_roadmap_item_db,
};
use crate::fs_browse::{self, DirListing};
use crate::groups::{
    dispatch::{Dispatch, SendError},
    git_actions,
    queue::QueueAction,
    queue_access,
    rule_access::{self, Change, RuleView},
    rules::{self, RuleConfig},
    waiting,
};
use crate::logger::{self, LogEntry, LogQuery};
use crate::models::{
    CreateFeatureInput, CreateFeatureTaskInput, CreateRoadmapItemInput, Experience, Feature,
    FeatureTask, Group, GroupState, Member, PresetRole, RoadmapItem, RoadmapState, RuntimeSettings,
    TaskRun, UpdateFeatureInput, UpdateFeatureTaskInput, UpdateRoadmapItemInput,
};
use crate::ops;
use crate::presence::PresenceRegistry;
use crate::scheduler::{self, SchedulerState};
use crate::workflow::access::Kickoff;
// Helper to emit events to WebSocket clients
fn web_emit(
    tx: &broadcast::Sender<String>,
    group_id: &str,
    kind: &str,
    message_id: Option<&str>,
    run_id: Option<&str>,
    status: Option<&str>,
    error: Option<&str>,
) {
    web_emit_delta(tx, group_id, kind, message_id, run_id, status, error, None);
}

#[expect(
    clippy::too_many_arguments,
    reason = "temporary transport helper replaced by typed events"
)]
fn web_emit_delta(
    tx: &broadcast::Sender<String>,
    group_id: &str,
    kind: &str,
    message_id: Option<&str>,
    run_id: Option<&str>,
    status: Option<&str>,
    error: Option<&str>,
    delta: Option<&str>,
) {
    let event = crate::models::ChatEvent {
        kind: kind.into(),
        group_id: group_id.into(),
        run_id: run_id.map(str::to_string),
        message_id: message_id.map(str::to_string),
        delta: delta.map(str::to_string),
        status: status.map(str::to_string),
        error: error.map(str::to_string),
        channel: None,
        replace: None,
        phase: None,
        elapsed_ms: None,
        total_ms: None,
        seq: None,
        delta_count: None,
        rss_mib: None,
    };
    if let Ok(payload) = serde_json::to_string(&event) {
        let _ = tx.send(payload);
    }
}

// === Shared State ===
pub struct AppState {
    pub db_path: std::path::PathBuf,
    pub tx: broadcast::Sender<String>,
    pub sched: SchedulerState,
    pub presence: Arc<PresenceRegistry>,
}

// === Claims Extractor ===
pub struct ClaimsExtractor(pub Claims);

impl<S> axum::extract::FromRequestParts<S> for ClaimsExtractor
where
    S: Send + Sync,
{
    type Rejection = (StatusCode, &'static str);

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        let auth = parts
            .headers
            .get("Authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or((StatusCode::UNAUTHORIZED, "Missing token"))?;
        let claims = crate::auth::validate_jwt(auth)
            .map_err(|_| (StatusCode::UNAUTHORIZED, "Invalid token"))?;
        Ok(ClaimsExtractor(claims))
    }
}

// === Auth Middleware ===
async fn auth_middleware(mut req: Request<axum::body::Body>, next: Next) -> Response {
    let header_token = req
        .headers()
        .get("Authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.to_string());
    let query_token = req.uri().query().and_then(|q| {
        q.split('&').find_map(|pair| {
            let mut parts = pair.splitn(2, '=');
            match (parts.next(), parts.next()) {
                (Some("token"), Some(v)) if !v.is_empty() => Some(v.to_string()),
                _ => None,
            }
        })
    });
    let token = header_token.or(query_token);

    match token {
        Some(token) => match crate::auth::validate_jwt(&token) {
            Ok(claims) => {
                req.extensions_mut().insert(Arc::new(claims));
                next.run(req).await
            }
            Err(e) => (StatusCode::UNAUTHORIZED, e).into_response(),
        },
        None => (StatusCode::UNAUTHORIZED, "Missing token".to_string()).into_response(),
    }
}

/// 全局 request_id：每个 HTTP 请求生成一个 trace id，回传 `X-Request-Id` 响应头，
/// 并打一行结构化日志。配合 `run_events` 已带的 run_id/message_id，
/// 即可把一次 Web 请求 join 到其产生的消息与 run 日志（评审 #10 trace 的务实版）。
async fn request_id_middleware(req: Request<axum::body::Body>, next: Next) -> Response {
    let request_id = crate::db::id();
    let method = req.method().clone();
    // The raw path can contain a bearer invitation. Never log it, even on errors.
    let path = req
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_default();
    let mut res = next.run(req).await;
    let header = axum::http::HeaderValue::from_str(&request_id)
        .unwrap_or_else(|_| axum::http::HeaderValue::from_static("-"));
    res.headers_mut().insert("X-Request-Id", header);
    eprintln!(
        "[http] rid={request_id} {method} {path} -> {}",
        res.status().as_u16()
    );
    res
}

// === Auth Routes ===

#[derive(Deserialize)]
struct LoginInput {
    username: String,
    password: String,
}

#[derive(Debug, Serialize)]
struct AuthResponse {
    token: String,
    user_id: String,
    username: String,
    #[serde(rename = "isAdmin")]
    is_admin: bool,
}

fn map_acl_err(e: String) -> (StatusCode, String) {
    if e.contains("无权") || e.contains("管理员") {
        (StatusCode::FORBIDDEN, e)
    } else {
        (StatusCode::INTERNAL_SERVER_ERROR, e)
    }
}

// Check the current database role on every request, including sessions issued before a demotion.
fn admin_connection(
    state: &AppState,
    claims: &Claims,
) -> Result<rusqlite::Connection, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    Ok(conn)
}

/// 插件内核未装载：显式 503，而不是悄悄回退到另一套实现。
fn kernel_unavailable(e: String) -> (StatusCode, String) {
    (StatusCode::SERVICE_UNAVAILABLE, e)
}

async fn setup_status_web(
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let required =
        web_setup::required(&conn).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok((
        [(axum::http::header::CACHE_CONTROL, "no-store")],
        Json(json!({ "required": required })),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetupRequest {
    code: String,
    password: String,
}

async fn setup_admin_web(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<SetupRequest>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<serde_json::Value>, (StatusCode, &'static str)> {
    use web_setup::ClaimError;
    // Avoid reflecting user-supplied fields through JSON parse errors.
    let Json(request) = payload.map_err(|_| (StatusCode::BAD_REQUEST, "管理员设置请求无效。"))?;
    tokio::task::spawn_blocking(move || {
        web_setup::claim(&state.db_path, &request.code, &request.password)
    })
    .await
    .unwrap_or(Err(ClaimError::Unavailable))
    .map_err(|error| match error {
        ClaimError::AlreadySet => (StatusCode::CONFLICT, "管理员设置已关闭。"),
        ClaimError::InvalidCode => (StatusCode::FORBIDDEN, "设置码无效或已更换。"),
        ClaimError::WeakPassword => (
            StatusCode::BAD_REQUEST,
            "管理员密码至少需要 16 字节且不能全为空白。",
        ),
        ClaimError::Unavailable => (StatusCode::INTERNAL_SERVER_ERROR, "无法保存管理员设置。"),
    })?;
    Ok(Json(json!({ "required": false })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InvitedRegistration {
    username: String,
    password: String,
    invite_token: Option<String>,
}

async fn register(
    State(state): State<Arc<AppState>>,
    Json(input): Json<InvitedRegistration>,
) -> Result<Json<AuthResponse>, (StatusCode, String)> {
    let code = input.invite_token.unwrap_or_default();
    if code.trim().is_empty() {
        return Err((StatusCode::FORBIDDEN, "请使用有效邀请注册。".into()));
    }
    let username = input.username.trim().to_owned();
    if username.is_empty() || input.password.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "username and password required".into(),
        ));
    }
    let path = state.db_path.clone();
    let registration = tokio::task::spawn_blocking(move || {
        let conn = open_db(&path).map_err(|_| invites::Failure::Storage)?;
        invites::register(&conn, code.trim(), &input.username, &input.password)
    })
    .await
    .unwrap_or(Err(invites::Failure::Storage))
    .map_err(|err| match err {
        invites::Failure::Forbidden => (StatusCode::FORBIDDEN, "请使用有效邀请注册。".to_string()),
        invites::Failure::Conflict => (StatusCode::CONFLICT, "用户名已被占用。".to_string()),
        invites::Failure::Storage => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "无法完成受邀注册。".to_string(),
        ),
    })?;
    web_emit(
        &state.tx,
        &registration.group_id,
        "member_updated",
        None,
        None,
        None,
        None,
    );
    Ok(Json(AuthResponse {
        token: registration.jwt,
        user_id: registration.user_id,
        username,
        is_admin: false,
    }))
}

async fn login(
    State(state): State<Arc<AppState>>,
    Json(input): Json<LoginInput>,
) -> Result<Json<AuthResponse>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let (uid, hash): (String, String) = conn
        .query_row(
            "SELECT id, password_hash FROM users WHERE username=?1",
            params![input.username],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| {
            logger::warn(
                &conn,
                "auth",
                &format!("failed login attempt for user: {}", input.username),
                None,
            );
            (StatusCode::UNAUTHORIZED, "bad credentials".into())
        })?;

    if !crate::auth::verify_password(&input.password, &hash)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
    {
        logger::warn(
            &conn,
            "auth",
            &format!("wrong password for user: {}", input.username),
            None,
        );
        return Err((StatusCode::UNAUTHORIZED, "bad credentials".into()));
    }

    let token = crate::auth::create_jwt(&uid, &input.username)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let is_admin = is_admin_user(&conn, &uid).unwrap_or(false);
    logger::info(
        &conn,
        "auth",
        &format!("user logged in: {}", input.username),
        None,
    );
    Ok(Json(AuthResponse {
        token,
        user_id: uid,
        username: input.username,
        is_admin,
    }))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct VerifyResponse {
    sub: String,
    username: String,
    is_admin: bool,
}

async fn verify(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<VerifyResponse>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let is_admin = is_admin_user(&conn, &claims.sub).map_err(map_acl_err)?;
    Ok(Json(VerifyResponse {
        sub: claims.sub,
        username: claims.username,
        is_admin,
    }))
}

// === Group Routes ===

async fn list_groups(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<Vec<Group>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    get_groups_for_user(&conn, &claims.sub)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn get_group(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<GroupState>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    // Entering a group clears unread for this user.
    let _ = mark_group_read(&conn, &claims.sub, &group_id);
    group_state(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::NOT_FOUND, e))
}

async fn mark_group_read_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    mark_group_read(&conn, &claims.sub, &group_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({ "ok": true, "groupId": group_id })))
}

async fn list_group_members_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<Member>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    get_members(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn list_presence_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let conn = message_connection(&state)?;
    Ok(Json(json!({
        "onlineUserIds": audience::online(&conn, &claims.sub, state.presence.online_user_ids()),
    })))
}

/// HTTP presence for clients that cannot hold `/ws` (WorkPet via Connecter).
/// Marks `claims.sub` online for 90s; poll `GET /api/presence` or repeat this call.
const HTTP_PRESENCE_TTL_MS: i64 = 90_000;

async fn heartbeat_presence_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if claims.sub.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "missing user".into()));
    }
    let conn = message_connection(&state)?;
    let first = state.presence.touch_http(&claims.sub, HTTP_PRESENCE_TTL_MS);
    if first {
        emit_presence(&state.tx, &claims.sub, true);
    }
    Ok(Json(json!({
        "ok": true,
        "ttlMs": HTTP_PRESENCE_TTL_MS,
        "onlineUserIds": audience::online(&conn, &claims.sub, state.presence.online_user_ids()),
    })))
}

async fn create_group_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(input): Json<crate::models::CreateGroupInput>,
) -> Result<Json<GroupState>, (StatusCode, String)> {
    use crate::groups::project::{create, CreateError};
    let mut conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let created = create(&mut conn, input, Some(&claims.sub)).map_err(|err| match err {
        CreateError::Denied(e) => map_acl_err(e),
        CreateError::Invalid(e) => (StatusCode::BAD_REQUEST, e),
        CreateError::Storage(e) => (StatusCode::INTERNAL_SERVER_ERROR, e),
    })?;
    logger::info(
        &conn,
        "group",
        &format!(
            "group created: {} (id: {})",
            created.group.name, created.group.id
        ),
        None,
    );
    Ok(Json(created))
}

// === Message Routes ===

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendMessageInput {
    group_id: String,
    sender_member_id: String,
    content: String,
    mention_member_ids: Vec<String>,
}

fn dispatch_error(err: SendError) -> (StatusCode, String) {
    match err {
        SendError::Invalid(e) => (StatusCode::BAD_REQUEST, e),
        SendError::Denied(e) => (StatusCode::FORBIDDEN, e),
        SendError::Missing(e) => (StatusCode::NOT_FOUND, e),
        SendError::Storage(e) => (StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

fn message_connection(state: &AppState) -> Result<rusqlite::Connection, (StatusCode, String)> {
    open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn list_agent_git_actions_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group): Path<String>,
) -> Result<Json<git_actions::View>, (StatusCode, String)> {
    git_actions::list(&message_connection(&state)?, &group, Some(&claims.sub))
        .map(Json)
        .map_err(dispatch_error)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentGitDecision {
    decision: String,
}

async fn decide_agent_git_action_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group, id)): Path<(String, String)>,
    Json(input): Json<AgentGitDecision>,
) -> Result<Json<git_actions::View>, (StatusCode, String)> {
    let view = git_actions::decide(
        &mut message_connection(&state)?,
        &group,
        Some(&claims.sub),
        &id,
        &input.decision,
    )
    .map_err(dispatch_error)?;
    scheduler::emit(
        &state.sched,
        crate::models::ChatEvent::bare("refresh", &group),
    );
    scheduler::schedule_group(state.sched.clone(), group);
    Ok(Json(view))
}

async fn list_waiting_requests_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group): Path<String>,
) -> Result<Json<Vec<waiting::Waiting>>, (StatusCode, String)> {
    waiting::list(&message_connection(&state)?, &group, Some(&claims.sub))
        .map(Json)
        .map_err(dispatch_error)
}

async fn save_waiting_request_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group): Path<String>,
    Json(input): Json<waiting::Input>,
) -> Result<Json<waiting::Waiting>, (StatusCode, String)> {
    waiting::save(
        &mut message_connection(&state)?,
        &group,
        Some(&claims.sub),
        input,
    )
    .map(Json)
    .map_err(dispatch_error)
}

async fn remove_waiting_request_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group, id)): Path<(String, String)>,
) -> Result<Json<()>, (StatusCode, String)> {
    waiting::remove(
        &mut message_connection(&state)?,
        &group,
        Some(&claims.sub),
        &id,
    )
    .map(Json)
    .map_err(dispatch_error)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SendWaitingInput {
    version_id: String,
}

async fn send_waiting_request_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group, id)): Path<(String, String)>,
    Json(input): Json<SendWaitingInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let mut conn = message_connection(&state)?;
    let sent = waiting::send(&mut conn, &group, Some(&claims.sub), &id, &input.version_id)
        .map_err(dispatch_error)?;
    Ok(emit_dispatch_web(&state, &conn, sent))
}

async fn send_message_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(input): Json<SendMessageInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let mut conn = message_connection(&state)?;
    let sent = crate::groups::dispatch::send(
        &mut conn,
        &input.group_id,
        &input.sender_member_id,
        input.content,
        &input.mention_member_ids,
        Some(&claims.sub),
    )
    .map_err(dispatch_error)?;
    Ok(emit_dispatch_web(&state, &conn, sent))
}

fn emit_dispatch_web(
    state: &AppState,
    conn: &rusqlite::Connection,
    sent: Dispatch,
) -> Json<serde_json::Value> {
    let msg = sent.result.message;
    let run_ids = sent.result.run_ids;
    if sent.slash_reply_id.is_some() {
        logger::info(conn, "slash", "slash command handled", None);
    }
    logger::info(
        conn,
        "message",
        &format!(
            "message sent to group {}: {} chars, {} agents triggered",
            msg.group_id,
            msg.content.len(),
            run_ids.len()
        ),
        None,
    );

    for message_id in std::iter::once(&msg.id).chain(sent.slash_reply_id.as_ref()) {
        web_emit(
            &state.tx,
            &msg.group_id,
            "message_created",
            Some(message_id),
            None,
            Some("completed"),
            None,
        );
    }
    if !run_ids.is_empty() {
        scheduler::schedule_group(state.sched.clone(), msg.group_id.clone());
    }

    Json(json!({
        "message": msg,
        "runIds": run_ids,
        "drainActive": sent.drain_active,
    }))
}

// === WebSocket ===

async fn ws_handler(
    ws: WebSocketUpgrade,
    axum::Extension(claims): axum::Extension<Arc<Claims>>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state, claims))
}

fn emit_presence(tx: &broadcast::Sender<String>, user_id: &str, online: bool) {
    let payload = json!({
        "kind": "presence",
        "userId": user_id,
        "online": online,
        "ts": now(),
    });
    let _ = tx.send(payload.to_string());
}

async fn handle_socket(mut socket: WebSocket, state: Arc<AppState>, claims: Arc<Claims>) {
    let Ok(conn) = open_db(&state.db_path) else {
        return;
    };
    let expired = || chrono::Utc::now().timestamp() as usize >= claims.exp;
    if expired() {
        return;
    }
    let uid = &claims.sub;
    let mut rx = state.tx.subscribe();
    if state.presence.connect(uid) {
        emit_presence(&state.tx, uid, true);
    }
    let snap = json!({
        "kind": "presence_snapshot",
        "onlineUserIds": audience::online(&conn, uid, state.presence.online_user_ids()),
        "ts": now(),
    });
    let _ = socket.send(WsMessage::Text(snap.to_string().into())).await;
    // Keep proxies from idle-closing the socket; browsers deliver Text frames to JS.
    let mut beat = tokio::time::interval(std::time::Duration::from_secs(25));
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = beat.tick() => {
                if expired() {break;}
                let payload = json!({
                    "kind": "heartbeat",
                    "ts": now(),
                });
                if socket
                    .send(WsMessage::Text(payload.to_string().into()))
                    .await
                    .is_err()
                {
                    break;
                }
            }
            msg = rx.recv() => {
                match msg {
                    Ok(text) => {
                        if expired() {break;}
                        if !audience::visible(&conn, uid, &text) {continue;}
                        if socket.send(WsMessage::Text(text.into())).await.is_err() { break; }
                    }
                    // Client fell behind: drop lagged messages but keep the socket alive.
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let hint = json!({ "kind": "ws_reconnected", "ts": now() });
                        if socket
                            .send(WsMessage::Text(hint.to_string().into()))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            ws_msg = socket.recv() => {
                match ws_msg {
                    Some(Ok(WsMessage::Close(_))) | None => break,
                    Some(Ok(WsMessage::Ping(payload))) => {
                        if socket.send(WsMessage::Pong(payload)).await.is_err() { break; }
                    }
                    Some(Ok(WsMessage::Text(text))) if text.contains("heartbeat") => {
                        // Client heartbeat / ignore; optional ack keeps NAT mappings warm.
                        let ack = json!({ "kind": "heartbeat", "ts": now() });
                        if socket
                            .send(WsMessage::Text(ack.to_string().into()))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    if state.presence.disconnect(uid) {
        emit_presence(&state.tx, uid, false);
    }
}

// === Members CRUD ===

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddMemberInputWeb {
    group_id: String,
    kind: String,
    display_name: String,
    role_description: String,
    avatar_color: Option<String>,
    adapter: Option<String>,
    executable_path: Option<String>,
    connecter_base_url: Option<String>,
    connecter_env: Option<String>,
    connecter_group_ref: Option<String>,
    connecter_target_subject_id: Option<String>,
    connecter_bearer: Option<String>,
    chatbot_provider: Option<String>,
    api_key: Option<String>,
    /// 自定义 OpenAI-compatible base URL（provider=custom）
    api_url: Option<String>,
    model: Option<String>,
    login_username: Option<String>,
    login_password: Option<String>,
    existing_auth_user_id: Option<String>,
    /// kind=user：创建待接受邀请占位成员和一次性链接
    invite: Option<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MemberWithInvite {
    #[serde(flatten)]
    member: Member,
    #[serde(skip_serializing_if = "Option::is_none")]
    invite_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    invite_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    invite_expires_at: Option<i64>,
}

async fn list_joinable_users_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<Json<Vec<crate::models::JoinableUser>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    let group_id = q
        .get("groupId")
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "缺少 groupId".into()))?;
    db_get_group(&conn, group_id).map_err(|e| (StatusCode::NOT_FOUND, e))?;
    crate::db::list_joinable_users(&conn, group_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn add_member_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Json(input): Json<AddMemberInputWeb>,
) -> Result<Json<MemberWithInvite>, (StatusCode, String)> {
    if group_id != input.group_id
        || !matches!(input.kind.as_str(), "user" | "agent" | "chatbot")
        || input.display_name.trim().is_empty()
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "invalid member kind or name".into(),
        ));
    }
    let invite_mode = input.invite.unwrap_or(false);
    if invite_mode && input.kind != "user" {
        return Err((StatusCode::BAD_REQUEST, "仅用户成员支持邀请链接".into()));
    }
    let requested_adapter = input.adapter.as_deref().unwrap_or("mock");
    let connecter_profile = if input.kind == "agent"
        && crate::agents::adapters::connecter_remote::is_connecter_remote(requested_adapter)
    {
        Some(
            crate::agents::adapters::connecter_remote::validate_profile_input(
                input.connecter_base_url.as_deref(),
                input.connecter_bearer.as_deref(),
                input.connecter_group_ref.as_deref(),
                input.connecter_target_subject_id.as_deref(),
                input.connecter_env.as_deref(),
            )
            .map_err(|e| (StatusCode::BAD_REQUEST, e))?,
        )
    } else {
        None
    };
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    let group = db_get_group(&conn, &input.group_id).map_err(|e| (StatusCode::NOT_FOUND, e))?;
    if input.kind == "chatbot" && group.group_kind != "chat" {
        let exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM members WHERE group_id=?1 AND kind='chatbot' AND is_active=1",
                params![input.group_id],
                |r| r.get(0),
            )
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if exists > 0 {
            return Err((
                StatusCode::CONFLICT,
                "项目群只能添加一个聊天机器人；聊天群可添加多个。".into(),
            ));
        }
    }
    let member_id = id();
    let created_at = now();
    let color = input
        .avatar_color
        .unwrap_or_else(|| match input.kind.as_str() {
            "agent" => "#17a673".into(),
            "chatbot" => "#0ea5a0".into(),
            _ => "#5167f6".into(),
        });
    // Finish the complete human invitation or association in one short write
    // before any asynchronous adapter work. No failed issuance leaves a slot.
    let invite = {
        let tx =
            rusqlite::Transaction::new_unchecked(&conn, rusqlite::TransactionBehavior::Immediate)
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        require_admin(&tx, &claims.sub).map_err(map_acl_err)?;
        crate::groups::guide_access::require_mutable(&tx, &input.group_id)
            .map_err(member_change_error)?;
        let mut auth_user_id: Option<String> = None;
        if input.kind == "user" && !invite_mode {
            auth_user_id = Some(
                crate::db::resolve_user_member_auth_id(
                    &tx,
                    &input.group_id,
                    input.existing_auth_user_id.as_deref(),
                    input.login_username.as_deref(),
                    input.login_password.as_deref(),
                )
                .map_err(|e| {
                    let status = if e.contains("已被占用") || e.contains("已是本群") {
                        StatusCode::CONFLICT
                    } else if e.contains("不存在") {
                        StatusCode::NOT_FOUND
                    } else {
                        StatusCode::BAD_REQUEST
                    };
                    (status, e)
                })?,
            );
        }
        tx.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,
                                 is_active,created_at,auth_user_id)
             VALUES(?1,?2,?3,?4,?5,?6,1,?7,?8)",
            params![
                member_id,
                input.group_id,
                input.kind,
                input.display_name.trim(),
                color,
                input.role_description.trim(),
                created_at,
                auth_user_id
            ],
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let invite = if invite_mode {
            Some(
                crate::db::create_group_invite(&tx, &input.group_id, &member_id, Some(&claims.sub))
                    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
            )
        } else {
            None
        };
        tx.commit()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        invite
    };
    if input.kind == "agent" {
        let adapter = input.adapter.unwrap_or_else(|| "mock".into());
        if !crate::agents::adapters::connecter_remote::is_connecter_remote(&adapter) {
            crate::adapters::manifest::resolve_adapter(&adapter)
                .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
        }
        let default_ws = if group.workspace_path.trim().is_empty() {
            None
        } else {
            WorkspaceUpdate::Member { member: &member_id }
                .sync(&group, &state.db_path)
                .await;
            Some(
                crate::memory::default_agent_workspace(
                    std::path::Path::new(&group.workspace_path),
                    &member_id,
                )
                .to_string_lossy()
                .into_owned(),
            )
        };
        let model = input
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        conn.execute(
             "INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at,workspace_path,warm_status,model) VALUES(?1,?2,?3,'unknown',?4,?5,'cold',?6)",
             params![
                 member_id,
                 adapter,
                 input.executable_path.filter(|p| !p.trim().is_empty()),
                 created_at,
                 default_ws,
                 model
             ],
         )
         .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if let Some(profile) = connecter_profile {
            crate::db::insert_connecter_provider_profile(
                &conn,
                &crate::db::ConnecterProviderProfile {
                    member_id: member_id.clone(),
                    base_url: profile.base_url,
                    bearer_token: profile.bearer_token,
                    group_ref: profile.group_ref,
                    target_subject_id: profile.target_subject_id,
                    env: profile.env,
                },
            )
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
        }
    } else if input.kind == "chatbot" {
        let provider = input.chatbot_provider.as_deref().unwrap_or("opencode-go");
        let adapter = crate::adapters::chatbot::normalize_adapter(provider)
            .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
        let api_key = input
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "聊天机器人必须填写 API Key".into()))?;
        let model = input
            .model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("deepseek-chat");
        let api_url = input
            .api_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        crate::adapters::chatbot::validate_api_url(api_url.as_deref())
            .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
        conn.execute(
             "INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at,api_key,warm_status,model,api_url) VALUES(?1,?2,NULL,'ready',?3,?4,'cold',?5,?6)",
             params![member_id, adapter, created_at, crate::db::encrypt_secret(api_key).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?, model, api_url],
         )
         .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    let member = crate::db::get_member(&conn, &member_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let invite_url = invite.as_ref().map(|inv| format!("/invite/{}", inv.token));
    let invite_expires_at = invite.as_ref().map(|inv| inv.expires_at);
    let invite_token = invite.map(|inv| inv.token);
    logger::info(
        &conn,
        "member",
        &format!(
            "member added: {} ({}) in group {}",
            input.display_name, input.kind, input.group_id
        ),
        None,
    );
    web_emit(
        &state.tx,
        &input.group_id,
        "member_added",
        None,
        None,
        None,
        None,
    );
    Ok(Json(MemberWithInvite {
        member,
        invite_token,
        invite_url,
        invite_expires_at,
    }))
}

fn member_change_error(e: String) -> (StatusCode, String) {
    let status = if e.contains("群主") || e.contains("平台锁定") || e.contains("系统维护")
    {
        StatusCode::FORBIDDEN
    } else if e.contains("找不到") {
        StatusCode::NOT_FOUND
    } else if e.contains("项目群") || e.contains("默认响应者") {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    (status, e)
}

async fn remove_member_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group_id, member_id)): Path<(String, String)>,
) -> Result<Json<()>, (StatusCode, String)> {
    let mut conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    crate::groups::admin::deactivate(&tx, &group_id, &member_id).map_err(member_change_error)?;
    tx.commit()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    logger::warn(
        &conn,
        "member",
        &format!("member {} removed from group {}", member_id, group_id),
        None,
    );
    web_emit(
        &state.tx,
        &group_id,
        "member_removed",
        None,
        None,
        None,
        None,
    );
    Ok(Json(()))
}

async fn purge_member_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group_id, member_id)): Path<(String, String)>,
) -> Result<Json<()>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    crate::db::hard_delete_member(&conn, &group_id, &member_id).map_err(member_change_error)?;
    logger::warn(
        &conn,
        "member",
        &format!("member {} purged from group {}", member_id, group_id),
        None,
    );
    web_emit(
        &state.tx,
        &group_id,
        "member_removed",
        None,
        None,
        None,
        None,
    );
    Ok(Json(()))
}

async fn revoke_invite_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group, member)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    invites::revoke(&conn, &claims.sub, &group, &member).map_err(|err| match err {
        invites::Failure::Forbidden => (StatusCode::FORBIDDEN, "需要管理员权限。".to_string()),
        invites::Failure::Conflict => (StatusCode::CONFLICT, "没有可撤销的邀请。".to_string()),
        invites::Failure::Storage => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "无法撤销邀请。".to_string(),
        ),
    })?;
    web_emit(&state.tx, &group, "member_removed", None, None, None, None);
    Ok(Json(json!({"revoked":true})))
}

async fn preview_invite_web(
    State(state): State<Arc<AppState>>,
    Path(token): Path<String>,
) -> Result<Json<crate::db::InvitePreview>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    crate::db::preview_invite(&conn, &token)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn accept_invite_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(token): Path<String>,
) -> Result<Json<Member>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let member = crate::db::accept_invite(&conn, &token, &claims.sub).map_err(|e| {
        let status = if e.contains("已是本群") {
            StatusCode::CONFLICT
        } else if e.contains("过期")
            || e.contains("无效")
            || e.contains("已使用")
            || e.contains("已移除")
        {
            StatusCode::GONE
        } else {
            StatusCode::BAD_REQUEST
        };
        (status, e)
    })?;
    web_emit(
        &state.tx,
        &member.group_id,
        "member_updated",
        None,
        None,
        None,
        None,
    );
    Ok(Json(member))
}

async fn set_admin_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Result<Json<GroupState>, (StatusCode, String)> {
    let member_id = body
        .get("memberId")
        .or_else(|| body.get("member_id"))
        .and_then(|v| v.as_str());
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    crate::groups::admin::set(&conn, &group_id, member_id).map_err(member_change_error)?;
    group_state(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArchiveBody {
    archived: bool,
}

async fn put_group_archive_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Json(body): Json<ArchiveBody>,
) -> Result<Json<crate::models::Group>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    crate::db::set_group_archived(&conn, &group_id, body.archived)
        .map(Json)
        .map_err(|e| (StatusCode::NOT_FOUND, e))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemberModelBody {
    model: Option<String>,
}

async fn put_member_model_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(member_id): Path<String>,
    Json(body): Json<MemberModelBody>,
) -> Result<Json<Member>, (StatusCode, String)> {
    let conn = admin_connection(&state, &claims)?;
    crate::db::assert_member_mutable(&conn, &member_id).map_err(map_acl_err)?;
    crate::db::set_member_model(&conn, &member_id, body.model.as_deref())
        .map_err(|e| (StatusCode::NOT_FOUND, e))?;
    conn.query_row(
        &format!("{} WHERE m.id=?1", crate::db::MEMBER_SELECT),
        params![member_id],
        member_from_row,
    )
    .map(Json)
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MemberWorkspaceBody {
    workspace_path: String,
}

async fn put_member_workspace_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(member_id): Path<String>,
    Json(body): Json<MemberWorkspaceBody>,
) -> Result<Json<Member>, (StatusCode, String)> {
    let conn = admin_connection(&state, &claims)?;
    crate::db::assert_member_mutable(&conn, &member_id).map_err(map_acl_err)?;
    let member = conn
        .query_row(
            &format!("{} WHERE m.id=?1", crate::db::MEMBER_SELECT),
            params![member_id],
            member_from_row,
        )
        .map_err(|_| (StatusCode::NOT_FOUND, "member not found".into()))?;
    if member.kind != "agent" {
        return Err((StatusCode::BAD_REQUEST, "仅 Agent 可设置工作区".into()));
    }
    let group = db_get_group(&conn, &member.group_id).map_err(|e| (StatusCode::NOT_FOUND, e))?;
    let root = std::path::Path::new(&group.workspace_path);
    let resolved = if body.workspace_path.trim().is_empty() {
        crate::memory::default_agent_workspace(root, &member_id)
    } else {
        root.join(body.workspace_path.trim())
    };
    RunnerWorkspace::open(&group.id, root, resolved.to_str(), &state.db_path)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    crate::db::set_member_workspace(&conn, &member_id, resolved.to_string_lossy().as_ref())
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let member = conn
        .query_row(
            "SELECT m.id,m.group_id,m.kind,m.display_name,m.avatar_color,m.role_description,m.is_active,p.adapter,p.executable_path,p.runtime_status,COALESCE(m.tags,''),m.created_at,p.workspace_path,p.api_key,COALESCE(p.keep_alive,0),p.warm_status,p.model,m.auth_user_id FROM members m LEFT JOIN agent_profiles p ON p.member_id=m.id WHERE m.id=?1",
            params![member_id],
            member_from_row,
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(member))
}

// === Messages (history pages) ===

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListMessagesQuery {
    before_created_at: Option<i64>,
    before_id: Option<String>,
    limit: Option<i64>,
}

async fn list_messages_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<ListMessagesQuery>,
) -> Result<Json<crate::models::MessagePage>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    let _ = db_get_group(&conn, &group_id).map_err(|e| (StatusCode::NOT_FOUND, e))?;
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let (before_created_at, before_id) = match (q.before_created_at, q.before_id.as_deref()) {
        (Some(ts), Some(id)) if !id.is_empty() => (ts, id.to_string()),
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                "beforeCreatedAt and beforeId are required for older pages".into(),
            ));
        }
    };
    let messages = get_messages_before(&conn, &group_id, before_created_at, &before_id, limit)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let has_more = messages.len() as i64 >= limit;
    Ok(Json(crate::models::MessagePage {
        messages: crate::db::project_messages_for_client(&conn, messages)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        has_more,
    }))
}

async fn get_message_channel_part_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group_id, message_id, channel)): Path<(String, String, String)>,
) -> Result<Json<crate::models::MessageChannelPart>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    let text = crate::db::get_message_channel_text(&conn, &group_id, &message_id, &channel)
        .map_err(|e| (StatusCode::NOT_FOUND, e))?;
    Ok(Json(crate::models::MessageChannelPart {
        message_id,
        channel: crate::message_content::normalize_channel(&channel),
        text,
    }))
}

// === Runs ===

fn queue_error(error: queue_access::Error) -> (StatusCode, String) {
    use queue_access::Error;
    match error {
        Error::Forbidden(e) => (StatusCode::FORBIDDEN, e),
        Error::Invalid(e) => (StatusCode::BAD_REQUEST, e),
        Error::Missing(e) => (StatusCode::NOT_FOUND, e),
        Error::Storage(e) => (StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn queue_action_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Json(input): Json<QueueAction>,
) -> Result<Json<Option<String>>, (StatusCode, String)> {
    if group_id != input.group_id {
        return Err((
            StatusCode::BAD_REQUEST,
            "队列请求的群组与路径不一致。".into(),
        ));
    }
    let mut conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let result = queue_access::act(&mut conn, Some(&claims.sub), &input).map_err(queue_error)?;
    queue_access::after_action(state.sched.clone(), input);
    Ok(Json(result))
}

async fn list_runs_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<TaskRun>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    get_runs(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

fn require_run_access(
    conn: &rusqlite::Connection,
    user: &str,
    run_id: &str,
) -> Result<(), (StatusCode, String)> {
    let group_id: String = conn
        .query_row(
            "SELECT group_id FROM task_runs WHERE id=?1",
            [run_id],
            |r| r.get(0),
        )
        .map_err(|_| (StatusCode::NOT_FOUND, "run not found".to_string()))?;
    require_group_access(conn, user, &group_id).map_err(map_acl_err)
}

async fn cancel_run_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(run_id): Path<String>,
) -> Result<Json<()>, (StatusCode, String)> {
    let mut conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let Some(info) =
        queue_access::cancel(&mut conn, Some(&claims.sub), &run_id).map_err(queue_error)?
    else {
        return Ok(Json(()));
    };
    let remote_cancel = crate::db::get_connecter_cancel_target(&conn, &run_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let live_worker = {
        let tokens = state
            .sched
            .cancellations
            .lock()
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "取消锁不可用".into()))?;
        if let Some(token) = tokens.get(&run_id) {
            token.store(true, std::sync::atomic::Ordering::SeqCst);
            true
        } else {
            false
        }
    };
    logger::warn(&conn, "run", &format!("run {} cancelled", run_id), None);
    drop(conn);
    if !live_worker {
        if let Some((profile, dispatch_id)) = remote_cancel {
            let _ =
                crate::agents::adapters::connecter_remote::cancel_dispatch(&profile, &dispatch_id)
                    .await;
        }
    }
    web_emit(
        &state.tx,
        &info.group_id,
        "run_status",
        None,
        Some(&run_id),
        Some("cancelled"),
        None,
    );
    scheduler::schedule_group(state.sched.clone(), info.group_id);
    Ok(Json(()))
}

async fn retry_run_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(run_id): Path<String>,
) -> Result<Json<String>, (StatusCode, String)> {
    let mut conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let Some((new_id, group_id)) =
        queue_access::retry(&mut conn, Some(&claims.sub), &run_id).map_err(queue_error)?
    else {
        return Err((StatusCode::NOT_FOUND, "run not found".into()));
    };
    logger::info(
        &conn,
        "run",
        &format!("run {} retried as {}", run_id, new_id),
        None,
    );
    queue_access::refresh(state.sched.clone(), group_id);
    Ok(Json(new_id))
}

#[derive(serde::Deserialize)]
struct SetRunReviewBody {
    decision: String,
}

async fn set_run_review_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(run_id): Path<String>,
    Json(body): Json<SetRunReviewBody>,
) -> Result<Json<(String, String)>, (StatusCode, String)> {
    let review = match body.decision.as_str() {
        "approved" | "rejected" => body.decision,
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                "decision 仅支持 approved / rejected".into(),
            ))
        }
    };
    let status = if review == "approved" {
        "completed"
    } else {
        "changes_requested"
    };
    let mut conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let (group_id, current_status): (String, String) = conn
        .query_row(
            "SELECT group_id,status FROM task_runs WHERE id=?1",
            params![run_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|e| (StatusCode::NOT_FOUND, format!("run not found: {e}")))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    if current_status != "awaiting_review" {
        return Err((
            StatusCode::CONFLICT,
            format!("run {} 不在待审批状态", run_id),
        ));
    }
    if !queue_access::human_review(&mut conn, &claims.sub, &run_id, &review).map_err(queue_error)? {
        return Err((
            StatusCode::CONFLICT,
            "该任务不在待审批状态（可能已被处理）".into(),
        ));
    }
    scheduler::schedule_group(state.sched.clone(), group_id.clone());
    web_emit(
        &state.tx,
        &group_id,
        "run_status",
        None,
        Some(&run_id),
        Some(status),
        None,
    );
    logger::info(
        &conn,
        "run",
        &format!("run {} human review: {}", run_id, review),
        None,
    );
    Ok(Json((review.to_string(), status.to_string())))
}

#[derive(serde::Deserialize)]
struct VoteMessageBody {
    member_id: String,
    vote: Option<String>,
}

#[derive(serde::Deserialize)]
struct FeedbackQuery {
    member_id: String,
}

fn to_feedback(res: (i64, i64, Option<String>)) -> crate::models::MessageFeedback {
    crate::models::MessageFeedback {
        up: res.0,
        down: res.1,
        my_vote: res.2,
    }
}

// A vote is always personal. Group-wide read access (including platform
// administrators) is insufficient to read or change another member's vote.
fn require_feedback_member(
    tx: &rusqlite::Transaction<'_>,
    claims: &Claims,
    message_id: &str,
    member_id: &str,
) -> Result<(), (StatusCode, String)> {
    use rusqlite::OptionalExtension;
    let group_id = tx
        .query_row(
            "SELECT msg.group_id FROM messages msg
             JOIN members m ON m.group_id=msg.group_id
             JOIN users u ON u.id=m.auth_user_id
             WHERE msg.id=?1 AND m.id=?2 AND u.id=?3
               AND m.kind='user' AND m.is_active=1 AND COALESCE(m.roster_hidden,0)=0",
            params![message_id, member_id, claims.sub],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| {
            (
                StatusCode::FORBIDDEN,
                "请以本人在该群的成员身份查看或提交反馈。".to_string(),
            )
        })?;
    crate::groups::guide_access::require_visible(tx, &group_id)
        .map_err(|e| (StatusCode::FORBIDDEN, e))
}

async fn vote_message_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(message_id): Path<String>,
    Json(body): Json<VoteMessageBody>,
) -> Result<Json<crate::models::MessageFeedback>, (StatusCode, String)> {
    let mut conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    require_feedback_member(&tx, &claims, &message_id, &body.member_id)?;
    let vote = body.vote.as_deref();
    if let Some(v) = vote {
        if v != "up" && v != "down" {
            return Err((StatusCode::BAD_REQUEST, "vote 仅支持 up / down / 空".into()));
        }
    }
    let res = crate::db::vote_message(&tx, &message_id, &body.member_id, vote)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    tx.commit()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(to_feedback(res)))
}

async fn get_message_feedback_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(message_id): Path<String>,
    axum::extract::Query(query): axum::extract::Query<FeedbackQuery>,
) -> Result<Json<crate::models::MessageFeedback>, (StatusCode, String)> {
    let mut conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let tx = conn
        .transaction()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    require_feedback_member(&tx, &claims, &message_id, &query.member_id)?;
    let res = crate::db::get_message_feedback(&tx, &message_id, &query.member_id)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    tx.commit()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(to_feedback(res)))
}

async fn get_run_delivery_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(run_id): Path<String>,
) -> Result<Json<crate::groups::delivery::Delivery>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    // Read authorization and the report from one consistent group snapshot.
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    require_run_access(&tx, &claims.sub, &run_id)?;
    crate::groups::delivery::get(&tx, &run_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn get_run_phases_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(run_id): Path<String>,
) -> Result<Json<Vec<crate::models::RunPhaseEntry>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_run_access(&conn, &claims.sub, &run_id)?;
    crate::db::list_run_phases(&conn, &run_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

// === Settings ===

async fn get_agent_models_web(
    ClaimsExtractor(_claims): ClaimsExtractor,
) -> Result<Json<crate::model_catalog::AgentModelsResponse>, (StatusCode, String)> {
    Ok(Json(crate::model_catalog::catalog_response()))
}

async fn list_cli_adapters_web(
    ClaimsExtractor(_claims): ClaimsExtractor,
) -> Result<Json<Vec<crate::adapters::manifest::AdapterCatalogItem>>, (StatusCode, String)> {
    let catalog = crate::plugins::require_adapter_catalog_service().map_err(kernel_unavailable)?;
    Ok(Json(catalog.list()))
}

async fn refresh_agent_models_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<crate::model_catalog::AgentModelsResponse>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    // The Web controller must not invoke a host CLI to refresh the catalog.
    Ok(Json(crate::model_catalog::catalog_response()))
}

async fn get_settings_web(
    State(state): State<Arc<AppState>>,
) -> Result<Json<RuntimeSettings>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    get_settings_from(&conn)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn update_settings_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(settings): Json<RuntimeSettings>,
) -> Result<Json<RuntimeSettings>, (StatusCode, String)> {
    let conn = admin_connection(&state, &claims)?;
    if settings.max_concurrent_runs < 1
        || settings.run_timeout_seconds < 30
        || settings.context_message_limit < 5
        || !(5..=40).contains(&settings.chat_context_message_limit)
        || !(0..=4).contains(&settings.max_delegation_depth)
    {
        return Err((StatusCode::BAD_REQUEST, "settings out of range".into()));
    }
    if !(1..=30).contains(&settings.heartbeat_focus_seconds)
        || !(1..=60).contains(&settings.heartbeat_background_seconds)
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "heartbeat settings out of range".into(),
        ));
    }
    for (key, value) in [
        ("max_concurrent_runs", settings.max_concurrent_runs),
        ("run_timeout_seconds", settings.run_timeout_seconds),
        ("context_message_limit", settings.context_message_limit),
        (
            "chat_context_message_limit",
            settings.chat_context_message_limit,
        ),
        ("max_delegation_depth", settings.max_delegation_depth),
        (
            "heartbeat_auto",
            if settings.heartbeat_auto { 1 } else { 0 },
        ),
        ("heartbeat_focus_seconds", settings.heartbeat_focus_seconds),
        (
            "heartbeat_background_seconds",
            settings.heartbeat_background_seconds,
        ),
    ] {
        conn.execute(
             "INSERT INTO app_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
             params![key, value.to_string()],
         )
         .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    get_settings_from(&conn)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn health_web() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "service": "ohmyworkpanel" }))
}

// === Agent Config（一键导入 / 导出 / 自检 / 安装）===

async fn agent_config_status_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<crate::agent_config::AgentEnvStatus>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    Ok(Json(crate::agent_config::status(&state.db_path)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentConfigExportBody {
    #[serde(default)]
    include_secrets: bool,
}

async fn agent_config_export_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(body): Json<AgentConfigExportBody>,
) -> Result<Json<crate::agent_config::AgentConfigBundle>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    let mut bundle = crate::agent_config::build_bundle(&state.db_path, body.include_secrets)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    bundle.exported_at = Some(crate::db::now());
    bundle.exported_by = Some(claims.username.clone());
    Ok(Json(bundle))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentConfigImportBody {
    bundle: crate::agent_config::AgentConfigBundle,
    #[serde(default)]
    auto_install: Option<bool>,
    #[serde(default)]
    overwrite: Option<bool>,
}

async fn agent_config_import_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(body): Json<AgentConfigImportBody>,
) -> Result<(StatusCode, Json<crate::agent_config::ImportReport>), (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    let mut report =
        crate::agent_config::import(&state.db_path, body.bundle, Some(false), body.overwrite).await;
    if body.auto_install != Some(false) {
        report
            .warnings
            .push("Web 配置已跳过自动安装，请由主机管理员配置 Runner 工具目录。".into());
    }
    let status = if report.ok {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    Ok((status, Json(report)))
}

async fn agent_config_install_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(cli): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    Ok(Json(json!({
        "cli": cli,
        "ok": false,
        "detail": "请由主机管理员在 Runner 工具目录安装 CLI。",
    })))
}

async fn metrics_latest_web(
    State(state): State<Arc<AppState>>,
) -> Result<Json<crate::metrics::Sample>, (StatusCode, String)> {
    crate::metrics::latest_or_from_db(&state.db_path)
        .map(Json)
        .ok_or((StatusCode::NOT_FOUND, "no metrics sample yet".into()))
}

async fn list_active_runs_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<TaskRun>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    let runs = get_runs(&conn, &group_id).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(
        runs.into_iter()
            .filter(|r| r.status == "queued" || r.status == "running")
            .collect(),
    ))
}

// === OCR ===

async fn ocr_image_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(input): Json<serde_json::Value>,
) -> Result<Json<String>, (StatusCode, String)> {
    admin_connection(&state, &claims)?;
    let path = input
        .get("imagePath")
        .or_else(|| input.get("image_path"))
        .and_then(|v| v.as_str())
        .ok_or((StatusCode::BAD_REQUEST, "missing imagePath".into()))?;
    crate::ocr::ocr_image(path)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn ocr_base64_web(
    Json(input): Json<serde_json::Value>,
) -> Result<Json<String>, (StatusCode, String)> {
    let data = input
        .get("base64Data")
        .or_else(|| input.get("base64_data"))
        .and_then(|v| v.as_str())
        .ok_or((StatusCode::BAD_REQUEST, "missing base64Data".into()))?;
    crate::ocr::ocr_image_base64(data)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

// === Preset Roles ===

async fn get_preset_roles_web(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<PresetRole>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    crate::groups::team::available(&conn, true)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

// === PM: Roadmap Items ===

async fn list_roadmap_items_web(
    State(state): State<Arc<AppState>>,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<RoadmapItem>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    get_roadmap_items(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn create_roadmap_item_web(
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreateRoadmapItemInput>,
) -> Result<Json<RoadmapItem>, (StatusCode, String)> {
    if input.title.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "title required".into()));
    }
    create_roadmap_item_db(
        &open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        &input,
    )
    .map(Json)
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn update_roadmap_item_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(input): Json<UpdateRoadmapItemInput>,
) -> Result<Json<RoadmapItem>, (StatusCode, String)> {
    update_roadmap_item_db(
        &open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        &id,
        &input,
    )
    .map(Json)
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn delete_roadmap_item_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<()>, (StatusCode, String)> {
    delete_roadmap_item_db(
        &open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        &id,
    )
    .map(|_| Json(()))
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

// === PM: Features ===

async fn list_features_web(
    State(state): State<Arc<AppState>>,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<Feature>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    get_features(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn create_feature_web(
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreateFeatureInput>,
) -> Result<Json<Feature>, (StatusCode, String)> {
    if input.title.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "title required".into()));
    }
    create_feature_db(
        &open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        &input,
    )
    .map(Json)
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn update_feature_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(input): Json<UpdateFeatureInput>,
) -> Result<Json<Feature>, (StatusCode, String)> {
    update_feature_db(
        &open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        &id,
        &input,
    )
    .map(Json)
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn delete_feature_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<()>, (StatusCode, String)> {
    delete_feature_db(
        &open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        &id,
    )
    .map(|_| Json(()))
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

// === PM: Feature Tasks ===

async fn list_feature_tasks_web(
    State(state): State<Arc<AppState>>,
    Path(feature_id): Path<String>,
) -> Result<Json<Vec<FeatureTask>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    get_feature_tasks(&conn, &feature_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn create_feature_task_web(
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreateFeatureTaskInput>,
) -> Result<Json<FeatureTask>, (StatusCode, String)> {
    if input.title.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "title required".into()));
    }
    create_feature_task_db(
        &open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        &input,
    )
    .map(Json)
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn update_feature_task_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(input): Json<UpdateFeatureTaskInput>,
) -> Result<Json<FeatureTask>, (StatusCode, String)> {
    update_feature_task_db(
        &open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        &id,
        &input,
    )
    .map(Json)
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn delete_feature_task_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<()>, (StatusCode, String)> {
    delete_feature_task_db(
        &open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?,
        &id,
    )
    .map(|_| Json(()))
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

// === PM: Aggregated State ===

async fn get_roadmap_state_web(
    State(state): State<Arc<AppState>>,
    Path(group_id): Path<String>,
) -> Result<Json<RoadmapState>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    get_roadmap_state_db(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

// === Logs ===

// Global logs contain execution context across groups. Resolve the live
// account role in the same database transaction as the requested operation.
fn with_platform_logs<T>(
    state: &AppState,
    user: &str,
    operation: impl FnOnce(&rusqlite::Connection) -> crate::db::AppResult<T>,
) -> Result<Json<T>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    require_admin(&tx, user).map_err(map_acl_err)?;
    let value = operation(&tx).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    tx.commit()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(value))
}

async fn list_logs_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    axum::extract::Query(q): axum::extract::Query<LogQuery>,
) -> Result<Json<Vec<LogEntry>>, (StatusCode, String)> {
    with_platform_logs(&state, &claims.sub, |conn| logger::query_logs(conn, &q))
}

async fn count_logs_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    axum::extract::Query(q): axum::extract::Query<LogQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    with_platform_logs(&state, &claims.sub, |conn| {
        let count = logger::count_logs(conn, q.level.as_deref(), q.source.as_deref())?;
        Ok(serde_json::json!({"count":count}))
    })
}

async fn clear_logs_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<()>, (StatusCode, String)> {
    with_platform_logs(&state, &claims.sub, |conn| {
        logger::clear_logs(conn)?;
        logger::info(conn, "logs", "logs cleared by user", None);
        Ok(())
    })
}

// === Shared Memory (Experiences) ===

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueryExperienceInput {
    #[serde(default = "default_group")]
    group_id: String,
    #[serde(default)]
    query: String,
    #[serde(default = "default_limit")]
    limit: i64,
}

fn default_group() -> String {
    String::new()
}
fn default_limit() -> i64 {
    20
}

// Legacy write routes fail closed, including for platform administrators.
// A user identity cannot stand in for a reviewed administrator Agent run.
async fn reject_direct_knowledge_write(_claims: ClaimsExtractor) -> (StatusCode, &'static str) {
    (StatusCode::FORBIDDEN, crate::db::KNOWLEDGE_WRITE_DENIED)
}

async fn query_experiences_web(
    ClaimsExtractor(claims): ClaimsExtractor,
    State(state): State<Arc<AppState>>,
    axum::extract::Query(input): axum::extract::Query<QueryExperienceInput>,
) -> Result<Json<Vec<Experience>>, (StatusCode, String)> {
    let conn =
        crate::db::open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    require_group_access(&tx, &claims.sub, &input.group_id).map_err(map_acl_err)?;
    let results = crate::db::query_experiences(&tx, &input.group_id, &input.query, input.limit)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(results))
}

// === Router Builder ===

/// Start a background task that polls for queued runs periodically
pub fn start_scheduler_background(state: SchedulerState) {
    tokio::spawn(scheduler::collaboration_loop(state.clone()));
    tokio::spawn(async move {
        // Give server time to start
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        if let Ok(groups) = rule_access::groups(&state.db_path) {
            for id in groups {
                let _ = rule_access::web_check(&state.db_path, &id).await;
            }
        }
        // Get all group IDs
        let groups: Vec<String> = match (|| -> Result<Vec<String>, String> {
            let conn = crate::db::open_db(&state.db_path)?;
            let mut stmt = conn
                .prepare("SELECT id FROM groups")
                .map_err(|e| e.to_string())?;
            let ids = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect();
            Ok(ids)
        })() {
            Ok(ids) => ids,
            Err(_) => return,
        };
        for gid in &groups {
            scheduler::schedule_group(state.clone(), gid.clone());
        }
        // Periodic poll every 5 seconds
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let groups: Vec<String> = match (|| -> Result<Vec<String>, String> {
                let conn = crate::db::open_db(&state.db_path)?;
                let mut stmt = conn
                    .prepare("SELECT DISTINCT group_id FROM task_runs WHERE status='queued'")
                    .map_err(|e| e.to_string())?;
                let mut ids: Vec<_> = stmt
                    .query_map([], |r| r.get::<_, String>(0))
                    .map_err(|e| e.to_string())?
                    .filter_map(|r| r.ok())
                    .collect();
                // A completed source run may still have a Git operation to
                // claim. A bad operation must not suppress ordinary wakeups.
                if let Ok(actions) = git_actions::wakeups(&conn, true) {
                    ids.extend(actions);
                    ids.sort_unstable();
                    ids.dedup();
                }
                Ok(ids)
            })() {
                Ok(ids) => ids,
                Err(_) => continue,
            };
            for gid in &groups {
                scheduler::schedule_group(state.clone(), gid.clone());
            }
        }
    });
}

async fn list_server_dir_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Result<Json<DirListing>, (StatusCode, String)> {
    admin_connection(&state, &claims)?;
    let path = q.get("path").map(|s| s.as_str()).unwrap_or("/");
    fs_browse::list_server_dir(path)
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MkdirBody {
    parent: String,
    name: String,
}

async fn create_server_dir_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(body): Json<MkdirBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    admin_connection(&state, &claims)?;
    let path = fs_browse::create_server_dir(&body.parent, &body.name)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok(Json(json!({
        "path": path.to_string_lossy(),
    })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnnouncementBody {
    announcement: String,
}

async fn get_rules_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group): Path<String>,
) -> Result<Json<RuleView>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group).map_err(map_acl_err)?;
    rule_access::view(&conn, &group, Some(&claims.sub))
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn change_rules(
    state: &AppState,
    user: &str,
    group: &str,
    change: Change,
) -> Result<RuleView, (StatusCode, String)> {
    {
        let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
        require_group_access(&conn, user, group).map_err(map_acl_err)?;
        if !rules::creator(&conn, group, Some(user))
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
        {
            return Err((StatusCode::FORBIDDEN, "仅群创建者可以修改群规则。".into()));
        }
    }
    rule_access::web_check(&state.db_path, group)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let mut conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    rule_access::write(&mut conn, group, Some(user), change)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn set_rules_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group): Path<String>,
    Json(config): Json<RuleConfig>,
) -> Result<Json<RuleView>, (StatusCode, String)> {
    if config.group_id != group {
        return Err((StatusCode::BAD_REQUEST, "规则所属群不匹配。".into()));
    }
    change_rules(&state, &claims.sub, &group, Change::Full(config))
        .await
        .map(Json)
}

async fn get_announcement_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    let g = db_get_group(&conn, &group_id).map_err(|e| (StatusCode::NOT_FOUND, e))?;
    Ok(Json(json!({
        "groupId": g.id,
        "announcement": g.announcement,
        "announcementUpdatedAt": g.announcement_updated_at,
    })))
}

async fn put_announcement_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Json(body): Json<AnnouncementBody>,
) -> Result<Json<Group>, (StatusCode, String)> {
    change_rules(
        &state,
        &claims.sub,
        &group_id,
        Change::Text(body.announcement),
    )
    .await?;
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    db_get_group(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::NOT_FOUND, e))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkspaceBody {
    workspace_path: String,
}

async fn put_workspace_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Json(body): Json<WorkspaceBody>,
) -> Result<Json<Group>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    if !rules::creator(&conn, &group_id, Some(&claims.sub))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?
    {
        require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    }
    let workspace = fs_browse::resolve_server_dir(&body.workspace_path)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let g = update_group_workspace(&conn, &group_id, workspace.to_string_lossy().as_ref())
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok(Json(g))
}

async fn list_group_extensions_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<crate::extensions::ExtensionStatus>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    db_get_group(&conn, &group_id).map_err(|e| (StatusCode::NOT_FOUND, e))?;
    crate::extensions::list_group_extensions(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExtensionToggleBody {
    enabled: bool,
}

async fn put_extension_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group_id, ext_id)): Path<(String, String)>,
    Json(body): Json<ExtensionToggleBody>,
) -> Result<Json<crate::extensions::ExtensionStatus>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    db_get_group(&conn, &group_id).map_err(|e| (StatusCode::NOT_FOUND, e))?;
    crate::extensions::set_group_extension_enabled(&conn, &group_id, &ext_id, body.enabled)
        .map(Json)
        .map_err(|e| {
            if e.starts_with("CONFLICT:") {
                (
                    StatusCode::CONFLICT,
                    e.trim_start_matches("CONFLICT:").to_string(),
                )
            } else if e.starts_with("未知扩展") {
                (StatusCode::NOT_FOUND, e)
            } else {
                (StatusCode::BAD_REQUEST, e)
            }
        })
}

async fn put_panellive_extension_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Json(body): Json<ExtensionToggleBody>,
) -> Result<Json<crate::extensions::ExtensionStatus>, (StatusCode, String)> {
    put_extension_web(
        State(state),
        ClaimsExtractor(claims),
        Path((group_id, crate::extensions::PANELLIVE_ID.to_string())),
        Json(body),
    )
    .await
}

async fn proxy_extension(
    State(state): State<Arc<AppState>>,
    method: axum::http::Method,
    Path((ext_id, path)): Path<(String, String)>,
    uri: axum::http::Uri,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> Result<Response, (StatusCode, String)> {
    let sanitized =
        crate::extensions::sanitize_proxy_path(&path).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let upstream_path = crate::extensions::with_proxy_query(sanitized.as_str(), uri.query())
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let disc = crate::plugins::require_extension_host_service()
        .map_err(kernel_unavailable)?
        .find(&ext_id)
        .map_err(|e| (StatusCode::NOT_FOUND, e))?;
    let port = disc.manifest.runtime.default_port;
    let ct = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let method_s = method.as_str();
    if method_s != "GET" && method_s != "POST" && method_s != "OPTIONS" {
        return Err((StatusCode::METHOD_NOT_ALLOWED, "仅支持 GET/POST".into()));
    }
    if method_s == "OPTIONS" {
        return Ok((
            StatusCode::NO_CONTENT,
            [
                (axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
                (
                    axum::http::header::ACCESS_CONTROL_ALLOW_METHODS,
                    "GET,POST,OPTIONS",
                ),
                (
                    axum::http::header::ACCESS_CONTROL_ALLOW_HEADERS,
                    "Content-Type,X-Panellive-Token,X-Linlis-Group-Id",
                ),
            ],
            Vec::new(),
        )
            .into_response());
    }
    let body_opt = if method_s == "GET" {
        None
    } else {
        Some(body.as_ref())
    };
    let ex = crate::extensions::http_exchange_local(
        method_s,
        "127.0.0.1",
        port,
        &upstream_path,
        body_opt,
        ct.as_deref(),
    )
    .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    // PanelLive session lifecycle via iframe proxy (no JWT): mark live_sessions when group header present.
    if ext_id == crate::extensions::PANELLIVE_ID && method_s == "POST" && ex.status == 200 {
        let gid = headers
            .get("x-linlis-group-id")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(group_id) = gid {
            if upstream_path.starts_with("/v1/session/start") {
                state.sched.mark_live_started(group_id);
            } else if upstream_path.starts_with("/v1/session/cancel")
                || upstream_path.starts_with("/v1/session/stop")
            {
                state.sched.mark_live_stopped(group_id);
            }
        }
    }
    let status = StatusCode::from_u16(ex.status).unwrap_or(StatusCode::BAD_GATEWAY);
    Ok((
        status,
        [(axum::http::header::CONTENT_TYPE, ex.content_type)],
        ex.body,
    )
        .into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PanelliveEventBody {
    #[serde(default)]
    task_id: Option<String>,
    skill: String,
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    group_id: Option<String>,
    #[serde(default)]
    payload: serde_json::Value,
    #[serde(default)]
    ts: Option<i64>,
}

async fn panellive_events_web(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(body): Json<PanelliveEventBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let expected = crate::extensions::panellive_token();
    let got = headers
        .get("X-Panellive-Token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if got != expected {
        return Err((StatusCode::UNAUTHORIZED, "invalid X-Panellive-Token".into()));
    }
    crate::a2a::validate_live_skill(&body.skill).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    // Events whitelist: transcribe + session signals (A1: no chat persistence).
    if !matches!(
        body.skill.as_str(),
        "live.transcribe.result"
            | "live.session.start"
            | "live.session.stop"
            | "live.session.cancel"
    ) {
        return Err((StatusCode::BAD_REQUEST, "events 入口不接受此 skill".into()));
    }
    crate::a2a::validate_events_payload(&body.payload).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let group_id = body.group_id.unwrap_or_default();
    let text = body
        .payload
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    web_emit_delta(
        &state.tx,
        &group_id,
        "live_event",
        body.task_id.as_deref(),
        body.session_id.as_deref(),
        Some(&body.skill),
        None,
        if text.is_empty() { None } else { Some(text) },
    );
    Ok(Json(json!({
        "ok": true,
        "skill": body.skill,
        "sessionId": body.session_id,
        "note": "broadcast via WS; not written to group messages",
        "ts": body.ts,
    })))
}

async fn dispatch_a2a_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(mut envelope): Json<crate::a2a::A2aEnvelope>,
) -> Result<Json<crate::a2a::A2aDispatchResult>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &envelope.group_id).map_err(map_acl_err)?;
    if envelope.group_id.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "groupId 必填".into()));
    }
    // Skills must be declared by a discovered extension; that extension must be enabled for the group.
    let discovered = crate::plugins::require_extension_host_service()
        .map_err(kernel_unavailable)?
        .discover();
    let declared_by = discovered.into_iter().find(|d| {
        crate::extensions::skill_allowed(&d.manifest.contributes.a2a_skills, &envelope.skill)
    });
    if let Some(disc) = declared_by {
        let enabled =
            crate::extensions::is_extension_enabled(&conn, &envelope.group_id, &disc.manifest.id)
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
        if !enabled {
            return Err((
                StatusCode::CONFLICT,
                format!("扩展 {} 未 load：请在运行设置中开启", disc.manifest.name),
            ));
        }
    } else if envelope.skill.starts_with("live.") {
        // backward-compatible hard check if panellive manifest missing
        let enabled = crate::extensions::is_extension_enabled(
            &conn,
            &envelope.group_id,
            crate::extensions::PANELLIVE_ID,
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
        if !enabled {
            return Err((
                StatusCode::CONFLICT,
                "PanelLive 未 load：请在运行设置中开启 Live 扩展".into(),
            ));
        }
    } else {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("未知或不支持的 skill：{}", envelope.skill),
        ));
    }
    if envelope.source.is_none() {
        envelope.source = Some(claims.username.clone());
    }
    // Live control-plane skills still handled by a2a::dispatch_live_skill; others accepted as no-op host ack.
    if envelope.skill.starts_with("live.") {
        return crate::a2a::dispatch_live_skill(&envelope, Some(&state.sched))
            .map(Json)
            .map_err(|e| (StatusCode::BAD_REQUEST, e));
    }
    Ok(Json(crate::a2a::A2aDispatchResult {
        accepted: true,
        skill: envelope.skill.clone(),
        session_id: envelope.session_id.clone(),
        message: "extension skill accepted (host ack; business handled by Extend)".into(),
    }))
}

async fn ops_release_status_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<ops::ReleaseStatus>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    Ok(Json(ops::release_status().await))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DrainBody {
    enabled: bool,
}

async fn ops_drain_get_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<crate::release_drain::DrainStatus>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    crate::release_drain::status(&conn)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn ops_drain_put_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(body): Json<DrainBody>,
) -> Result<Json<crate::release_drain::DrainStatus>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    crate::release_drain::set_enabled(&conn, body.enabled)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

fn version_error(error: crate::workflow::access::Error) -> (StatusCode, String) {
    use crate::workflow::access::Error;
    match error {
        Error::NotFound(e) => (StatusCode::NOT_FOUND, e),
        Error::Denied(e) => (StatusCode::FORBIDDEN, e),
        Error::Invalid(e) => (StatusCode::BAD_REQUEST, e),
        Error::Storage(e) => (StatusCode::INTERNAL_SERVER_ERROR, e),
        Error::Kernel(e) => kernel_unavailable(e),
    }
}

fn versions<'a>(state: &'a AppState, claims: &'a Claims) -> crate::workflow::access::Versions<'a> {
    crate::workflow::access::Versions {
        path: &state.db_path,
        user: Some(&claims.sub),
    }
}

async fn accept_version_suggestion_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group_id, run_id)): Path<(String, String)>,
) -> Result<Json<crate::workflow::ProjectVersion>, (StatusCode, String)> {
    versions(&state, &claims)
        .accept_suggestion(&group_id, &run_id)
        .map(Json)
        .map_err(version_error)
}

#[derive(Deserialize)]
struct GitReference {
    kind: String,
    value: String,
}

async fn preview_version_git_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(reference): Json<GitReference>,
) -> Result<Json<crate::workflow::git_access::Preview>, (StatusCode, String)> {
    versions(&state, &claims)
        .preview_git(&version_id, &reference.kind, &reference.value)
        .await
        .map(Json)
        .map_err(version_error)
}

#[derive(Deserialize)]
struct GitConfirmation {
    // Missing fields must not be interpreted as explicit unlink requests.
    binding: serde_json::Value,
}

async fn set_version_git_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(body): Json<GitConfirmation>,
) -> Result<Json<crate::workflow::ProjectVersion>, (StatusCode, String)> {
    let preview = serde_json::from_value(body.binding)
        .map_err(|_| (StatusCode::BAD_REQUEST, "Git 预览数据无效。".into()))?;
    versions(&state, &claims)
        .set_git(&version_id, preview)
        .await
        .map(Json)
        .map_err(version_error)
}

async fn select_current_version_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path((group_id, version_id)): Path<(String, String)>,
) -> Result<Json<crate::workflow::ProjectVersion>, (StatusCode, String)> {
    versions(&state, &claims)
        .select(&group_id, &version_id)
        .map(Json)
        .map_err(version_error)
}

async fn version_board_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<crate::workflow::VersionBoard>, (StatusCode, String)> {
    versions(&state, &claims)
        .board(&group_id)
        .await
        .map(Json)
        .map_err(version_error)
}

async fn create_version_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(input): Json<crate::workflow::CreateVersionInput>,
) -> Result<Json<crate::workflow::ProjectVersion>, (StatusCode, String)> {
    versions(&state, &claims)
        .create(&input)
        .await
        .map(Json)
        .map_err(version_error)
}

async fn update_version_roadmap_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(input): Json<crate::workflow::UpdateRoadmapInput>,
) -> Result<Json<crate::workflow::ProjectVersion>, (StatusCode, String)> {
    versions(&state, &claims)
        .roadmap(&version_id, &input)
        .map(Json)
        .map_err(version_error)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartAskBody {
    sender_member_id: String,
}

async fn start_ask_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(body): Json<StartAskBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    versions(&state, &claims)
        .kickoff(
            &state.sched,
            Kickoff::Ask(&version_id),
            &body.sender_member_id,
        )
        .map(Json)
        .map_err(version_error)
}

async fn cancel_ask_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
) -> Result<Json<crate::workflow::ProjectVersion>, (StatusCode, String)> {
    versions(&state, &claims)
        .cancel(&version_id, None)
        .map(Json)
        .map_err(version_error)
}

async fn approve_waves_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(input): Json<crate::workflow::ApproveWavesInput>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    versions(&state, &claims)
        .approve(&version_id, None, input)
        .map(Json)
        .map_err(version_error)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WavePlayBody {
    sender_member_id: String,
}

async fn play_wave_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(wave_id): Path<String>,
    Json(body): Json<WavePlayBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    versions(&state, &claims)
        .kickoff(
            &state.sched,
            Kickoff::Wave(&wave_id),
            &body.sender_member_id,
        )
        .map(Json)
        .map_err(version_error)
}

async fn pause_wave_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(wave_id): Path<String>,
) -> Result<Json<crate::workflow::Wave>, (StatusCode, String)> {
    versions(&state, &claims)
        .pause_wave(&wave_id)
        .map(Json)
        .map_err(version_error)
}

async fn advance_wave_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(wave_id): Path<String>,
) -> Result<Json<crate::workflow::Wave>, (StatusCode, String)> {
    versions(&state, &claims)
        .advance(&wave_id)
        .map(Json)
        .map_err(version_error)
}

async fn play_version_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(body): Json<WavePlayBody>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    versions(&state, &claims)
        .kickoff(
            &state.sched,
            Kickoff::Play(&version_id),
            &body.sender_member_id,
        )
        .map(Json)
        .map_err(version_error)
}

async fn pause_version_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    versions(&state, &claims)
        .pause(&version_id)
        .map(Json)
        .map_err(version_error)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReleaseBody {
    git_tag: Option<String>,
}

async fn decide_version_acceptance_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(input): Json<crate::workflow::access::AcceptanceInput>,
) -> Result<Json<crate::workflow::acceptance::Acceptance>, (StatusCode, String)> {
    versions(&state, &claims)
        .accept(&state.sched, &version_id, &input)
        .map(Json)
        .map_err(version_error)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GitReleaseMode {
    mode: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GitReleaseConfirmation {
    preview_id: String,
}

async fn preview_git_release_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(body): Json<GitReleaseMode>,
) -> Result<Json<crate::workflow::git_release::Preview>, (StatusCode, String)> {
    versions(&state, &claims)
        .preview_git_release(&version_id, &body.mode)
        .await
        .map(Json)
        .map_err(version_error)
}

async fn confirm_git_release_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(body): Json<GitReleaseConfirmation>,
) -> Result<Json<crate::workflow::ProjectVersion>, (StatusCode, String)> {
    versions(&state, &claims)
        .confirm_git_release(&version_id, &body.preview_id)
        .await
        .map(Json)
        .map_err(version_error)
}

async fn recover_git_release_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
) -> Result<Json<crate::workflow::ProjectVersion>, (StatusCode, String)> {
    versions(&state, &claims)
        .recover_git_release(&version_id)
        .await
        .map(Json)
        .map_err(version_error)
}

async fn release_version_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(version_id): Path<String>,
    Json(body): Json<ReleaseBody>,
) -> Result<Json<crate::workflow::ProjectVersion>, (StatusCode, String)> {
    versions(&state, &claims)
        .release(&version_id, None, body.git_tag)
        .map(Json)
        .map_err(version_error)
}

async fn ops_job_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<ops::OpsJobState>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    Ok(Json(ops::ops_job_snapshot()))
}

async fn ops_test_gate_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    ops::kickoff_test_gate().map_err(|e| (StatusCode::CONFLICT, e))?;
    Ok(Json(json!({ "ok": true, "job": ops::ops_job_snapshot() })))
}

async fn ops_deploy_canary_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_admin(&conn, &claims.sub).map_err(map_acl_err)?;
    ops::kickoff_deploy_canary().map_err(|e| (StatusCode::CONFLICT, e))?;
    Ok(Json(json!({ "ok": true, "job": ops::ops_job_snapshot() })))
}

// === Roadmap orchestration ===

async fn start_roadmap_item_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<crate::models::RoadmapOrchestration>, (StatusCode, String)> {
    crate::orchestrator::start_roadmap_item(&state.db_path, &id, &state.tx, state.sched.clone())
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn pause_orchestration_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<crate::models::RoadmapOrchestration>, (StatusCode, String)> {
    crate::orchestrator::pause_orchestration(&state.db_path, &id, &state.tx)
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn resume_orchestration_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<crate::models::RoadmapOrchestration>, (StatusCode, String)> {
    crate::orchestrator::resume_orchestration(&state.db_path, &id, &state.tx, state.sched.clone())
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn cancel_orchestration_web(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<crate::models::RoadmapOrchestration>, (StatusCode, String)> {
    crate::orchestrator::cancel_orchestration(&state.db_path, &id, &state.tx)
        .map(Json)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn list_orchestrations_web(
    State(state): State<Arc<AppState>>,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<crate::models::RoadmapOrchestration>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    crate::orchestrator::ensure_orchestrations_table(&conn)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    crate::orchestrator::list_orchestrations(&conn, &group_id)
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

// === Self-Marketing ===

fn require_claims_actor(
    conn: &rusqlite::Connection,
    claims: &Claims,
    group_id: &str,
    member_id: &str,
) -> Result<(), (StatusCode, String)> {
    require_group_access(conn, &claims.sub, group_id).map_err(map_acl_err)?;
    let active: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM members WHERE id=?1 AND group_id=?2 AND is_active=1",
            params![member_id, group_id],
            |row| row.get(0),
        )
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if active != 1 {
        return Err((StatusCode::FORBIDDEN, "actor not in group".into()));
    }
    if !is_admin_user(conn, &claims.sub).unwrap_or(false) {
        let owned: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM members WHERE id=?1 AND group_id=?2 AND auth_user_id=?3 AND is_active=1",
                params![member_id, group_id, claims.sub],
                |row| row.get(0),
            )
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if owned != 1 {
            return Err((
                StatusCode::FORBIDDEN,
                "只能以本人成员身份操作 Campaign".into(),
            ));
        }
    }
    Ok(())
}

async fn create_marketing_campaign_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Json(input): Json<crate::marketing::CreateCampaignInput>,
) -> Result<Json<crate::marketing::ContentCampaign>, (StatusCode, String)> {
    if input.group_id != group_id {
        return Err((StatusCode::BAD_REQUEST, "groupId 与路由不一致".into()));
    }
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_claims_actor(&conn, &claims, &input.group_id, &input.requested_by)?;
    drop(conn);
    // 优先走内核服务；未装载时回退自由函数。
    let created = crate::plugins::require_marketing_service()
        .map_err(kernel_unavailable)?
        .create(&state.db_path, state.sched.clone(), input);
    created.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn list_marketing_campaigns_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<crate::marketing::ContentCampaign>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    // 优先走内核服务；未装载时回退自由函数。
    let campaigns = crate::plugins::require_marketing_service()
        .map_err(kernel_unavailable)?
        .list(&state.db_path, &group_id);
    campaigns
        .map(Json)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn get_marketing_campaign_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(campaign_id): Path<String>,
) -> Result<Json<crate::marketing::ContentCampaign>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let campaign = crate::plugins::require_marketing_service()
        .map_err(kernel_unavailable)?
        .get(&state.db_path, &campaign_id)
        .map_err(|e| (StatusCode::NOT_FOUND, e))?;
    require_group_access(&conn, &claims.sub, &campaign.group_id).map_err(map_acl_err)?;
    Ok(Json(campaign))
}

async fn revise_marketing_campaign_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(campaign_id): Path<String>,
    Json(input): Json<crate::marketing::ReviseCampaignInput>,
) -> Result<Json<crate::marketing::ContentCampaign>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let campaign = crate::marketing::get_campaign(&conn, &campaign_id)
        .map_err(|e| (StatusCode::NOT_FOUND, e))?;
    require_claims_actor(&conn, &claims, &campaign.group_id, &input.actor_member_id)?;
    drop(conn);
    // 优先走内核服务；未装载时回退自由函数。
    let revised = crate::plugins::require_marketing_service()
        .map_err(kernel_unavailable)?
        .revise(&state.db_path, state.sched.clone(), &campaign_id, input);
    revised.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn approve_marketing_campaign_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(campaign_id): Path<String>,
    Json(input): Json<crate::marketing::ApproveCampaignInput>,
) -> Result<Json<crate::marketing::ContentCampaign>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let campaign = crate::marketing::get_campaign(&conn, &campaign_id)
        .map_err(|e| (StatusCode::NOT_FOUND, e))?;
    require_claims_actor(&conn, &claims, &campaign.group_id, &input.actor_member_id)?;
    drop(conn);
    // 优先走内核服务；未装载时回退自由函数。
    let approved = crate::plugins::require_marketing_service()
        .map_err(kernel_unavailable)?
        .approve(&state.db_path, &campaign_id, input);
    approved.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

async fn export_marketing_campaign_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(campaign_id): Path<String>,
) -> Result<Json<crate::marketing::CampaignExport>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let campaign = crate::marketing::get_campaign(&conn, &campaign_id)
        .map_err(|e| (StatusCode::NOT_FOUND, e))?;
    require_group_access(&conn, &claims.sub, &campaign.group_id).map_err(map_acl_err)?;
    // 优先走内核服务；未装载时回退自由函数。
    let exported = crate::plugins::require_marketing_service()
        .map_err(kernel_unavailable)?
        .export(&state.db_path, &campaign_id);
    exported.map(Json).map_err(|e| (StatusCode::BAD_REQUEST, e))
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let auth_routes = Router::new()
        .route(
            "/api/auth/setup",
            get(setup_status_web).post(setup_admin_web),
        )
        .route("/api/auth/register", post(register))
        .route("/api/auth/login", post(login))
        .route("/api/health", get(health_web))
        .route("/api/invites/{token}", get(preview_invite_web));

    let protected = Router::new()
        .route("/api/auth/verify", get(verify))
        // Groups
        .route("/api/groups", get(list_groups))
        .route("/api/groups", post(create_group_web))
        .route("/api/groups/{id}", get(get_group))
        .route("/api/groups/{id}/read", put(mark_group_read_web))
        .route("/api/presence", get(list_presence_web))
        .route("/api/presence/heartbeat", post(heartbeat_presence_web))
        .route(
            "/api/groups/{id}/announcement",
            get(get_announcement_web).put(put_announcement_web),
        )
        .route("/api/groups/{id}/workspace", put(put_workspace_web))
        .route("/api/groups/{id}/archive", put(put_group_archive_web))
        .route(
            "/api/groups/{id}/extensions",
            get(list_group_extensions_web),
        )
        .route(
            "/api/groups/{id}/extensions/{ext_id}",
            put(put_extension_web),
        )
        .route(
            "/api/groups/{id}/extensions/panellive",
            put(put_panellive_extension_web),
        )
        .route("/api/a2a/dispatch", post(dispatch_a2a_web))
        .route("/api/members/{member_id}/model", put(put_member_model_web))
        .route("/api/fs/list", get(list_server_dir_web))
        .route("/api/fs/mkdir", post(create_server_dir_web))
        .route("/api/ops/release-status", get(ops_release_status_web))
        .route(
            "/api/ops/drain",
            get(ops_drain_get_web).put(ops_drain_put_web),
        )
        .route("/api/ops/job", get(ops_job_web))
        .route("/api/ops/test-gate", post(ops_test_gate_web))
        .route("/api/ops/deploy-canary", post(ops_deploy_canary_web))
        // Members
        .route(
            "/api/groups/{group_id}/members",
            get(list_group_members_web).post(add_member_web),
        )
        .route(
            "/api/groups/{group_id}/members/{member_id}",
            delete(remove_member_web),
        )
        .route(
            "/api/groups/{group_id}/members/{member_id}/purge",
            delete(purge_member_web),
        )
        .route(
            "/api/groups/{group_id}/members/{member_id}/revoke-invite",
            post(revoke_invite_web),
        )
        .route("/api/invites/{token}/accept", post(accept_invite_web))
        .route("/api/users/joinable", get(list_joinable_users_web))
        .route(
            "/api/members/{member_id}/workspace",
            put(put_member_workspace_web),
        )
        .route("/api/groups/{group_id}/admin", put(set_admin_web))
        // Messages
        .route("/api/messages", post(send_message_web))
        .route(
            "/api/groups/{group_id}/git-actions",
            get(list_agent_git_actions_web),
        )
        .route(
            "/api/groups/{group_id}/git-actions/{id}",
            post(decide_agent_git_action_web),
        )
        .route(
            "/api/groups/{group_id}/waiting-requests",
            get(list_waiting_requests_web).post(save_waiting_request_web),
        )
        .route(
            "/api/groups/{group_id}/waiting-requests/{id}",
            delete(remove_waiting_request_web),
        )
        .route(
            "/api/groups/{group_id}/waiting-requests/{id}/send",
            post(send_waiting_request_web),
        )
        .route("/api/groups/{group_id}/messages", get(list_messages_web))
        .route(
            "/api/groups/{group_id}/messages/{message_id}/parts/{channel}",
            get(get_message_channel_part_web),
        )
        .route("/api/messages/{message_id}/vote", post(vote_message_web))
        .route(
            "/api/messages/{message_id}/feedback",
            get(get_message_feedback_web),
        )
        // Runs
        .route("/api/groups/{group_id}/queue", post(queue_action_web))
        .route("/api/groups/{group_id}/runs", get(list_runs_web))
        .route(
            "/api/groups/{group_id}/runs/active",
            get(list_active_runs_web),
        )
        .route("/api/runs/{run_id}/cancel", post(cancel_run_web))
        .route("/api/runs/{run_id}/retry", post(retry_run_web))
        .route("/api/runs/{run_id}/review", post(set_run_review_web))
        .route(
            "/api/groups/{id}/rules",
            get(get_rules_web).post(set_rules_web),
        )
        .route("/api/runs/{run_id}/delivery", get(get_run_delivery_web))
        .route("/api/runs/{run_id}/phases", get(get_run_phases_web))
        // Settings / metrics
        .route("/api/settings", get(get_settings_web))
        .route("/api/settings", put(update_settings_web))
        .route("/api/agent-models", get(get_agent_models_web))
        .route("/api/adapters", get(list_cli_adapters_web))
        .route("/api/agent-models/refresh", post(refresh_agent_models_web))
        .route("/api/metrics/latest", get(metrics_latest_web))
        // Agent Config（一键导入 / 导出 / 自检 / 安装；仅管理员）
        .route("/api/agent-config/status", get(agent_config_status_web))
        .route("/api/agent-config/export", post(agent_config_export_web))
        .route("/api/agent-config/import", post(agent_config_import_web))
        .route(
            "/api/agent-config/install/{cli}",
            post(agent_config_install_web),
        )
        // OCR
        .route("/api/ocr", post(ocr_image_web))
        .route("/api/ocr/base64", post(ocr_base64_web))
        // Preset Roles
        .route("/api/preset-roles", get(get_preset_roles_web))
        // PM: Roadmap Items
        .route(
            "/api/groups/{group_id}/roadmap",
            get(list_roadmap_items_web),
        )
        .route("/api/roadmap-items", post(create_roadmap_item_web))
        .route("/api/roadmap-items/{id}", put(update_roadmap_item_web))
        .route("/api/roadmap-items/{id}", delete(delete_roadmap_item_web))
        .route(
            "/api/roadmap-items/{id}/start",
            post(start_roadmap_item_web),
        )
        .route(
            "/api/roadmap-orchestrations/{id}/pause",
            post(pause_orchestration_web),
        )
        .route(
            "/api/roadmap-orchestrations/{id}/resume",
            post(resume_orchestration_web),
        )
        .route(
            "/api/roadmap-orchestrations/{id}/cancel",
            post(cancel_orchestration_web),
        )
        .route(
            "/api/groups/{group_id}/roadmap-orchestrations",
            get(list_orchestrations_web),
        )
        // PM: Features
        .route("/api/groups/{group_id}/features", get(list_features_web))
        .route("/api/features", post(create_feature_web))
        .route("/api/features/{id}", put(update_feature_web))
        .route("/api/features/{id}", delete(delete_feature_web))
        // PM: Feature Tasks
        .route(
            "/api/features/{feature_id}/tasks",
            get(list_feature_tasks_web),
        )
        .route("/api/feature-tasks", post(create_feature_task_web))
        .route("/api/feature-tasks/{id}", put(update_feature_task_web))
        .route("/api/feature-tasks/{id}", delete(delete_feature_task_web))
        // PM: Aggregated State
        .route(
            "/api/groups/{group_id}/roadmap-state",
            get(get_roadmap_state_web),
        )
        // Self-Marketing
        .route(
            "/api/groups/{group_id}/marketing/campaigns",
            get(list_marketing_campaigns_web).post(create_marketing_campaign_web),
        )
        .route(
            "/api/marketing/campaigns/{campaign_id}",
            get(get_marketing_campaign_web),
        )
        .route(
            "/api/marketing/campaigns/{campaign_id}/revise",
            post(revise_marketing_campaign_web),
        )
        .route(
            "/api/marketing/campaigns/{campaign_id}/approve",
            post(approve_marketing_campaign_web),
        )
        .route(
            "/api/marketing/campaigns/{campaign_id}/export",
            get(export_marketing_campaign_web),
        )
        // 群组级 Goal（P3 自治循环）
        .route(
            "/api/groups/{group_id}/goals",
            get(list_goals_web).post(create_goal_web),
        )
        .route("/api/goals/{goal_id}", get(get_goal_web))
        .route("/api/goals/{goal_id}/start", post(start_goal_web))
        .route("/api/goals/{goal_id}/pause", post(pause_goal_web))
        .route("/api/goals/{goal_id}/approve", post(approve_goal_web))
        .route("/api/goals/{goal_id}/acceptance", post(decide_goal_web))
        .route("/api/goals/{goal_id}/change", post(decide_goal_change_web))
        .route("/api/goals/{goal_id}/abort", post(abort_goal_web))
        .route("/api/goals/{goal_id}/advance", post(advance_goal_web))
        .route(
            "/api/goals/{goal_id}/auto-advance",
            post(set_goal_auto_advance_web),
        )
        // V1.3.0 Version / Wave workflow
        .route(
            "/api/groups/{group_id}/version-board",
            get(version_board_web),
        )
        .route(
            "/api/groups/{group_id}/versions/{version_id}/select",
            post(select_current_version_web),
        )
        .route(
            "/api/groups/{group_id}/version-suggestions/{run_id}/accept",
            post(accept_version_suggestion_web),
        )
        .route(
            "/api/project-versions/{version_id}/git/preview",
            post(preview_version_git_web),
        )
        .route(
            "/api/project-versions/{version_id}/git",
            post(set_version_git_web),
        )
        .route("/api/project-versions", post(create_version_web))
        .route(
            "/api/project-versions/{version_id}/roadmap",
            put(update_version_roadmap_web),
        )
        .route(
            "/api/project-versions/{version_id}/ask",
            post(start_ask_web),
        )
        .route(
            "/api/project-versions/{version_id}/ask/cancel",
            post(cancel_ask_web),
        )
        .route(
            "/api/project-versions/{version_id}/waves/approve",
            post(approve_waves_web),
        )
        .route(
            "/api/project-versions/{version_id}/play",
            post(play_version_web),
        )
        .route(
            "/api/project-versions/{version_id}/pause",
            post(pause_version_web),
        )
        .route(
            "/api/project-versions/{version_id}/acceptance",
            post(decide_version_acceptance_web),
        )
        .route(
            "/api/project-versions/{version_id}/git-release/preview",
            post(preview_git_release_web),
        )
        .route(
            "/api/project-versions/{version_id}/git-release/confirm",
            post(confirm_git_release_web),
        )
        .route(
            "/api/project-versions/{version_id}/git-release/recover",
            post(recover_git_release_web),
        )
        .route(
            "/api/project-versions/{version_id}/release",
            post(release_version_web),
        )
        .route("/api/waves/{wave_id}/play", post(play_wave_web))
        .route("/api/waves/{wave_id}/pause", post(pause_wave_web))
        .route("/api/waves/{wave_id}/advance", post(advance_wave_web))
        // Logs
        .route("/api/logs", get(list_logs_web))
        .route("/api/logs/count", get(count_logs_web))
        .route("/api/logs", delete(clear_logs_web))
        // Shared Memory (Experiences)
        .route("/api/experiences", post(reject_direct_knowledge_write))
        .route("/api/experiences", get(query_experiences_web))
        .route(
            "/api/experiences/{id}",
            delete(reject_direct_knowledge_write),
        )
        // WebSocket
        .route("/ws", get(ws_handler))
        .route_layer(middleware::from_fn(auth_middleware));

    // Same-origin extension proxy + PanelLive events (no JWT — iframe cannot send Bearer).
    let extension_public = Router::new()
        .route(
            "/api/extensions/panellive/events",
            post(panellive_events_web),
        )
        .route("/api/extensions/{ext_id}/{*path}", any(proxy_extension));

    Router::new()
        .merge(auth_routes)
        .merge(extension_public)
        .merge(protected)
        .layer(middleware::from_fn(request_id_middleware))
        .with_state(state)
}

// === 群组级 Goal（P3 自治循环） ===

fn goal_group_id(state: &AppState, goal_id: &str) -> Result<String, (StatusCode, String)> {
    crate::goals::service::get_goal(&state.db_path, goal_id)
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?
        .map(|goal| goal.group_id)
        .ok_or((StatusCode::NOT_FOUND, "goal 不存在".to_string()))
}

async fn list_goals_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Result<Json<Vec<crate::goals::Goal>>, (StatusCode, String)> {
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    drop(conn);
    crate::goals::service::list_goals_for(&state.db_path, &group_id, Some(&claims.sub))
        .map(Json)
        .map_err(|error| (StatusCode::BAD_REQUEST, error))
}

async fn get_goal_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(goal_id): Path<String>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    let group_id = goal_group_id(&state, &goal_id)?;
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    drop(conn);
    let goal = crate::goals::service::get_goal_for(&state.db_path, &goal_id, Some(&claims.sub))
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))?
        .ok_or((StatusCode::NOT_FOUND, "goal 不存在".to_string()))?;
    Ok(Json(goal))
}

async fn create_goal_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
    Json(input): Json<crate::goals::CreateGoalInput>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    if input.group_id != group_id {
        return Err((StatusCode::BAD_REQUEST, "groupId 与路由不一致".into()));
    }
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &input.group_id).map_err(map_acl_err)?;
    drop(conn);
    crate::goals::service::require_manage(&state.db_path, &claims.sub, &input.group_id)
        .map_err(|error| (StatusCode::FORBIDDEN, error))?;
    crate::goals::service::create_as_manager(&state.db_path, input, &claims.sub)
        .map(Json)
        .map_err(|error| (StatusCode::BAD_REQUEST, error))
}

fn mutate_goal(
    state: &AppState,
    claims: &crate::auth::Claims,
    goal_id: &str,
    action: crate::goals::service::Action,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    let group_id = goal_group_id(state, goal_id)?;
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    drop(conn);
    crate::goals::service::require_manage(&state.db_path, &claims.sub, &group_id)
        .map_err(|error| (StatusCode::FORBIDDEN, error))?;
    let goal = crate::goals::service::apply(&state.db_path, goal_id, Some(&claims.sub), action)
        .map_err(|error| (StatusCode::BAD_REQUEST, error))?;
    crate::goals::scheduler_adapter::refresh(&state.sched, &goal);
    Ok(Json(goal))
}

async fn start_goal_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(goal_id): Path<String>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    mutate_goal(
        &state,
        &claims,
        &goal_id,
        crate::goals::service::Action::Start,
    )
}

async fn pause_goal_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(goal_id): Path<String>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    mutate_goal(
        &state,
        &claims,
        &goal_id,
        crate::goals::service::Action::Pause,
    )
}

async fn approve_goal_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(goal_id): Path<String>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    mutate_goal(
        &state,
        &claims,
        &goal_id,
        crate::goals::service::Action::Approve,
    )
}

async fn abort_goal_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(goal_id): Path<String>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    mutate_goal(
        &state,
        &claims,
        &goal_id,
        crate::goals::service::Action::Abort,
    )
}

async fn advance_goal_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(goal_id): Path<String>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    let group_id = goal_group_id(&state, &goal_id)?;
    let conn = open_db(&state.db_path).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    require_group_access(&conn, &claims.sub, &group_id).map_err(map_acl_err)?;
    drop(conn);
    crate::goals::service::require_manage(&state.db_path, &claims.sub, &group_id)
        .map_err(|error| (StatusCode::FORBIDDEN, error))?;

    crate::goals::scheduler_adapter::advance(&state.sched, &goal_id, Some(&claims.sub))
        .map(Json)
        .map_err(|error| (StatusCode::BAD_REQUEST, error))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoalAutoAdvanceBody {
    enabled: bool,
}

async fn set_goal_auto_advance_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(goal_id): Path<String>,
    Json(body): Json<GoalAutoAdvanceBody>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    mutate_goal(
        &state,
        &claims,
        &goal_id,
        crate::goals::service::Action::Auto(body.enabled),
    )
}

async fn decide_goal_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(goal_id): Path<String>,
    Json(input): Json<crate::goals::AcceptanceInput>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    if input.goal_id != goal_id {
        return Err((StatusCode::BAD_REQUEST, "goalId 与路由不一致".into()));
    }
    mutate_goal(
        &state,
        &claims,
        &goal_id,
        crate::goals::service::Action::Decide(input),
    )
}

async fn decide_goal_change_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(goal_id): Path<String>,
    Json(input): Json<crate::goals::ChangeInput>,
) -> Result<Json<crate::goals::Goal>, (StatusCode, String)> {
    if input.goal_id != goal_id {
        return Err((StatusCode::BAD_REQUEST, "goalId 与路由不一致".into()));
    }
    mutate_goal(
        &state,
        &claims,
        &goal_id,
        crate::goals::service::Action::Change(input),
    )
}

#[cfg(test)]
mod acl_tests {
    mod feedback;
    mod server_permissions;

    use super::*;
    use crate::auth::Claims;
    use tempfile::NamedTempFile;

    fn claims(sub: &str, username: &str) -> ClaimsExtractor {
        ClaimsExtractor(Claims {
            sub: sub.to_string(),
            username: username.to_string(),
            exp: usize::MAX,
        })
    }

    /// 构建带真实 schema 的测试床：
    /// - 用户 u-admin（is_admin=1）↔ 成员 am（群主/管理员）
    /// - 用户 u-scoped（is_admin=0）↔ 成员 sm（普通成员）
    /// - 用户 u-alone：无任何群成员身份
    async fn test_state() -> (NamedTempFile, Arc<AppState>) {
        test_state_with_file(NamedTempFile::new().unwrap()).await
    }

    async fn test_state_with_file(file: NamedTempFile) -> (NamedTempFile, Arc<AppState>) {
        crate::db::init_db(file.path()).unwrap();
        let conn = crate::db::open_db(file.path()).unwrap();
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('u-admin','admin_u','x',1,1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('u-scoped','scoped_u','x',1,0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('u-alone','alone_u','x',1,0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind) VALUES('g','g','.','am','am',1,'project')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags,auth_user_id) VALUES('am','g','user','Admin','#000','',1,1,'','u-admin')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags,auth_user_id) VALUES('sm','g','user','Scoped','#000','',1,1,'','u-scoped')",
            [],
        )
        .unwrap();
        drop(conn);

        let (tx, _rx) = broadcast::channel::<String>(32);
        let sched = SchedulerState {
            db_path: file.path().to_path_buf(),
            event_sender: crate::event_sender::EventSender::Web(tx.clone()),
            cancellations: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
            scheduling_groups: Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            live_sessions: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        };
        let state = Arc::new(AppState {
            db_path: file.path().to_path_buf(),
            tx: tx.clone(),
            sched,
            presence: Arc::new(PresenceRegistry::default()),
        });
        (file, state)
    }

    #[tokio::test]
    async fn invite_registration_requires_a_valid_token_even_after_setup() {
        let (file, state) = test_state().await;
        for payload in [
            json!({"username":"uninvited","password":"pw"}),
            json!({"username":"uninvited","password":"pw","inviteToken":"invalid"}),
        ] {
            let input = serde_json::from_value(payload).unwrap();
            let result = register(State(state.clone()), Json(input)).await;
            assert!(matches!(result, Err((StatusCode::FORBIDDEN, _))));
        }
        let c = open_db(file.path()).unwrap();
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM users WHERE username='uninvited'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn invite_issue_rolls_back_unbound_slot_on_write_failure() {
        let (file, state) = test_state().await;
        let c = open_db(file.path()).unwrap();
        c.execute_batch(
            "CREATE TRIGGER stop_invite BEFORE INSERT ON group_invites
                         BEGIN SELECT RAISE(ABORT,'fail'); END;",
        )
        .unwrap();
        let input = serde_json::from_value(json!({
            "groupId":"g","kind":"user","displayName":"Placeholder","roleDescription":"","invite":true
        })).unwrap();
        let result = add_member_web(
            State(state),
            claims("u-admin", "admin_u"),
            Path("g".into()),
            Json(input),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM members WHERE display_name='Placeholder'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn invite_admin_revokes_only_the_matching_slot_and_only_once() {
        let (_file, state) = test_state().await;
        // Construct the real router too, including both member POST paths.
        let _app = build_router(state.clone());
        let issue = |group: &str| {
            let input = serde_json::from_value(json!({
                "groupId":"g","kind":"user","displayName":"Guest","roleDescription":"","invite":true
            }))
            .unwrap();
            add_member_web(
                State(state.clone()),
                claims("u-admin", "admin_u"),
                Path(group.into()),
                Json(input),
            )
        };
        assert!(matches!(
            issue("other").await,
            Err((StatusCode::BAD_REQUEST, _))
        ));
        let Json(link) = issue("g").await.unwrap();
        assert!(link.member.invite_pending);
        assert_eq!(link.invite_expires_at, Some(0));
        let revoke = |actor: &str, group: &str| {
            revoke_invite_web(
                State(state.clone()),
                claims(actor, actor),
                Path((group.into(), link.member.id.clone())),
            )
        };
        assert!(matches!(
            revoke("u-scoped", "g").await,
            Err((StatusCode::FORBIDDEN, _))
        ));
        assert!(matches!(
            revoke("u-admin", "other").await,
            Err((StatusCode::CONFLICT, _))
        ));
        let Json(result) = revoke("u-admin", "g").await.unwrap();
        assert_eq!(result, json!({"revoked":true}));
        assert!(matches!(
            revoke("u-admin", "g").await,
            Err((StatusCode::CONFLICT, _))
        ));
        let token = link.invite_token.unwrap();
        let Json(preview) = preview_invite_web(State(state.clone()), Path(token.clone()))
            .await
            .unwrap();
        assert!(!preview.valid);
        let result =
            accept_invite_web(State(state), claims("u-alone", "alone_u"), Path(token)).await;
        assert!(matches!(result, Err((StatusCode::BAD_REQUEST, _))));
    }

    async fn queue_fixture() -> (NamedTempFile, Arc<AppState>, rusqlite::Connection) {
        let (file, state) = test_state().await;
        // Leave the scheduler occupied so the real handlers can be inspected
        // immediately after commit without starting any external adapters.
        state
            .sched
            .scheduling_groups
            .lock()
            .unwrap()
            .insert("g".into());
        let conn = open_db(&state.db_path).unwrap();
        conn.execute_batch(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin)
             VALUES('u-owner','owner','x',1,0);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
             ('om','g','user','Creator','','',1,'u-owner'),
             ('a','g','agent','A','','',1,NULL),('b','g','agent','B','','',1,NULL);
             UPDATE groups SET owner_member_id='om',admin_member_id='a' WHERE id='g';
             INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES
              ('owned','g','om',NULL,'creator task','completed',1),
              ('mine','g','sm',NULL,'my task','completed',1),
              ('out','g','a','parent','!delegate @B','completed',1);
             INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,output_message_id,created_at) VALUES
              ('other-wait','g','owned','a',NULL,0,'queued',NULL,1),
              ('other-fail','g','owned','b',NULL,0,'failed',NULL,1),
              ('parent','g','mine','a',NULL,0,'completed','out',1),
              ('my-child','g','out','b','parent',1,'queued',NULL,1);"
        ).unwrap();
        for id in ["other-wait", "other-fail", "parent"] {
            crate::db::insert_run_event(&conn, id, "user_dispatch", "{}").unwrap();
        }
        crate::db::insert_run_event(&conn, "my-child", "delegated", r#"{"userRunId":"parent"}"#)
            .unwrap();
        crate::db::insert_run_event(&conn, "other-fail", "queue_pending", "{}").unwrap();
        (file, state, conn)
    }

    async fn version_fixture() -> (NamedTempFile, Arc<AppState>, rusqlite::Connection) {
        let fixture = queue_fixture().await;
        fixture
            .2
            .execute_batch(
                "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
             VALUES ('v','g','v1','draft','planning',1,1)",
            )
            .unwrap();
        fixture
    }

    fn git_fixture(conn: &rusqlite::Connection) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            // Keep inherited repository, hook and signing settings out of this fixture.
            let mut command = std::process::Command::new("git");
            command
                .env_clear()
                .env("PATH", std::env::var_os("PATH").unwrap());
            #[cfg(windows)]
            command.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
            assert!(command
                .current_dir(folder.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env(
                    "GIT_CONFIG_GLOBAL",
                    if cfg!(windows) { "NUL" } else { "/dev/null" }
                )
                .env("GIT_ALLOW_PROTOCOL", "")
                .args(args)
                .status()
                .unwrap()
                .success())
        };
        git(&["init", "-q", "--template=", "-b", "main"]);
        git(&[
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.test",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "--allow-empty",
            "-qm",
            "one",
        ]);
        conn.execute(
            "UPDATE groups SET workspace_path=?1 WHERE id='g'",
            [folder.path().to_str().unwrap()],
        )
        .unwrap();
        folder
    }

    #[tokio::test]
    async fn web_agent_git_waits_for_a_manager_when_the_runner_is_unavailable() {
        // No CLI is started. The real dispatch, approval, operation and HTTP
        // handlers share a temporary database. Only the final answer is supplied.
        let (file, state, mut c) = version_fixture().await;
        let repo = git_fixture(&c);
        c.execute_batch(
            "DELETE FROM task_runs;
            INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
            VALUES('b','codex','ready',1);",
        )
        .unwrap();
        let run = crate::groups::dispatch::send(
            &mut c,
            "g",
            "om",
            "create a local branch".into(),
            &["b".into()],
            Some("u-owner"),
        )
        .unwrap()
        .result
        .run_ids
        .remove(0);
        c.execute("INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
            VALUES('cli-final','g','b',?1,?2,'streaming',2)",
            rusqlite::params![run, r#"!git {"action":"branch","name":"manager-local"}"#]).unwrap();
        c.execute(
            "UPDATE task_runs SET status='running',output_message_id='cli-final' WHERE id=?1",
            [&run],
        )
        .unwrap();
        crate::groups::completion::finish(&mut c, &run)
            .unwrap()
            .unwrap();

        let list = |user| {
            list_agent_git_actions_web(State(state.clone()), claims(user, user), Path("g".into()))
        };
        let queued = list("u-owner").await.unwrap().0;
        assert_eq!(queued.items.len(), 1);
        let item = &queued.items[0];
        assert_eq!(item.status, "queued");
        assert_eq!(item.action, "branch");
        assert_eq!(item.run_id, run);
        assert!(git_actions::wakeups(&c, true)
            .unwrap()
            .contains(&"g".to_owned()));
        assert!(git_actions::wakeups(&c, false).unwrap().is_empty());
        assert!(git_actions::claim(&mut c, "g", false).unwrap().is_none());
        let job = git_actions::claim(&mut c, "g", true)
            .unwrap()
            .expect("one authorized Git action");
        assert!(git_actions::claim(&mut c, "g", true).unwrap().is_none());
        git_actions::execute(file.path(), job).await.unwrap();
        assert!(!repo.path().join(".git/refs/heads/manager-local").exists());

        drop(c);
        let c = open_db(file.path()).unwrap();
        crate::groups::queue_lifecycle::recover(&c).unwrap();
        let failed = list("u-scoped").await.unwrap().0;
        assert!(!failed.can_manage);
        // Every failure gets a new decision ticket. Requests built against
        // the old queued view cannot skip a later failure.
        assert_ne!(failed.items[0].id, item.id);
        assert_eq!(failed.items[0].run_id, run);
        assert_eq!(failed.items[0].status, "failed");
        assert!(!failed.items[0].reason.is_empty());
        let mut events = state.tx.subscribe();
        let skip = |user, id: &str| {
            decide_agent_git_action_web(
                State(state.clone()),
                claims(user, user),
                Path(("g".into(), id.into())),
                Json(AgentGitDecision {
                    decision: "skip".into(),
                }),
            )
        };
        let ticket = &failed.items[0].id;
        assert_eq!(
            skip("u-owner", &item.id).await.unwrap_err().0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            skip("u-scoped", ticket).await.unwrap_err().0,
            StatusCode::FORBIDDEN
        );
        assert!(events.try_recv().is_err());
        let decided = skip("u-owner", ticket).await.unwrap().0;
        assert_eq!(decided.items[0].status, "skipped");
        assert!(events.try_recv().unwrap().contains("refresh"));
        assert!(skip("u-admin", ticket).await.is_err());
        assert!(events.try_recv().is_err());
        assert!(!repo.path().join(".git/refs/heads/manager-local").exists());
    }

    #[tokio::test]
    async fn agent_git_actions_require_membership_and_a_separate_management_decision() {
        let (_file, state, _c) = version_fixture().await;
        let list = |user| {
            list_agent_git_actions_web(State(state.clone()), claims(user, user), Path("g".into()))
        };
        let decide = |user| {
            decide_agent_git_action_web(
                State(state.clone()),
                claims(user, user),
                Path(("g".into(), "not-an-operation".into())),
                Json(AgentGitDecision {
                    decision: "skip".into(),
                }),
            )
        };
        let mut events = state.tx.subscribe();
        assert_eq!(list("u-alone").await.unwrap_err().0, StatusCode::FORBIDDEN);
        let member = list("u-scoped").await.unwrap().0;
        assert!(!member.can_manage);
        assert!(member.items.is_empty());
        for user in ["u-alone", "u-scoped"] {
            assert_eq!(decide(user).await.unwrap_err().0, StatusCode::FORBIDDEN);
        }
        for user in ["u-owner", "u-admin"] {
            assert!(list(user).await.unwrap().0.can_manage);
            assert_eq!(decide(user).await.unwrap_err().0, StatusCode::NOT_FOUND);
        }
        assert!(events.try_recv().is_err());
    }

    #[tokio::test]
    async fn waiting_requests_are_private_even_from_platform_admins_and_emit_once() {
        let (_file, state, conn) = version_fixture().await;
        conn.execute_batch("DELETE FROM task_runs; UPDATE project_versions SET status='released',released_at=2 WHERE id='v';").unwrap();
        let mut events = state.tx.subscribe();
        let group = || Path("g".to_string());
        let input = || {
            Json(waiting::Input {
                sender_member_id: "sm".into(),
                content: "private pending fix".into(),
                mention_member_ids: vec!["b".into(), "a".into()],
            })
        };
        let save = |who: &'static str| {
            save_waiting_request_web(State(state.clone()), claims(who, who), group(), input())
        };
        let list = |who: &'static str| {
            list_waiting_requests_web(State(state.clone()), claims(who, who), group())
        };
        assert_eq!(save("u-admin").await.unwrap_err().0, StatusCode::FORBIDDEN);
        let stored = save("u-scoped").await.unwrap().0;
        assert_eq!(stored.target_member_ids, ["b", "a"]);
        assert_eq!(list("u-scoped").await.unwrap().0[0].id, stored.id);
        assert!(list("u-admin").await.unwrap().0.is_empty());
        assert!(list("u-owner").await.unwrap().0.is_empty());
        assert_eq!(list("u-alone").await.unwrap_err().0, StatusCode::FORBIDDEN);
        let entry = || Path(("g".to_string(), stored.id.clone()));
        let admin = || claims("u-admin", "admin");
        assert_eq!(
            remove_waiting_request_web(State(state.clone()), admin(), entry())
                .await
                .unwrap_err()
                .0,
            StatusCode::NOT_FOUND
        );
        let send = |who: &'static str, version_id: &str| {
            send_waiting_request_web(
                State(state.clone()),
                claims(who, who),
                entry(),
                Json(SendWaitingInput {
                    version_id: version_id.to_owned(),
                }),
            )
        };
        assert_eq!(
            send("u-scoped", "v").await.unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        conn.execute(
            "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
                    VALUES('next','g','v2','draft','planning',3,3)",
            [],
        )
        .unwrap();
        assert_eq!(
            send("u-admin", "next").await.unwrap_err().0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            send("u-scoped", "v").await.unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        assert!(events.try_recv().is_err());
        let sent = send("u-scoped", "next").await.unwrap().0;
        let run_ids = sent["runIds"].as_array().unwrap();
        assert_eq!(run_ids.len(), 2);
        assert!(events.try_recv().unwrap().contains("message_created"));
        assert_eq!(
            send("u-scoped", "next").await.unwrap_err().0,
            StatusCode::NOT_FOUND
        );
        assert!(events.try_recv().is_err());
        assert!(list("u-scoped").await.unwrap().0.is_empty());
        let group = group_state(&conn, "g").unwrap();
        for (id, target) in run_ids.iter().zip(["b", "a"]) {
            let run = id.as_str().unwrap();
            assert_eq!(group.version_bindings[run], "next");
            assert_eq!(
                group
                    .runs
                    .iter()
                    .find(|r| r.id == run)
                    .unwrap()
                    .agent_member_id,
                target
            );
        }
        assert_eq!(
            group
                .messages
                .iter()
                .filter(|m| m.content == "private pending fix")
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn bound_release_cannot_bypass_preview_or_reuse_another_managers_choice() {
        let (_file, state, mut conn) = version_fixture().await;
        let _repo = git_fixture(&conn);
        let desktop = crate::workflow::access::Versions {
            path: &state.db_path,
            user: None,
        };
        let binding = desktop.preview_git("v", "branch", "main").await.unwrap();
        desktop.set_git("v", Some(binding)).await.unwrap();
        conn.execute(
            "UPDATE project_versions SET status='awaiting_release' WHERE id='v'",
            [],
        )
        .unwrap();
        crate::workflow::acceptance::approve_fixture(&mut conn, "v", "om");
        let manager = || claims("u-owner", "owner");
        let old = release_version_web(
            State(state.clone()),
            manager(),
            Path("v".into()),
            Json(ReleaseBody { git_tag: None }),
        )
        .await;
        assert_eq!(old.unwrap_err().0, StatusCode::BAD_REQUEST);
        let preview = |user, mode: &str| {
            preview_git_release_web(
                State(state.clone()),
                user,
                Path("v".into()),
                Json(GitReleaseMode { mode: mode.into() }),
            )
        };
        let confirm = |user, id: &str| {
            confirm_git_release_web(
                State(state.clone()),
                user,
                Path("v".into()),
                Json(GitReleaseConfirmation {
                    preview_id: id.into(),
                }),
            )
        };
        let guest = || claims("u-scoped", "guest");
        for mode in ["panel", "workspace"] {
            assert_eq!(
                preview(guest(), mode).await.unwrap_err().0,
                StatusCode::FORBIDDEN
            );
        }
        assert_eq!(
            recover_git_release_web(State(state.clone()), guest(), Path("v".into()))
                .await
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            preview(manager(), "push").await.unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        // No Runner authorization in the fixture. The server may never use the host Git.
        assert!(preview(manager(), "commit").await.is_err());
        assert_eq!(
            preview(manager(), "workspace").await.unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
        let preview = preview(manager(), "panel").await.unwrap().0;
        assert!(preview.files.is_empty());
        assert_eq!(preview.mode, "panel");
        let id = &preview.preview_id;
        assert_eq!(
            confirm(guest(), id).await.unwrap_err().0,
            StatusCode::FORBIDDEN
        );
        assert!(confirm(claims("u-admin", "admin"), id).await.is_err());
        assert!(confirm(manager(), "forged").await.is_err());
        assert_eq!(
            crate::workflow::get_version(&conn, "v").unwrap().status,
            "awaiting_release"
        );
        assert_eq!(confirm(manager(), id).await.unwrap().0.status, "released");
        assert!(confirm(manager(), id).await.is_err());
        let board = desktop.board("g").await.unwrap();
        let receipt = &board.git_releases["v"];
        assert_eq!(receipt.status, "released");
        assert_eq!(receipt.mode, "panel");
        assert!(receipt.commit.is_none());
    }

    #[tokio::test]
    async fn version_preview_requires_authority_and_an_explicit_confirmation() {
        let (_file, state, mut conn) = version_fixture().await;
        let _repo = git_fixture(&conn);
        let invite = || claims("u-scoped", "guest");
        let git = || {
            Json(GitReference {
                kind: "branch".into(),
                value: "main".into(),
            })
        };
        let err = preview_version_git_web(State(state.clone()), invite(), Path("v".into()), git())
            .await
            .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
        let err = accept_version_suggestion_web(
            State(state.clone()),
            invite(),
            Path(("g".into(), "other".into())),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
        assert!(serde_json::from_value::<GitConfirmation>(json!({})).is_err());
        let err = set_version_git_web(
            State(state.clone()),
            invite(),
            Path("v".into()),
            Json(GitConfirmation {
                binding: serde_json::Value::Null,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::FORBIDDEN);
        let desktop = crate::workflow::access::Versions {
            path: &state.db_path,
            user: None,
        };
        let preview = desktop.preview_git("v", "branch", "main").await.unwrap();
        let value = serde_json::to_value(&preview).unwrap();
        assert!(value["previewId"].is_string());
        let preview: crate::workflow::git_access::Preview =
            serde_json::from_value(value.clone()).unwrap();
        assert!(crate::workflow::get_version(&conn, "v")
            .unwrap()
            .git_sha
            .is_none());
        let err = set_version_git_web(
            State(state.clone()),
            claims("u-owner", "owner"),
            Path("v".into()),
            Json(GitConfirmation { binding: value }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        let mut forged = preview.clone();
        forged.binding.sha = "0".repeat(40);
        assert!(desktop.set_git("v", Some(forged)).await.is_err());
        let saved = desktop.set_git("v", Some(preview.clone())).await.unwrap();
        assert_eq!(saved.git_sha.as_deref(), Some(preview.binding.sha.as_str()));
        assert_eq!(
            desktop.board("g").await.unwrap().git_bindings["v"],
            preview.binding
        );
        assert!(desktop.set_git("v", Some(preview)).await.is_err());
        conn.execute(
            "UPDATE project_versions SET status='awaiting_release' WHERE id='v'",
            [],
        )
        .unwrap();
        assert!(desktop
            .release("v", None, Some("unexpected".into()))
            .is_err());
        let unlinked = desktop.set_git("v", None).await.unwrap();
        assert!(unlinked.git_sha.is_none());
        assert!(desktop.board("g").await.unwrap().git_bindings.is_empty());
        assert!(desktop.release("v", None, None).is_err());
        crate::workflow::acceptance::approve_fixture(&mut conn, "v", "om");
        let pending = desktop.preview_git("v", "branch", "main").await.unwrap();
        desktop.release("v", None, None).unwrap();
        assert!(desktop.set_git("v", Some(pending)).await.is_err());
        assert!(desktop.set_git("v", None).await.is_err());
    }

    #[tokio::test]
    async fn version_preview_rechecks_workspace_and_commit_before_saving() {
        let (_file, state, conn) = version_fixture().await;
        let folder = git_fixture(&conn);
        let desktop = crate::workflow::access::Versions {
            path: &state.db_path,
            user: None,
        };
        let preview = desktop.preview_git("v", "branch", "main").await.unwrap();
        assert!(std::process::Command::new("git")
            .current_dir(folder.path())
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.test",
                "-c",
                "commit.gpgSign=false",
                "commit",
                "--allow-empty",
                "-qm",
                "two"
            ])
            .status()
            .unwrap()
            .success());
        assert!(desktop.set_git("v", Some(preview)).await.is_err());
        let latest = desktop.preview_git("v", "branch", "main").await.unwrap();
        // Keep the very same commit accessible at a different workspace path.
        let moved = tempfile::tempdir().unwrap();
        let other = moved.path();
        std::fs::rename(folder.path().join(".git"), other.join(".git")).unwrap();
        conn.execute(
            "UPDATE groups SET workspace_path=?1 WHERE id='g'",
            [other.to_str().unwrap()],
        )
        .unwrap();
        assert!(desktop.set_git("v", Some(latest)).await.is_err());
        assert!(crate::workflow::get_version(&conn, "v")
            .unwrap()
            .git_sha
            .is_none());
    }

    #[tokio::test]
    async fn version_web_board_and_import_never_open_the_host_repository() {
        let (_file, state, conn) = version_fixture().await;
        let workspace = tempfile::tempdir().unwrap();
        assert!(std::process::Command::new("git")
            .current_dir(workspace.path())
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success());
        conn.execute(
            "UPDATE groups SET workspace_path=?1 WHERE id='g'",
            [workspace.path().to_str().unwrap()],
        )
        .unwrap();
        let claims = || claims("u-owner", "owner");
        let board = version_board_web(State(state.clone()), claims(), Path("g".into()))
            .await
            .unwrap()
            .0;
        assert!(
            !board.git.is_git_repo,
            "Web read a local repository with no Runner grant"
        );
        assert!(board.git.error.is_some());
        assert!(board.can_manage);
        conn.execute(
            "UPDATE project_versions SET status='released', released_at=2 WHERE id='v'",
            [],
        )
        .unwrap();
        let input = serde_json::from_value(json!({"groupId":"g","mode":"import"})).unwrap();
        let err = create_version_web(State(state), claims(), Json(input))
            .await
            .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert_eq!(crate::workflow::list_versions(&conn, "g").unwrap().len(), 1);
    }

    #[tokio::test]
    async fn version_kickoff_rejects_an_impersonated_sender_before_any_write() {
        let (_file, state, conn) = version_fixture().await;
        for sender in ["a", "sm", "am", ""] {
            let error = start_ask_web(
                State(state.clone()),
                claims("u-owner", "owner"),
                Path("v".into()),
                Json(StartAskBody {
                    sender_member_id: sender.into(),
                }),
            )
            .await
            .unwrap_err();
            assert_eq!(error.0, StatusCode::FORBIDDEN);
            assert_eq!(
                crate::workflow::get_version(&conn, "v").unwrap().status,
                "planning"
            );
        }
    }

    #[tokio::test]
    async fn version_kickoff_reverts_status_and_message_if_enqueue_fails() {
        let (_file, state, conn) = version_fixture().await;
        conn.execute_batch(
            "CREATE TRIGGER fail_run BEFORE INSERT ON task_runs
            BEGIN SELECT RAISE(ABORT,'enqueue failed'); END",
        )
        .unwrap();
        let error = start_ask_web(
            State(state),
            claims("u-owner", "owner"),
            Path("v".into()),
            Json(StartAskBody {
                sender_member_id: "om".into(),
            }),
        )
        .await
        .unwrap_err();
        assert!(error.1.contains("enqueue failed"), "{error:?}");
        assert_eq!(
            crate::workflow::get_version(&conn, "v").unwrap().status,
            "planning"
        );
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM messages WHERE group_id='g'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            3
        );
    }

    #[tokio::test]
    async fn version_authorization_is_scoped_to_real_humans_across_transports() {
        let (_file, state, conn) = version_fixture().await;
        conn.execute_batch("UPDATE groups SET workspace_path='' WHERE id='g';
          INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
          VALUES('h','private','.','other',1,'project');
          INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
          VALUES ('old','g','v2','draft','planning',2,2),('foreign','h','v3','draft','planning',1,1)").unwrap();
        let desktop = crate::workflow::access::Versions {
            path: &state.db_path,
            user: None,
        };
        for id in ["a", "om", "am", "sm"] {
            assert!(desktop.cancel("v", Some(id)).is_err());
        }
        for (who, allowed) in [("u-admin", true), ("u-owner", true), ("u-scoped", false)] {
            let board =
                version_board_web(State(state.clone()), claims(who, "me"), Path("g".into()))
                    .await
                    .unwrap()
                    .0;
            assert_eq!(board.can_manage, allowed);
            assert!(board.active_version_id.is_none());
            assert_eq!(board.conflict_version_ids.len(), 2);
        }
        for (user, version, status) in [
            ("u-scoped", "v", StatusCode::FORBIDDEN),
            ("u-alone", "v", StatusCode::FORBIDDEN),
            ("u-owner", "foreign", StatusCode::BAD_REQUEST),
            ("u-admin", "foreign", StatusCode::BAD_REQUEST),
        ] {
            let err = select_current_version_web(
                State(state.clone()),
                claims(user, "me"),
                Path(("g".into(), version.into())),
            )
            .await
            .unwrap_err();
            assert_eq!(err.0, status);
        }
        let selected = select_current_version_web(
            State(state.clone()),
            claims("u-owner", "owner"),
            Path(("g".into(), "v".into())),
        )
        .await
        .unwrap();
        assert_eq!(selected.0.id, "v");
        assert!(desktop.pause("old").is_err());
        assert!(desktop.pause("v").is_ok());
        let error = cancel_ask_web(
            State(state.clone()),
            claims("u-scoped", "scoped"),
            Path("v".into()),
        )
        .await
        .unwrap_err();
        assert_eq!(error.0, StatusCode::FORBIDDEN);
        conn.execute("UPDATE members SET roster_hidden=1 WHERE id='om'", [])
            .unwrap();
        let error = cancel_ask_web(State(state), claims("u-owner", "owner"), Path("v".into()))
            .await
            .unwrap_err();
        assert_eq!(error.0, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn version_board_does_not_disclose_uninvited_projects_in_the_same_folder() {
        let (_file, state, conn) = version_fixture().await;
        let folder = tempfile::tempdir().unwrap();
        conn.execute(
            "UPDATE groups SET workspace_path=?1 WHERE id='g'",
            [folder.path().to_str().unwrap()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
          SELECT 'h','private',workspace_path,'other',1,'project' FROM groups WHERE id='g'",
            [],
        )
        .unwrap();
        for (who, expected) in [
            ("u-scoped", vec![]),
            ("u-owner", vec![]),
            ("u-admin", vec!["private"]),
        ] {
            let board =
                version_board_web(State(state.clone()), claims(who, "me"), Path("g".into()))
                    .await
                    .unwrap()
                    .0;
            assert_eq!(board.workspace_shared_with, expected);
        }
    }

    #[tokio::test]
    async fn version_ask_tracks_the_human_actor_and_cannot_be_approved_mid_turn() {
        let (_file, state, conn) = version_fixture().await;
        let owner = || claims("u-owner", "owner");
        let id = || Path("v".into());
        let input = || Json(crate::workflow::ApproveWavesInput { waves: vec![] });
        conn.execute(
            "UPDATE project_versions SET what='existing plan' WHERE id='v'",
            [],
        )
        .unwrap();
        let _ = start_ask_web(
            State(state.clone()),
            owner(),
            id(),
            Json(StartAskBody {
                sender_member_id: "om".into(),
            }),
        )
        .await
        .unwrap();
        let board = version_board_web(State(state.clone()), owner(), Path("g".into()))
            .await
            .unwrap();
        let data = serde_json::to_value(board.0).unwrap();
        assert_eq!(data["clarification"]["requesterMemberId"], "om");
        assert_eq!(data["clarification"]["adminMemberId"], "a");
        assert_eq!(data["clarification"]["versionId"], "v");
        let denied = approve_waves_web(State(state.clone()), owner(), id(), input())
            .await
            .unwrap_err();
        assert_eq!(denied.0, StatusCode::BAD_REQUEST);
        let denied = cancel_ask_web(State(state.clone()), claims("u-scoped", "guest"), id())
            .await
            .unwrap_err();
        assert_eq!(denied.0, StatusCode::FORBIDDEN);
        let duplicate = start_ask_web(
            State(state.clone()),
            owner(),
            id(),
            Json(StartAskBody {
                sender_member_id: "om".into(),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(duplicate.0, StatusCode::BAD_REQUEST);
        assert!(crate::workflow::list_waves(&conn, "v").unwrap().is_empty());
    }

    #[tokio::test]
    async fn version_approval_requires_content_and_never_replaces_progress() {
        let (_file, state, conn) = version_fixture().await;
        let owner = || claims("u-owner", "owner");
        let id = || Path("v".into());
        let approve = || {
            approve_waves_web(
                State(state.clone()),
                owner(),
                id(),
                Json(crate::workflow::ApproveWavesInput { waves: vec![] }),
            )
        };
        assert_eq!(approve().await.unwrap_err().0, StatusCode::BAD_REQUEST);
        let edit = |body| {
            update_version_roadmap_web(
                State(state.clone()),
                owner(),
                id(),
                Json(serde_json::from_value(body).unwrap()),
            )
        };
        assert_eq!(
            edit(json!({"what":"stale","reviewedDraftRunId":"stale-id"}))
                .await
                .unwrap_err()
                .0,
            StatusCode::BAD_REQUEST
        );
        let _ = edit(json!({"what":"first"})).await.unwrap();
        assert_eq!(
            crate::workflow::get_version(&conn, "v").unwrap().status,
            "planning"
        );
        let approved = approve().await.unwrap().0;
        assert_eq!(approved["version"]["status"], "ready");
        let first = approved["waves"][0]["id"].as_str().unwrap();
        assert_eq!(approve().await.unwrap_err().0, StatusCode::BAD_REQUEST);
        let _ = edit(json!({"what":"second"})).await.unwrap();
        assert_eq!(
            crate::workflow::get_version(&conn, "v").unwrap().status,
            "ready"
        );
        assert_eq!(
            crate::workflow::list_waves(&conn, "v").unwrap()[0].id,
            first
        );
    }

    #[tokio::test]
    async fn version_acceptance_rejects_impersonation_and_invalidates_on_git_changes() {
        let (_file, state, mut conn) = version_fixture().await;
        conn.execute(
            "UPDATE project_versions SET status='awaiting_release' WHERE id='v'",
            [],
        )
        .unwrap();
        let request = |user: &'static str, member: &'static str| {
            decide_version_acceptance_web(
                State(state.clone()),
                claims(user, user),
                Path("v".into()),
                Json(crate::workflow::access::AcceptanceInput {
                    action: "recheck".into(),
                    sender_member_id: member.into(),
                    report_id: None,
                    reason: None,
                }),
            )
        };
        for (user, member) in [("u-scoped", "sm"), ("u-admin", "om"), ("u-owner", "am")] {
            assert_eq!(
                request(user, member).await.unwrap_err().0,
                StatusCode::FORBIDDEN
            );
        }
        let owner = crate::workflow::access::Versions {
            path: &state.db_path,
            user: Some("u-owner"),
        };
        assert!(owner.board("g").await.unwrap().acceptance.is_empty());
        assert!(owner.release("v", Some("om"), None).is_err());
        crate::workflow::acceptance::approve_fixture(&mut conn, "v", "om");
        let before = owner.board("g").await.unwrap().acceptance;
        assert_eq!(before[0].status, "approved");
        conn.execute(
            "UPDATE project_versions SET git_sha='changed' WHERE id='v'",
            [],
        )
        .unwrap();
        let after = owner.board("g").await.unwrap().acceptance;
        assert_eq!(after[0].status, "stale");
        assert_eq!(after[0].report_id, before[0].report_id);
        assert!(owner.release("v", Some("om"), None).is_err());
    }

    #[tokio::test]
    async fn version_planning_obeys_pause_and_cannot_be_reassigned_or_advanced_by_hand() {
        use crate::groups::queue;
        let (_file, state, conn) = version_fixture().await;
        let actor = || claims("u-owner", "owner");
        let id = || Path("v".to_string());
        conn.execute_batch(
            "DELETE FROM task_runs; UPDATE project_versions SET what='test plan' WHERE id='v';",
        )
        .unwrap();
        let approved = approve_waves_web(
            State(state.clone()),
            actor(),
            id(),
            Json(crate::workflow::ApproveWavesInput { waves: vec![] }),
        )
        .await
        .unwrap()
        .0;
        let wave = approved["waves"][0]["id"].as_str().unwrap();
        let play = || {
            play_version_web(
                State(state.clone()),
                actor(),
                id(),
                Json(WavePlayBody {
                    sender_member_id: "om".into(),
                }),
            )
        };
        let run = play().await.unwrap().0["runId"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(play().await.unwrap_err().0, StatusCode::BAD_REQUEST);
        assert_eq!(
            advance_wave_web(State(state.clone()), actor(), Path(wave.to_string()))
                .await
                .unwrap_err()
                .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(queue::requester(&conn, &run).unwrap(), "om");
        assert_eq!(queue::next(&conn, "g").unwrap().unwrap().0, run);
        let _ = pause_version_web(State(state.clone()), actor(), id())
            .await
            .unwrap();
        assert!(queue::next(&conn, "g").unwrap().is_none());
        let other = crate::db::create_task_run(&conn, "g", "mine", "b", None, 0).unwrap();
        crate::db::insert_run_event(&conn, &other, "user_dispatch", "{}").unwrap();
        assert_eq!(queue::next(&conn, "g").unwrap().unwrap().0, other);
        assert_eq!(play().await.unwrap().0["runId"], run);
        assert_eq!(queue::next(&conn, "g").unwrap().unwrap().0, run);
        assert_eq!(queue::snapshot(&conn, "g").unwrap().waiting.len(), 2);
        conn.execute("UPDATE task_runs SET status='failed' WHERE id=?1", [&run])
            .unwrap();
        crate::db::insert_run_event(&conn, &run, "queue_pending", "{}").unwrap();
        let retry = queue::QueueAction {
            action: "retry".into(),
            group_id: "g".into(),
            run_id: Some(run.clone()),
            agent_member_id: Some("b".into()),
            ..Default::default()
        };
        assert!(queue::apply(&conn, &retry).is_err());
        let _ = queue::apply(
            &conn,
            &queue::QueueAction {
                action: "skip".into(),
                agent_member_id: None,
                ..retry
            },
        )
        .unwrap();
        assert_eq!(
            crate::workflow::get_wave(&conn, wave).unwrap().play_state,
            "paused"
        );
        assert_eq!(queue::next(&conn, "g").unwrap().unwrap().0, other);
    }

    #[tokio::test]
    async fn version_kickoff_binds_ask_and_wave_and_prevents_premature_release() {
        let (_file, state, conn) = version_fixture().await;
        let actor = || claims("u-admin", "admin");
        let id = || Path("v".to_string());
        let ask = start_ask_web(
            State(state.clone()),
            actor(),
            id(),
            Json(StartAskBody {
                sender_member_id: "am".into(),
            }),
        )
        .await
        .unwrap()
        .0;
        let ask = ask["runId"].as_str().unwrap();
        assert_eq!(group_state(&conn, "g").unwrap().version_bindings[ask], "v");
        conn.execute("UPDATE task_runs SET status='completed' WHERE id=?1", [ask])
            .unwrap();
        let _ = cancel_ask_web(State(state.clone()), actor(), id())
            .await
            .unwrap();
        let _ = update_version_roadmap_web(
            State(state.clone()),
            actor(),
            id(),
            Json(serde_json::from_value(json!({"what":"verified release plan"})).unwrap()),
        )
        .await
        .unwrap();
        let _ = approve_waves_web(
            State(state.clone()),
            actor(),
            id(),
            Json(crate::workflow::ApproveWavesInput { waves: vec![] }),
        )
        .await
        .unwrap();
        let wave = play_version_web(
            State(state.clone()),
            actor(),
            id(),
            Json(WavePlayBody {
                sender_member_id: "am".into(),
            }),
        )
        .await
        .unwrap()
        .0;
        let run = wave["runId"].as_str().unwrap();
        assert_eq!(group_state(&conn, "g").unwrap().version_bindings[run], "v");
        conn.execute(
            "UPDATE project_versions SET status='awaiting_release' WHERE id='v'",
            [],
        )
        .unwrap();
        let err = release_version_web(
            State(state),
            actor(),
            id(),
            Json(ReleaseBody { git_tag: None }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert_eq!(
            crate::workflow::get_version(&conn, "v").unwrap().status,
            "awaiting_release"
        );
    }

    #[tokio::test]
    async fn queue_member_cannot_release_another_requesters_review() {
        let (_file, state, conn) = queue_fixture().await;
        conn.execute("UPDATE task_runs SET status='awaiting_review',review_status='pending' WHERE id='other-wait'", []).unwrap();
        let review = |user| {
            set_run_review_web(
                State(state.clone()),
                claims(user, "user"),
                Path("other-wait".into()),
                Json(SetRunReviewBody {
                    decision: "rejected".into(),
                }),
            )
        };
        assert!(matches!(
            review("u-scoped").await,
            Err((StatusCode::FORBIDDEN, _))
        ));
        assert!(review("u-owner").await.is_ok());
    }

    #[tokio::test]
    async fn rules_legacy_announcement_only_creator_writes() {
        let (_file, state, conn) = queue_fixture().await;
        let set = |user| {
            put_announcement_web(
                State(state.clone()),
                claims(user, "user"),
                Path("g".into()),
                Json(AnnouncementBody {
                    announcement: "private rules".into(),
                }),
            )
        };
        for user in ["u-scoped", "u-admin", "u-alone"] {
            assert!(
                matches!(set(user).await, Err((StatusCode::FORBIDDEN, _))),
                "unexpected announcement access: {user}"
            );
        }
        let Json(group) = set("u-owner").await.unwrap();
        assert_eq!(group.announcement, "private rules");
        assert_eq!(
            db_get_group(&conn, "g").unwrap().announcement,
            "private rules"
        );
    }

    #[tokio::test]
    async fn rules_workspace_cannot_be_redirected_by_an_unrelated_user() {
        let (_file, state, conn) = queue_fixture().await;
        let path = tempfile::tempdir().unwrap();
        for user in ["u-scoped", "u-alone"] {
            let response = put_workspace_web(
                State(state.clone()),
                claims(user, "user"),
                Path("g".into()),
                Json(WorkspaceBody {
                    workspace_path: path.path().to_string_lossy().into_owned(),
                }),
            )
            .await;
            assert!(matches!(response, Err((StatusCode::FORBIDDEN, _))));
        }
        assert_eq!(db_get_group(&conn, "g").unwrap().workspace_path, ".");
    }

    #[tokio::test]
    async fn rules_web_scopes_legacy_and_structured_endpoints() {
        let (_file, state, conn) = queue_fixture().await;
        let read =
            |user| get_rules_web(State(state.clone()), claims(user, "user"), Path("g".into()));
        assert!(matches!(
            read("u-alone").await,
            Err((StatusCode::FORBIDDEN, _))
        ));
        assert!(matches!(
            get_announcement_web(
                State(state.clone()),
                claims("u-alone", "user"),
                Path("g".into())
            )
            .await,
            Err((StatusCode::FORBIDDEN, _))
        ));
        let set = |user, id: &str| {
            set_rules_web(
                State(state.clone()),
                claims(user, "user"),
                Path("g".into()),
                Json(RuleConfig {
                    group_id: id.to_string(),
                    conflict_keywords: vec!["task".into()],
                    ..Default::default()
                }),
            )
        };
        for user in ["u-scoped", "u-admin"] {
            assert!(!read(user).await.unwrap().0.can_edit);
            assert!(matches!(
                set(user, "g").await,
                Err((StatusCode::FORBIDDEN, _))
            ));
        }
        assert!(matches!(
            set("u-owner", "another").await,
            Err((StatusCode::BAD_REQUEST, _))
        ));
        assert!(set("u-owner", "g").await.unwrap().0.can_edit);
        let _ = put_announcement_web(
            State(state.clone()),
            claims("u-owner", "user"),
            Path("g".into()),
            Json(AnnouncementBody {
                announcement: "new".into(),
            }),
        )
        .await
        .unwrap();
        let fields = read("u-scoped").await.unwrap().0.config;
        assert_eq!(fields.announcement, "new");
        assert_eq!(fields.conflict_keywords, ["task"]);
        assert!(!crate::groups::rule_conflicts::prepare(&conn, "g", "other-wait").unwrap());
        let allow = json!({"groupId":"g","runId":"other-wait","action":"allow_conflict"});
        for user in ["u-scoped", "u-admin"] {
            assert_eq!(
                queue_request(&state, user, allow.clone())
                    .await
                    .unwrap_err()
                    .0,
                StatusCode::FORBIDDEN
            );
        }
        let new = queue_request(&state, "u-owner", allow.clone())
            .await
            .unwrap()
            .unwrap();
        assert!(queue_request(&state, "u-owner", allow).await.is_err());
        assert!(crate::groups::rule_conflicts::prepare(&conn, "g", &new).unwrap());
        assert_eq!(conn.query_row("SELECT json_extract(payload,'$.userId') FROM run_events WHERE run_id='other-wait' AND kind='queue_resolved'",[],|r|r.get::<_,String>(0)).unwrap(),"u-owner");
    }

    #[tokio::test]
    async fn rules_requester_can_revise_or_cancel_but_cannot_grant_an_exception() {
        let (_file, state, conn) = queue_fixture().await;
        rules::save(
            &conn,
            Some("u-owner"),
            &RuleConfig {
                group_id: "g".into(),
                conflict_keywords: vec!["task".into()],
                ..Default::default()
            },
        )
        .unwrap();
        conn.execute(
            "UPDATE task_runs SET root_message_id='mine' WHERE id='other-wait'",
            [],
        )
        .unwrap();
        assert!(!crate::groups::rule_conflicts::prepare(&conn, "g", "other-wait").unwrap());
        let act = |id: &str, action: &str| json!({"groupId":"g","runId":id,"action":action});
        assert_eq!(
            queue_request(&state, "u-scoped", act("other-wait", "allow_conflict"))
                .await
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
        let mut revise = act("other-wait", "revise_conflict");
        revise["instruction"] = json!("still a task");
        let new = queue_request(&state, "u-scoped", revise)
            .await
            .unwrap()
            .unwrap();
        assert!(!crate::groups::rule_conflicts::prepare(&conn, "g", &new).unwrap());
        assert!(
            queue_request(&state, "u-scoped", act(&new, "cancel_conflict"))
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(
            conn.query_row("SELECT status FROM task_runs WHERE id=?1", [new], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "cancelled"
        );
    }

    #[tokio::test]
    async fn delivery_uses_the_runs_owning_group_and_follows_removal() {
        let (_file, state, conn) = queue_fixture().await;
        let get = |user, run: &str| {
            get_run_delivery_web(
                State(state.clone()),
                claims(user, "viewer"),
                Path(run.into()),
            )
        };
        assert!(matches!(
            get("u-alone", "parent").await,
            Err((StatusCode::FORBIDDEN, _))
        ));
        assert!(matches!(
            get("u-scoped", "unknown").await,
            Err((StatusCode::NOT_FOUND, _))
        ));
        assert!(get("u-scoped", "parent").await.is_ok());
        conn.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
            .unwrap();
        assert!(matches!(
            get("u-scoped", "parent").await,
            Err((StatusCode::FORBIDDEN, _))
        ));
        assert!(get("u-admin", "parent").await.is_ok());
    }

    #[tokio::test]
    async fn queue_legacy_cancel_cannot_touch_another_requester() {
        let (_file, state, conn) = queue_fixture().await;
        let res = cancel_run_web(
            State(state.clone()),
            claims("u-scoped", "bob"),
            Path("other-wait".into()),
        )
        .await;
        assert!(matches!(res, Err((StatusCode::FORBIDDEN, _))));
        let status: String = conn
            .query_row(
                "SELECT status FROM task_runs WHERE id='other-wait'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "queued");
    }

    #[tokio::test]
    async fn queue_legacy_retry_cannot_bypass_a_pending_decision() {
        let (_file, state, conn) = queue_fixture().await;
        let res = retry_run_web(
            State(state.clone()),
            claims("u-scoped", "bob"),
            Path("other-fail".into()),
        )
        .await;
        assert!(matches!(res, Err((StatusCode::FORBIDDEN, _))));
        let count: i64 = conn
            .query_row(
                "SELECT count(*) FROM task_runs WHERE group_id='g'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 4);
    }

    async fn queue_request(
        state: &Arc<AppState>,
        user: &str,
        body: serde_json::Value,
    ) -> Result<Option<String>, (StatusCode, String)> {
        queue_action_web(
            State(state.clone()),
            claims(user, user),
            Path("g".into()),
            Json(serde_json::from_value(body).unwrap()),
        )
        .await
        .map(|v| v.0)
    }

    #[tokio::test]
    async fn queue_web_validates_path_membership_and_scope_before_writing() {
        let (_file, state, conn) = queue_fixture().await;
        let mut events = state.tx.subscribe();
        let scoped = "u-scoped";
        for (action, task) in [
            ("jump", "my-child"),
            ("reorder", "my-child"),
            ("clear", "my-child"),
            ("retry", "other-fail"),
            ("skip", "other-fail"),
            ("terminate", "other-fail"),
            ("edit", "other-wait"),
            ("cancel", "other-wait"),
        ] {
            let body = json!({"groupId":"g","action":action,"runId":task});
            assert_eq!(
                queue_request(&state, scoped, body).await.unwrap_err().0,
                StatusCode::FORBIDDEN,
                "{action}"
            );
        }
        let mismatch = json!({"groupId":"elsewhere","action":"clear"});
        assert_eq!(
            queue_request(&state, "u-admin", mismatch)
                .await
                .unwrap_err()
                .0,
            StatusCode::BAD_REQUEST
        );
        let clear = json!({"groupId":"g","action":"clear"});
        assert_eq!(
            queue_request(&state, "u-alone", clear).await.unwrap_err().0,
            StatusCode::FORBIDDEN
        );
        let runs = list_runs_web(
            State(state.clone()),
            claims("u-alone", "eve"),
            Path("g".into()),
        )
        .await;
        assert_eq!(runs.unwrap_err().0, StatusCode::FORBIDDEN);
        let mut foreign: QueueAction = serde_json::from_value(json!({
            "groupId":"g","action":"cancel","runId":"other-wait"
        }))
        .unwrap();
        foreign.group_id = crate::groups::guide::GROUP.into();
        let res = queue_action_web(
            State(state.clone()),
            claims("u-admin", "admin"),
            Path(foreign.group_id.clone()),
            Json(foreign),
        )
        .await;
        assert_eq!(res.unwrap_err().0, StatusCode::NOT_FOUND);
        assert!(matches!(
            events.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ));
        assert_eq!(crate::db::get_runs(&conn, "g").unwrap().len(), 4);
    }

    #[tokio::test]
    async fn queue_creator_and_platform_admin_control_other_members_work() {
        let (_file, state, conn) = queue_fixture().await;
        let mut events = state.tx.subscribe();
        let jump = json!({"groupId":"g","action":"jump","runId":"my-child"});
        assert_eq!(queue_request(&state, "u-owner", jump).await.unwrap(), None);
        let event: serde_json::Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
        assert_eq!(event["kind"], "refresh");
        assert_eq!(event["groupId"], "g");
        let snapshot = crate::groups::queue::snapshot(&conn, "g").unwrap();
        assert!(snapshot
            .waiting
            .iter()
            .any(|t| t.run_id == "my-child" && t.priority));
        conn.execute("UPDATE members SET auth_user_id=NULL WHERE id='am'", [])
            .unwrap();
        let clear = json!({"groupId":"g","action":"clear"});
        assert_eq!(queue_request(&state, "u-admin", clear).await.unwrap(), None);
        let snapshot = crate::groups::queue::snapshot(&conn, "g").unwrap();
        assert!(snapshot.waiting.is_empty());
        assert_eq!(snapshot.pending.len(), 1);
    }

    #[tokio::test]
    async fn queue_member_can_stop_their_own_delegated_task_and_retry_once() {
        let (_file, state, conn) = queue_fixture().await;
        let actor = || claims("u-scoped", "bob");
        let child = || Path("my-child".to_string());
        conn.execute(
            "UPDATE task_runs SET status='running' WHERE id='my-child'",
            [],
        )
        .unwrap();
        let token = Arc::new(std::sync::atomic::AtomicBool::new(false));
        state
            .sched
            .cancellations
            .lock()
            .unwrap()
            .insert("my-child".into(), token.clone());
        let Json(()) = cancel_run_web(State(state.clone()), actor(), child())
            .await
            .unwrap();
        assert!(token.load(std::sync::atomic::Ordering::SeqCst));
        let pending = crate::groups::queue::snapshot(&conn, "g").unwrap().pending;
        assert!(pending
            .iter()
            .any(|t| t.run_id == "my-child" && t.requester_member_id == "sm"));
        let Json(retry) = retry_run_web(State(state.clone()), actor(), child())
            .await
            .unwrap();
        assert_ne!(retry, "my-child");
        assert!(retry_run_web(State(state.clone()), actor(), child())
            .await
            .is_err());
        let queue = crate::groups::queue::snapshot(&conn, "g").unwrap();
        assert_eq!(queue.pending.len(), 1);
        assert_eq!(queue.pending[0].run_id, "other-fail");
        assert!(queue
            .waiting
            .iter()
            .any(|t| t.run_id == retry && t.requester_member_id == "sm"));
        let cancel = json!({"groupId":"g","action":"cancel","runId":retry});
        assert_eq!(
            queue_request(&state, "u-scoped", cancel).await.unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn queue_web_retry_returns_the_persisted_replacement_and_denies_stale_members() {
        let (_file, state, conn) = queue_fixture().await;
        let action = json!({"groupId":"g","action":"retry","runId":"other-fail","instruction":"check again"});
        let retry = queue_request(&state, "u-owner", action)
            .await
            .unwrap()
            .unwrap();
        drop(conn);
        let conn = open_db(&state.db_path).unwrap();
        let queue = crate::groups::queue::snapshot(&conn, "g").unwrap();
        assert!(queue.pending.is_empty());
        let item = queue
            .waiting
            .iter()
            .find(|item| item.run_id == retry)
            .unwrap();
        assert!(item.instruction.contains("check again"));
        conn.execute("UPDATE members SET roster_hidden=1 WHERE id='sm'", [])
            .unwrap();
        let cancel = json!({"groupId":"g","action":"cancel","runId":"my-child"});
        assert_eq!(
            queue_request(&state, "u-scoped", cancel)
                .await
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn queue_background_runs_keep_legacy_controls() {
        let (_file, state, conn) = queue_fixture().await;
        let run = crate::db::create_task_run(&conn, "g", "owned", "a", None, 0).unwrap();
        let cancel = json!({"groupId":"g","action":"cancel","runId":run});
        assert_eq!(
            queue_request(&state, "u-owner", cancel)
                .await
                .unwrap_err()
                .0,
            StatusCode::NOT_FOUND
        );
        let actor = || claims("u-owner", "creator");
        let Json(()) = cancel_run_web(State(state.clone()), actor(), Path(run.clone()))
            .await
            .unwrap();
        let Json(retry) = retry_run_web(State(state), actor(), Path(run))
            .await
            .unwrap();
        assert!(!crate::db::is_ordinary_run(&conn, &retry).unwrap());
    }

    #[tokio::test]
    async fn running_controls_authorize_before_notifying_and_signalling_worker() {
        use crate::groups::run_control;
        let (_file, state, mut conn) = queue_fixture().await;
        conn.execute_batch(
            "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
             VALUES('work','g','b','my-child','started','streaming',1);
             UPDATE task_runs SET status='running',output_message_id='work',started_at=1 WHERE id='my-child';
             INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('peer','peer','x',1,0);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
             VALUES('other-member','g','user','Other','','',1,'peer');"
        ).unwrap();
        let token = Arc::new(std::sync::atomic::AtomicBool::new(false));
        state
            .sched
            .cancellations
            .lock()
            .unwrap()
            .insert("my-child".into(), token.clone());
        let mut events = state.tx.subscribe();
        assert!(run_control::check_silence(&mut conn, "my-child", 300001).unwrap());
        let warning = run_control::warning_id(&conn, "my-child").unwrap().unwrap();
        let body = |action: &str| {
            json!({"groupId":"g","action":action,"runId":"my-child",
            "instruction":"next instruction","warningId":warning})
        };
        for op in ["pause", "append", "continue_waiting"] {
            let result = queue_request(&state, "peer", body(op)).await;
            assert_eq!(result.unwrap_err().0, StatusCode::FORBIDDEN);
        }
        assert!(!token.load(std::sync::atomic::Ordering::SeqCst));
        assert!(matches!(
            events.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ));
        conn.execute_batch(
            "CREATE TRIGGER reject_pause BEFORE INSERT ON run_events
             WHEN NEW.kind='queue_pending' BEGIN SELECT RAISE(ABORT,'cannot save pause'); END;",
        )
        .unwrap();
        assert!(queue_request(&state, "u-scoped", body("pause"))
            .await
            .is_err());
        assert!(!token.load(std::sync::atomic::Ordering::SeqCst));
        assert!(matches!(
            events.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ));
        let statuses:(String,String)=conn.query_row(
            "SELECT t.status,m.status FROM task_runs t JOIN messages m ON m.id=t.output_message_id
             WHERE t.id='my-child'",[],|r|Ok((r.get(0)?,r.get(1)?))
        ).unwrap();
        assert_eq!(statuses, ("running".into(), "streaming".into()));
        conn.execute_batch("DROP TRIGGER reject_pause").unwrap();
        queue_request(&state, "u-scoped", body("continue_waiting"))
            .await
            .unwrap();
        queue_request(&state, "u-owner", body("append"))
            .await
            .unwrap();
        assert_eq!(
            run_control::appended(&conn, "my-child").unwrap(),
            vec!["next instruction"]
        );
        assert!(!token.load(std::sync::atomic::Ordering::SeqCst));
        queue_request(&state, "u-scoped", body("pause"))
            .await
            .unwrap();
        assert!(token.load(std::sync::atomic::Ordering::SeqCst));
        assert!(run_control::running(&conn, "g").unwrap().is_none());
        for _ in 0..3 {
            let event: serde_json::Value =
                serde_json::from_str(&events.try_recv().unwrap()).unwrap();
            assert_eq!(event["kind"], "refresh");
        }
    }

    #[tokio::test]
    async fn project_administrator_is_required_and_cannot_be_removed_from_another_group() {
        let (_file, state) = test_state().await;
        let admin = || claims("u-admin", "admin_u");
        let conn = open_db(&state.db_path).unwrap();
        conn.execute_batch(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
             VALUES('lead','g','agent','Lead','','',1,1);
             INSERT INTO agent_profiles(member_id,adapter,updated_at) VALUES('lead','codex',1);
             UPDATE groups SET admin_member_id='lead' WHERE id='g';",
        )
        .unwrap();
        let cleared = set_admin_web(
            State(state.clone()),
            admin(),
            Path("g".into()),
            Json(serde_json::json!({"memberId":null})),
        )
        .await;
        assert!(matches!(cleared, Err((StatusCode::BAD_REQUEST, _))));
        let member = || Path(("g".to_string(), "lead".to_string()));
        assert!(matches!(
            remove_member_web(State(state.clone()), admin(), member()).await,
            Err((StatusCode::BAD_REQUEST, _))
        ));
        assert!(matches!(
            purge_member_web(State(state.clone()), admin(), member()).await,
            Err((StatusCode::BAD_REQUEST, _))
        ));
        let wrong = Path(("seed-group-ohmyworkpanel".to_string(), "lead".to_string()));
        assert!(matches!(
            remove_member_web(State(state.clone()), admin(), wrong).await,
            Err((StatusCode::NOT_FOUND, _))
        ));
        assert!(matches!(
            remove_member_web(State(state), claims("u-scoped", "scoped_u"), member()).await,
            Err((StatusCode::FORBIDDEN, _))
        ));
        assert!(crate::db::get_member(&conn, "lead").unwrap().is_active);
        assert_eq!(
            db_get_group(&conn, "g").unwrap().admin_member_id.as_deref(),
            Some("lead")
        );
    }

    #[tokio::test]
    async fn create_group_web_requires_admin_and_a_project_team() {
        let (_file, state) = test_state().await;
        let dir = tempfile::tempdir().unwrap();
        let input = |kind: &str| {
            Json(crate::models::CreateGroupInput {
                name: "New group".into(),
                owner_name: "Owner".into(),
                workspace_path: dir.path().to_string_lossy().into_owned(),
                group_kind: Some(kind.into()),
                preset_roles: None,
            })
        };
        let denied = create_group_web(
            State(state.clone()),
            claims("u-scoped", "scoped_u"),
            input("project"),
        )
        .await;
        assert!(matches!(denied, Err((StatusCode::FORBIDDEN, _))));
        let no_team = create_group_web(
            State(state.clone()),
            claims("u-admin", "admin_u"),
            input("project"),
        )
        .await;
        assert!(
            matches!(no_team, Err((StatusCode::BAD_REQUEST, _))),
            "BR-030: the server allowed a project with no administrator agent"
        );
        let Json(chat) =
            create_group_web(State(state), claims("u-admin", "admin_u"), input("chat"))
                .await
                .unwrap();
        assert!(chat.group.workspace_path.is_empty());
        assert!(chat.group.admin_member_id.is_none());
        assert_eq!(chat.members.len(), 1);
        assert_eq!(chat.members[0].auth_user_id.as_deref(), Some("u-admin"));
        assert!(!chat.members[0].invite_pending);
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    #[ignore = "run alone with Bubblewrap and user namespaces"]
    async fn web_workspace_file_boundaries() {
        use crate::groups::rule_files;
        use std::fs;
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("data");
        let project = root.path().join("project");
        let outside = root.path().join("outside");
        for dir in [&project, &data, &outside] {
            fs::create_dir(dir).unwrap();
        }
        let (_file, state) = test_state_with_file(NamedTempFile::new_in(&data).unwrap()).await;
        let conn = open_db(&state.db_path).unwrap();
        conn.execute(
            "UPDATE groups SET workspace_path=?1 WHERE id='g'",
            [project.to_str().unwrap()],
        )
        .unwrap();
        let config = root.path().join("runner.json");
        let mut grant = json!({"uid": unsafe { libc::geteuid() }, "gid": unsafe { libc::getegid() }, "network": true, "workspaces": {"g": project}});
        fs::write(&config, grant.to_string()).unwrap();
        std::env::set_var("OHMYWORKPANEL_RUNNER_CONFIG", &config);

        async fn save(state: &Arc<AppState>, text: &str) {
            let (status, _) = reject_direct_knowledge_write(claims("u-admin", "admin_u")).await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            let Json(group) = put_announcement_web(
                State(state.clone()),
                claims("u-admin", "admin_u"),
                Path("g".into()),
                Json(AnnouncementBody {
                    announcement: text.into(),
                }),
            )
            .await
            .unwrap();
            assert_eq!(group.announcement, text);
        }

        save(&state, "first").await;
        let memory = project.join(".ohmyworkpanel/memory/group.md");
        let rules = project.join(".cursor/rules");
        let announcement = rules.join("group-announcement.mdc");
        assert!(!memory.exists());
        let backup = rules.join("group-announcement.mdc.ohmyworkpanel.bak");
        assert!(!project.join(".cursor").exists());

        let legacy = fs_browse::announcement_rule("first");
        fs::create_dir_all(&rules).unwrap();
        fs::write(&announcement, &legacy).unwrap();
        let denied = put_announcement_web(
            State(state.clone()),
            claims("u-scoped", "scoped_u"),
            Path("g".into()),
            Json(AnnouncementBody {
                announcement: "unauthorized".into(),
            }),
        )
        .await;
        assert!(matches!(denied, Err((StatusCode::FORBIDDEN, _))));
        assert_eq!(fs::read_to_string(&announcement).unwrap(), legacy);
        assert!(!backup.exists());

        // The authorized update must compare against the previous DB value.
        save(&state, "edited").await;
        assert!(!announcement.exists());
        assert_eq!(fs::read_to_string(&backup).unwrap(), legacy);
        assert!(rule_files::web(&state.db_path, "g")
            .await
            .unwrap()
            .is_none());

        let edited = fs_browse::announcement_rule("edited");
        fs::write(&announcement, &edited).unwrap();
        assert!(rule_files::web(&state.db_path, "g")
            .await
            .unwrap()
            .unwrap()
            .contains("已存在"));
        assert_eq!(fs::read_to_string(&announcement).unwrap(), edited);
        assert_eq!(fs::read_to_string(&backup).unwrap(), legacy);
        fs::remove_file(&backup).unwrap();

        fs::write(&announcement, "custom").unwrap();
        assert!(rule_files::web(&state.db_path, "g")
            .await
            .unwrap()
            .unwrap()
            .contains("自定义"));
        assert_eq!(fs::read_to_string(&announcement).unwrap(), "custom");
        fs::remove_file(&announcement).unwrap();
        let external = outside.join("group-announcement.mdc");
        fs::write(&external, &edited).unwrap();
        fs::hard_link(&external, &announcement).unwrap();
        assert!(rule_files::web(&state.db_path, "g")
            .await
            .unwrap()
            .unwrap()
            .contains("安全"));
        assert!(!backup.exists());
        fs::remove_file(&announcement).unwrap();
        symlink(&external, &announcement).unwrap();
        assert!(rule_files::web(&state.db_path, "g")
            .await
            .unwrap()
            .unwrap()
            .contains("安全"));
        assert!(announcement.is_symlink());
        fs::remove_file(&announcement).unwrap();

        let marker = outside.join("marker");
        fs::write(&marker, "untouched").unwrap();
        fs::create_dir_all(memory.parent().unwrap()).unwrap();
        symlink(&marker, &memory).unwrap();
        fs::remove_dir(&rules).unwrap();
        symlink(&outside, &rules).unwrap();
        save(&state, "second").await;
        assert_eq!(fs::read_to_string(marker).unwrap(), "untouched");
        assert_eq!(fs::read_to_string(external).unwrap(), edited);
        assert!(!outside
            .join("group-announcement.mdc.ohmyworkpanel.bak")
            .exists());
        assert_eq!(db_get_group(&conn, "g").unwrap().announcement, "second");
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM experiences WHERE content='second'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);

        fs::remove_file(memory).unwrap();
        fs::remove_file(&rules).unwrap();
        fs::create_dir(&rules).unwrap();
        let current = fs_browse::announcement_rule("second");
        fs::write(&announcement, &current).unwrap();
        grant["workspaces"] = json!({});
        fs::write(config, grant.to_string()).unwrap();
        save(&state, "no grant").await;
        assert!(!project.join(".ohmyworkpanel/memory/group.md").exists());
        assert_eq!(fs::read_to_string(&announcement).unwrap(), current);
        assert!(!backup.exists());
    }

    fn msg(group_id: &str, sender_member_id: &str, content: &str) -> Json<SendMessageInput> {
        Json(SendMessageInput {
            group_id: group_id.to_string(),
            sender_member_id: sender_member_id.to_string(),
            content: content.to_string(),
            mention_member_ids: Vec::new(),
        })
    }

    #[tokio::test]
    async fn send_message_web_rolls_back_all_targets_and_emits_nothing_on_failure() {
        let (_file, state) = test_state().await;
        let conn = open_db(&state.db_path).unwrap();
        conn.execute_batch(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
             VALUES ('first','g','agent','First','#000','',1,2),('second','g','agent','Second','#000','',1,2);
             INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
             VALUES ('first','mock','ready',2),('second','mock','ready',2);
             CREATE TRIGGER fail_second BEFORE INSERT ON task_runs WHEN NEW.agent_member_id='second'
             BEGIN SELECT RAISE(ABORT,'test second enqueue failed'); END;",
        ).unwrap();
        let mut events = state.tx.subscribe();
        let mut request = msg("g", "sm", "@First @Second");
        request.mention_member_ids = vec!["first".into(), "second".into()];
        let result =
            send_message_web(State(state.clone()), claims("u-scoped", "bob"), request).await;
        assert!(
            matches!(result, Err((StatusCode::INTERNAL_SERVER_ERROR, _))),
            "BR-036: a partial batch was reported as a successful send"
        );
        assert!(matches!(
            events.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        ));
        for table in ["messages", "mentions", "task_runs", "run_events"] {
            let count: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(count, 0, "{table} escaped rollback");
        }
    }

    #[tokio::test]
    async fn scoped_user_cannot_impersonate_other_members_message() {
        let (_file, state) = test_state().await;
        let res = send_message_web(
            State(state),
            claims("u-scoped", "bob"),
            msg("g", "am", "假装管理员发言"),
        )
        .await;
        // 非管理员只能以本人成员身份发言 → FORBIDDEN
        assert!(matches!(res, Err((StatusCode::FORBIDDEN, _))));
    }

    #[tokio::test]
    async fn scoped_user_cannot_impersonate_marketing_actor() {
        let (_file, state) = test_state().await;
        let conn = crate::db::open_db(&state.db_path).unwrap();
        assert!(matches!(
            require_claims_actor(&conn, &claims("u-scoped", "bob").0, "g", "am"),
            Err((StatusCode::FORBIDDEN, _))
        ));
        assert!(require_claims_actor(&conn, &claims("u-scoped", "bob").0, "g", "sm").is_ok());
    }

    #[tokio::test]
    async fn scoped_user_can_send_as_own_member() {
        let (_file, state) = test_state().await;
        let res = send_message_web(
            State(state.clone()),
            claims("u-scoped", "bob"),
            msg("g", "sm", "hello from scoped"),
        )
        .await;
        assert!(res.is_ok(), "expected ok, got {:?}", res.map(|v| v.0));
        // 消息落库
        let conn = crate::db::open_db(&state.db_path).unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE group_id='g' AND content='hello from scoped'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[tokio::test]
    async fn collaboration_run_controls_require_access_to_owning_group() {
        let (_file, state) = test_state().await;
        let conn = open_db(&state.db_path).unwrap();
        conn.execute_batch(
            "INSERT INTO messages VALUES('task','g','sm',NULL,'work','completed',1);
             INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,review_status,created_at)
             VALUES('to-review','g','task','am',0,'awaiting_review','pending',1);"
        ).unwrap();
        let denied = || claims("u-alone", "outsider");
        let id = || Path("to-review".to_string());
        let review = || {
            Json(SetRunReviewBody {
                decision: "approved".into(),
            })
        };
        assert_eq!(
            set_run_review_web(State(state.clone()), denied(), id(), review())
                .await
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            cancel_run_web(State(state.clone()), denied(), id())
                .await
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            retry_run_web(State(state.clone()), denied(), id())
                .await
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            get_run_phases_web(State(state.clone()), denied(), id())
                .await
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );
        let runs = crate::db::get_runs(&conn, "g").unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, "awaiting_review");
        let Json((_, status)) =
            set_run_review_web(State(state), claims("u-admin", "admin_u"), id(), review())
                .await
                .unwrap();
        assert_eq!(status, "completed");
    }

    #[tokio::test]
    async fn user_without_membership_is_denied_group_access() {
        let (_file, state) = test_state().await;
        let res =
            send_message_web(State(state), claims("u-alone", "eve"), msg("g", "am", "hi")).await;
        assert!(res.is_err(), "无群成员身份的用户不应能发送");
    }

    #[tokio::test]
    async fn admin_can_send_as_any_group_member() {
        let (_file, state) = test_state().await;
        let res = send_message_web(
            State(state),
            claims("u-admin", "root"),
            msg("g", "sm", "root speaks as scoped member"),
        )
        .await;
        assert!(
            res.is_ok(),
            "管理员可以代普通成员发言，got {:?}",
            res.map(|v| v.0)
        );
    }

    #[tokio::test]
    async fn slash_board_returns_system_reply_for_project_user() {
        let (_file, state) = test_state().await;
        let res = send_message_web(
            State(state.clone()),
            claims("u-scoped", "bob"),
            msg("g", "sm", "/board"),
        )
        .await;
        assert!(res.is_ok());
        let conn = crate::db::open_db(&state.db_path).unwrap();
        // 应有两条消息：用户的 /board + 管理员回显
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE group_id='g' AND content LIKE '/board%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "用户原始消息存在");
        let caps: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE group_id='g' AND content LIKE '%版本%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(caps, 1, "版本摘要/引导回显存在");
    }
}
