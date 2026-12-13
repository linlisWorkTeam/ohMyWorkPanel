mod account_management;
mod adapter_scope;
mod availability;
mod cli_limits;
mod cli_switch;
mod deletion;
mod effort;
mod group_profiles;
mod leave;
mod lifecycle;
mod member_catalog;
mod model_choice;
mod panel_tools;
mod personal_runs;
mod profile;
mod worker_profiles;

use super::*;
use crate::auth;
use sha2::{Digest, Sha256};

async fn fixture() -> (NamedTempFile, Arc<AppState>, rusqlite::Connection) {
    let (file, state) = test_state().await;
    let conn = open_db(file.path()).unwrap();
    // Library tests share a process signing key, but each uses its own session database.
    let _ = auth::initialize_web_signing_key(&conn);
    let hash = auth::hash_password("temporary test password").unwrap();
    conn.execute(
        "UPDATE users SET password_hash=?1 WHERE id IN ('u-admin','u-scoped')",
        [hash],
    )
    .unwrap();
    (file, state, conn)
}

async fn sign_in(
    state: &Arc<AppState>,
    name: &str,
    password: &str,
) -> Result<Json<AuthResponse>, (StatusCode, String)> {
    login(
        State(state.clone()),
        axum::Extension(tokio::sync::watch::channel(()).0),
        Json(LoginInput {
            username: name.into(),
            password: password.into(),
        }),
    )
    .await
}

fn digest(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

fn stored(conn: &rusqlite::Connection, user: &str) -> Option<String> {
    crate::db::get_setting_str(conn, &format!("web_session_sha256:{user}")).unwrap()
}

#[tokio::test]
async fn web_session_tracks_only_latest_success_per_user_after_reopen() {
    let (file, state, conn) = fixture().await;
    let login_as = |name| sign_in(&state, name, "temporary test password");
    let Json(first) = login_as("scoped_u").await.unwrap();
    assert!(stored(&conn, "u-scoped") == Some(digest(&first.token)));
    let Json(other) = login_as("admin_u").await.unwrap();
    let failed = sign_in(&state, "scoped_u", "incorrect").await;
    assert!(matches!(failed, Err((StatusCode::UNAUTHORIZED, _))));
    assert!(stored(&conn, "u-scoped") == Some(digest(&first.token)));
    let Json(second) = login_as("scoped_u").await.unwrap();
    assert!(first.token != second.token);
    drop(conn);
    crate::db::init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    assert!(stored(&conn, "u-scoped") == Some(digest(&second.token)));
    assert!(stored(&conn, "u-admin") == Some(digest(&other.token)));
}

#[tokio::test]
async fn web_session_failed_persistence_keeps_original_token() {
    let (_file, state, conn) = fixture().await;
    let login_again = || sign_in(&state, "scoped_u", "temporary test password");
    let Json(first) = login_again().await.unwrap();
    conn.execute_batch(
        "CREATE TRIGGER block_rotation BEFORE UPDATE ON app_settings
         WHEN NEW.key='web_session_sha256:u-scoped'
         BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert!(matches!(
        login_again().await,
        Err((StatusCode::INTERNAL_SERVER_ERROR, _))
    ));
    assert!(stored(&conn, "u-scoped") == Some(digest(&first.token)));
}

use axum::{body::Body, extract::ws::Message as Frame};
use std::{
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};
use tokio::sync::{mpsc, watch};

#[tokio::test]
async fn web_session_http_and_handshake_require_the_latest_signed_token() {
    let (_file, state, mut conn) = fixture().await;
    let allowed = |path: &str, bearer: Option<&str>| {
        let mut request = Request::builder().uri(path);
        if let Some(token) = bearer {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        session::request_session(&state, &request.body(Body::empty()).unwrap()).is_ok()
    };
    let login_as = || sign_in(&state, "scoped_u", "temporary test password");
    let no_record = auth::create_jwt("u-scoped", "scoped_u").unwrap();
    assert!(!allowed("/api/groups", Some(&no_record)));
    let Json(first) = login_as().await.unwrap();
    let query = format!("/ws?token={}", first.token);
    assert!(allowed(&query, None));
    assert!(allowed("/api/groups", Some(&first.token)));
    assert!(!allowed(
        &format!("/api/groups?token={}", first.token),
        None
    ));
    let Json(second) = login_as().await.unwrap();
    assert!(!allowed("/api/groups", Some(&first.token)));
    assert!(!allowed(&query, None));
    assert!(!allowed(
        &format!("/ws?token={}", second.token),
        Some(&first.token)
    ));
    assert!(allowed(&query, Some(&second.token)));
    let old_hash: String = conn
        .query_row(
            "SELECT password_hash FROM users WHERE id='u-scoped'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    conn.execute("UPDATE users SET password_hash='!' WHERE id='u-scoped'", [])
        .unwrap();
    assert!(
        auth::finish_login(&mut conn, "u-scoped", "scoped_u", &old_hash)
            .unwrap()
            .is_none()
    );
    assert!(stored(&conn, "u-scoped") == Some(digest(&second.token)));
    conn.execute("DELETE FROM users WHERE id='u-scoped'", [])
        .unwrap();
    assert!(!allowed("/api/groups", Some(&second.token)));
}

// A permanently idle client. It never sends a frame to wake the server.
struct Idle(mpsc::UnboundedSender<Frame>);
impl futures_util::Stream for Idle {
    type Item = Result<Frame, axum::Error>;
    fn poll_next(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Poll::Pending
    }
}
impl futures_util::Sink<Frame> for Idle {
    type Error = ();
    fn poll_ready(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
        Poll::Ready(Ok(()))
    }
    fn start_send(self: Pin<&mut Self>, frame: Frame) -> Result<(), ()> {
        self.0.send(frame).map_err(|_| ())
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), ()>> {
        Poll::Ready(Ok(()))
    }
}

fn start(
    state: &Arc<AppState>,
    session: &Arc<auth::WebSession>,
    updates: &session::SessionUpdates,
) -> mpsc::UnboundedReceiver<Frame> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(session::handle_socket(
        Idle(tx),
        state.clone(),
        session.clone(),
        updates.subscribe(),
    ));
    rx
}

async fn next(rx: &mut mpsc::UnboundedReceiver<Frame>) -> Frame {
    tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .unwrap()
        .unwrap()
}

async fn connected(rx: &mut mpsc::UnboundedReceiver<Frame>, first_tab: bool) {
    assert!(matches!(next(rx).await, Frame::Text(t) if t.contains("presence_snapshot")));
    // The immediate heartbeat and first-tab presence event can arrive in
    // either order. Drain both before simulating an idle replacement.
    let mut heartbeat = false;
    let mut presence = !first_tab;
    while !heartbeat || !presence {
        match next(rx).await {
            Frame::Text(t) if t.contains("heartbeat") => heartbeat = true,
            Frame::Text(t) if t.contains("presence") => presence = true,
            _ => panic!("unexpected initial frame"),
        }
    }
}

async fn closed(rx: &mut mpsc::UnboundedReceiver<Frame>) {
    assert!(matches!(next(rx).await,Frame::Close(Some(f)) if f.code==4001));
    assert!(rx.recv().await.is_none());
}

#[tokio::test]
async fn web_session_idle_tabs_close_and_late_upgrade_never_gets_a_snapshot() {
    let (_file, state, conn) = fixture().await;
    let (updates, _) = watch::channel(());
    let login_as = |name: &str| {
        login(
            State(state.clone()),
            axum::Extension(updates.clone()),
            Json(LoginInput {
                username: name.into(),
                password: "temporary test password".into(),
            }),
        )
    };
    let Json(first) = login_as("scoped_u").await.unwrap();
    let session = Arc::new(auth::WebSession::authenticate(&conn, &first.token).unwrap());
    let mut a = start(&state, &session, &updates);
    connected(&mut a, true).await;
    let mut b = start(&state, &session, &updates);
    connected(&mut b, false).await;
    let _ = login_as("admin_u").await.unwrap();
    let mut internal = state.tx.subscribe();
    let _ = login_as("scoped_u").await.unwrap();
    closed(&mut a).await;
    closed(&mut b).await;
    assert!(!state.presence.is_online("u-scoped"));
    // A single public offline transition is permitted. No login event is broadcast.
    let public = internal.try_recv().unwrap();
    let event: serde_json::Value = serde_json::from_str(&public).unwrap();
    assert_eq!(event["kind"], "presence");
    assert_eq!(event["online"], false);
    assert!(matches!(
        internal.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    ));
    let mut late = start(&state, &session, &updates);
    closed(&mut late).await;
}

#[tokio::test]
async fn web_session_queued_event_is_not_sent_after_persisted_rotation() {
    let (_file, state, conn) = fixture().await;
    let Json(first) = sign_in(&state, "scoped_u", "temporary test password")
        .await
        .unwrap();
    let session = Arc::new(auth::WebSession::authenticate(&conn, &first.token).unwrap());
    // Deliberately hold back the rotation notice, as if a different worker
    // had committed but not yet notified. The event itself must trigger revalidation.
    let updates = watch::channel(()).0;
    let mut rx = start(&state, &session, &updates);
    connected(&mut rx, true).await;
    let _ = sign_in(&state, "scoped_u", "temporary test password")
        .await
        .unwrap();
    emit_presence(&state.tx, "u-scoped", true);
    closed(&mut rx).await;
}

#[tokio::test]
async fn web_session_database_outage_disconnects_without_logging_user_out() {
    let (_file, state, conn) = fixture().await;
    let Json(first) = sign_in(&state, "scoped_u", "temporary test password")
        .await
        .unwrap();
    let session = Arc::new(auth::WebSession::authenticate(&conn, &first.token).unwrap());
    let updates = watch::channel(()).0;
    let mut rx = start(&state, &session, &updates);
    connected(&mut rx, true).await;
    conn.execute_batch("ALTER TABLE app_settings RENAME TO unavailable")
        .unwrap();
    emit_presence(&state.tx, "u-scoped", true);
    assert!(matches!(next(&mut rx).await,Frame::Close(Some(f)) if f.code==1011));
    let req = Request::builder()
        .uri("/api/groups")
        .header("Authorization", format!("Bearer {}", first.token))
        .body(Body::empty())
        .unwrap();
    assert!(matches!(
        session::request_session(&state, &req),
        Err(StatusCode::SERVICE_UNAVAILABLE)
    ));
    conn.execute_batch("ALTER TABLE unavailable RENAME TO app_settings")
        .unwrap();
    assert!(auth::WebSession::authenticate(&conn, &first.token).is_ok());
}
