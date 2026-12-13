//! Authentication for protected HTTP routes and the lifetime of a WebSocket.
use super::{audience, emit_presence, AppState, AuthResponse, LoginInput};
use crate::{
    auth::{self, Claims, SessionError, WebSession},
    db::{now, open_db},
    logger,
};
use axum::{
    body::Body,
    extract::{
        ws::{CloseFrame, Message as WsMessage},
        State, WebSocketUpgrade,
    },
    http::{Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Extension, Json,
};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::{broadcast, watch};

pub struct ClaimsExtractor(pub Claims);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for ClaimsExtractor {
    type Rejection = (StatusCode, &'static str);

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Arc<WebSession>>()
            .map(|session| Self(session.claims.clone()))
            .ok_or((StatusCode::UNAUTHORIZED, "Missing session"))
    }
}

fn request_token(req: &Request<Body>) -> Option<&str> {
    let token = match req.headers().get("Authorization") {
        Some(value) => value.to_str().ok()?.strip_prefix("Bearer ")?,
        // Browser WebSocket constructors cannot set an Authorization header.
        None if req.uri().path() == "/ws" => req
            .uri()
            .query()?
            .split('&')
            .find_map(|pair| pair.strip_prefix("token="))?,
        None => return None,
    };
    Some(token)
}

pub(super) fn request_session(
    state: &AppState,
    req: &Request<Body>,
) -> Result<WebSession, StatusCode> {
    let token = request_token(req).ok_or(StatusCode::UNAUTHORIZED)?;
    let conn = open_db(&state.db_path).map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    WebSession::authenticate(&conn, token).map_err(session_error)
}

pub(super) fn session_error(error: SessionError) -> StatusCode {
    match error {
        SessionError::Invalid => StatusCode::UNAUTHORIZED,
        SessionError::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub(super) async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    let session = match request_session(&state, &req) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    req.extensions_mut().insert(Arc::new(session));
    next.run(req).await
}

// This channel carries no identity or credentials and is separate from the
// business event stream. Coalesced notifications always re-read the latest row.
pub(super) type SessionUpdates = watch::Sender<()>;

pub(super) async fn login(
    State(state): State<Arc<AppState>>,
    Extension(updates): Extension<SessionUpdates>,
    Json(input): Json<LoginInput>,
) -> Result<Json<AuthResponse>, (StatusCode, String)> {
    // Do not block the I/O worker during password verification. Publish from
    // the worker even if the HTTP client disconnects during authentication.
    tokio::task::spawn_blocking(move || {
        let internal = |_: String| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "无法完成登录。".to_string(),
            )
        };
        let denied = || (StatusCode::UNAUTHORIZED, "bad credentials".to_string());
        let mut conn = open_db(&state.db_path).map_err(internal)?;
        let (uid, hash): (String, String) = conn
            .query_row(
                "SELECT id, password_hash FROM users WHERE username=?1
                 AND NOT EXISTS(SELECT 1 FROM app_settings
                   WHERE key='web_account_status:'||users.id AND value IN ('disabled','deleted'))",
                [&input.username],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|err| {
                if !matches!(err, rusqlite::Error::QueryReturnedNoRows) {
                    return internal(err.to_string());
                }
                logger::warn(
                    &conn,
                    "auth",
                    &format!("failed login attempt for user: {}", input.username),
                    None,
                );
                denied()
            })?;
        if !auth::verify_password(&input.password, &hash).map_err(internal)? {
            logger::warn(
                &conn,
                "auth",
                &format!("wrong password for user: {}", input.username),
                None,
            );
            return Err(denied());
        }
        let (token, is_admin) = auth::finish_login(&mut conn, &uid, &input.username, &hash)
            .map_err(internal)?
            .ok_or_else(denied)?;
        updates.send_replace(());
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
    })
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "无法完成登录。".to_string(),
        )
    })?
}

pub(super) async fn ws_handler(
    ws: WebSocketUpgrade,
    Extension(session): Extension<Arc<WebSession>>,
    Extension(updates): Extension<SessionUpdates>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    // Subscribe before rechecking the persisted session: a rotation racing
    // the upgrade is either already visible or wakes the new receiver.
    let changes = updates.subscribe();
    ws.on_upgrade(move |socket| handle_socket(socket, state, session, changes))
}

fn disconnect(error: SessionError) -> WsMessage {
    let (code, reason) = match error {
        SessionError::Invalid => (4001, "Session replaced"),
        SessionError::Unavailable => (1011, "Service unavailable"),
    };
    WsMessage::Close(Some(CloseFrame {
        code,
        reason: reason.into(),
    }))
}

pub(super) async fn handle_socket<S>(
    mut socket: S,
    state: Arc<AppState>,
    session: Arc<WebSession>,
    mut changes: watch::Receiver<()>,
) where
    S: Sink<WsMessage> + Stream<Item = Result<WsMessage, axum::Error>> + Unpin,
{
    let Ok(conn) = open_db(&state.db_path) else {
        let _ = socket.send(disconnect(SessionError::Unavailable)).await;
        return;
    };
    let uid = &session.claims.sub;
    let mut rx = state.tx.subscribe();
    if let Err(error) =
        state
            .presence
            .record(&conn, &session, crate::presence::Activity::Socket, || {
                emit_presence(&state.tx, uid, true)
            })
    {
        let _ = socket.send(disconnect(error)).await;
        return;
    }
    let snap = json!({
        "kind":"presence_snapshot",
        "onlineUserIds": audience::online(&conn, uid, state.presence.online_user_ids()),
        "ts":now(),
    });
    let mut outbound = Some(WsMessage::Text(snap.to_string().into()));
    let mut beat = tokio::time::interval(std::time::Duration::from_secs(25));
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let heartbeat = || WsMessage::Text(json!({"kind":"heartbeat","ts":now()}).to_string().into());
    loop {
        // All outbound frames, including the initial snapshot and lag hints,
        // cross the same check. Queued business events can outlive a token.
        if let Err(error) = session.check(&conn) {
            let _ = socket.send(disconnect(error)).await;
            break;
        }
        if let Some(frame) = outbound {
            if socket.send(frame).await.is_err() {
                break;
            }
        }
        outbound = tokio::select! {
            changed = changes.changed() => {
                if changed.is_err() { break; }
                None
            }
            _ = beat.tick() => Some(heartbeat()),
            msg = rx.recv() => match msg {
                Ok(text) if audience::visible(&conn, uid, &text) => Some(WsMessage::Text(text.into())),
                Ok(_) => None,
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let hint = json!({"kind":"ws_reconnected","ts":now()});
                    Some(WsMessage::Text(hint.to_string().into()))
                }
                Err(broadcast::error::RecvError::Closed) => break,
            },
            incoming = socket.next() => match incoming {
                Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(WsMessage::Ping(payload))) => Some(WsMessage::Pong(payload)),
                Some(Ok(WsMessage::Text(text))) if text.contains("heartbeat")=>Some(heartbeat()),
                _=>None,
            },
        };
    }
    state
        .presence
        .close_socket(&session, || emit_presence(&state.tx, uid, false));
}
