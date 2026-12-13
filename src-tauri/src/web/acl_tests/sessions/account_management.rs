mod deletion;
mod enabled;

use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

const ADMIN: &str = "/api/admin/accounts";
const SELF: &str = "/api/account/password";
const RESET: &str = "/api/admin/accounts/u-scoped/password";
const LOGOUT: &str = "/api/admin/accounts/u-scoped/logout";
const OLD: &str = "temporary test password";
const NEW: &str = "another temporary password";

// Drive the production router and its extractors entirely in memory.
struct OneRequest(Option<DuplexStream>);

impl axum::serve::Listener for OneRequest {
    type Io = DuplexStream;
    type Addr = ();
    async fn accept(&mut self) -> (DuplexStream, ()) {
        match self.0.take() {
            Some(stream) => (stream, ()),
            None => std::future::pending().await,
        }
    }
    fn local_addr(&self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(super) async fn request(
    state: &Arc<AppState>,
    token: &str,
    path: &str,
    data: serde_json::Value,
    expected: u16,
) -> serde_json::Value {
    let method = if data.is_null() { "GET" } else { "POST" };
    request_method(state, token, method, path, data, expected).await
}

pub(super) async fn request_method(
    state: &Arc<AppState>,
    token: &str,
    method: &str,
    path: &str,
    data: serde_json::Value,
    expected: u16,
) -> serde_json::Value {
    let (mut client, server) = tokio::io::duplex(8192);
    let app = build_router(state.clone());
    let task = tokio::spawn(async move {
        axum::serve(OneRequest(Some(server)), app).await.unwrap();
    });
    let body = if data.is_null() {
        String::new()
    } else {
        data.to_string()
    };
    let message=format!(
        "{method} {path} HTTP/1.1\r\nHost: local\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()
    );
    client.write_all(message.as_bytes()).await.unwrap();
    let mut response = String::new();
    tokio::time::timeout(
        Duration::from_secs(10),
        client.read_to_string(&mut response),
    )
    .await
    .unwrap()
    .unwrap();
    task.abort();
    let (headers, data) = response.split_once("\r\n\r\n").unwrap();
    assert_eq!(
        headers
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap(),
        expected,
        "{method} {path}"
    );
    assert!(!response.contains(token) && !response.contains(OLD) && !response.contains(NEW));
    if expected == 200 {
        let result: serde_json::Value = serde_json::from_str(data).unwrap();
        if method == "POST"
            && path != "/api/presence/heartbeat"
            && path != "/api/logs/search"
            && path != "/api/notifications/read"
            && !(path.starts_with("/api/runs/") && path.ends_with("/review"))
            && !path.ends_with("/model-catalog")
            && !path.ends_with("/detect")
        {
            assert!(result.is_null());
        }
        result
    } else {
        serde_json::Value::Null
    }
}

pub(super) async fn tokens(state: &Arc<AppState>) -> (String, String) {
    let login = |name| sign_in(state, name, OLD);
    (
        login("admin_u").await.unwrap().0.token,
        login("scoped_u").await.unwrap().0.token,
    )
}

#[tokio::test]
async fn account_list_is_admin_only_and_exposes_only_public_fields() {
    let (_file, state, _conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    request(&state, &member, ADMIN, json!(null), 403).await;
    request(&state, &member, RESET, json!({"newPassword":NEW}), 403).await;
    request(&state, &member, LOGOUT, json!({}), 403).await;
    state.presence.touch_http("u-scoped", 60_000);
    let data = request(&state, &admin, ADMIN, json!(null), 200).await;
    let rows = data.as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|row| row.as_object().unwrap().len() == 6));
    assert!(rows.contains(
        &json!({"id":"u-alone","username":"alone_u","isAdmin":false,"isSelf":false,"online":false,"disabled":false})
    ));
    assert!(rows.contains(
        &json!({"id":"u-admin","username":"admin_u","isAdmin":true,"isSelf":true,"online":false,"disabled":false})
    ));
    assert!(rows.contains(
        &json!({"id":"u-scoped","username":"scoped_u","isAdmin":false,"isSelf":false,"online":true,"disabled":false})
    ));
}

#[tokio::test]
async fn admin_target_and_password_rules_precede_any_change() {
    let (_file, state, _conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    for (id, status) in [("u-admin", 400), ("missing", 404)] {
        for action in ["password", "logout"] {
            request(
                &state,
                &admin,
                &format!("{ADMIN}/{id}/{action}"),
                json!({"newPassword":NEW}),
                status,
            )
            .await;
        }
    }
    for invalid in ["123456789012345", "                   "] {
        request(&state, &admin, RESET, json!({"newPassword":invalid}), 400).await;
        request(
            &state,
            &member,
            SELF,
            json!({"currentPassword":OLD,"newPassword":invalid}),
            400,
        )
        .await;
    }
    request(
        &state,
        &member,
        SELF,
        json!({"currentPassword":"incorrect","newPassword":NEW}),
        400,
    )
    .await;
    assert!(sign_in(&state, "scoped_u", OLD).await.is_ok());
}

#[tokio::test]
async fn reset_and_self_change_both_preserve_active_sessions() {
    let (_file, state, _conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    request(&state, &admin, RESET, json!({"newPassword":NEW}), 200).await;
    assert!(matches!(
        sign_in(&state, "scoped_u", OLD).await,
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    request(
        &state,
        &member,
        SELF,
        json!({"currentPassword":NEW,"newPassword":"这是新的口令"}),
        200,
    )
    .await;
    request(&state, &member, "/api/auth/verify", json!(null), 200).await;
    request(&state, &admin, "/api/auth/verify", json!(null), 200).await;
    assert!(matches!(
        sign_in(&state, "scoped_u", NEW).await,
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    assert!(sign_in(&state, "scoped_u", "这是新的口令").await.is_ok());
}

#[tokio::test]
async fn forced_logout_clears_http_presence_and_revokes_even_offline_credentials() {
    let (file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    request(&state, &member, "/api/presence/heartbeat", json!({}), 200).await;
    assert!(state.presence.is_online("u-scoped"));
    request(&state, &admin, LOGOUT, json!({}), 200).await;
    assert!(!state.presence.is_online("u-scoped"));
    request(&state, &member, "/api/auth/verify", json!(null), 401).await;
    let fresh = sign_in(&state, "scoped_u", OLD).await.unwrap().0.token;
    request(&state, &admin, LOGOUT, json!({}), 200).await;
    request(&state, &admin, LOGOUT, json!({}), 200).await;
    drop(conn);
    crate::db::init_db(file.path()).unwrap();
    request(&state, &fresh, "/api/auth/verify", json!(null), 401).await;
    request(&state, &admin, "/api/auth/verify", json!(null), 200).await;
    assert!(sign_in(&state, "scoped_u", OLD).await.is_ok());
}

#[tokio::test]
async fn logout_closes_idle_socket_and_late_traffic_cannot_change_new_presence() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let admin = Arc::new(auth::WebSession::authenticate(&conn, &admin).unwrap());
    let prior = Arc::new(auth::WebSession::authenticate(&conn, &member).unwrap());
    let (updates, observer) = watch::channel(());
    let mut rx = start(&state, &prior, &updates);
    connected(&mut rx, true).await;
    request(&state, &member, "/api/presence/heartbeat", json!({}), 200).await;

    let Json(()) = crate::web::account_management::logout(
        State(state.clone()),
        axum::Extension(admin),
        axum::Extension(updates.clone()),
        Path("u-scoped".into()),
    )
    .await
    .unwrap();
    assert!(observer.has_changed().unwrap());
    assert!(!state.presence.is_online("u-scoped"));
    closed(&mut rx).await;
    let delayed = || heartbeat_presence_web(State(state.clone()), axum::Extension(prior.clone()));
    assert!(matches!(
        delayed().await,
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    assert!(!state.presence.is_online("u-scoped"));

    let fresh = sign_in(&state, "scoped_u", OLD).await.unwrap().0.token;
    let current = Arc::new(auth::WebSession::authenticate(&conn, &fresh).unwrap());
    let mut rx = start(&state, &current, &updates);
    connected(&mut rx, true).await;
    assert!(matches!(
        delayed().await,
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    state
        .presence
        .close_socket(&prior, || panic!("stale disconnect"));
    assert!(state.presence.is_online("u-scoped"));
    assert!(current.check(&conn).is_ok());
}

#[tokio::test]
async fn failed_revocation_keeps_presence_and_credentials() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    request(&state, &member, "/api/presence/heartbeat", json!({}), 200).await;
    conn.execute_batch(
        "CREATE TRIGGER ignored_revoke BEFORE DELETE ON app_settings
         WHEN OLD.key='web_session_sha256:u-scoped'
         BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    request(&state, &admin, LOGOUT, json!({}), 500).await;
    assert!(state.presence.is_online("u-scoped"));
    request(&state, &member, "/api/auth/verify", json!(null), 200).await;
}
