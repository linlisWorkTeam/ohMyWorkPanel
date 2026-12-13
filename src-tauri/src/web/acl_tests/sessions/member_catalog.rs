use super::account_management::{request, tokens};
use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
const ENDPOINT: &str = "/api/groups/g/members/bot/model-catalog";

async fn catalog(c: &rusqlite::Connection) -> TcpListener {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
    VALUES('bot','g','chatbot','Bot','','',1),('a','g','agent','A','','',1);
    INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at,model,api_key)
    VALUES('bot','chatbot-custom','ready',1,'original','catalog-secret'),('a','codex','ready',1,NULL,'peer-secret');").unwrap();
    c.execute(
        "UPDATE agent_profiles SET api_url=?1",
        [format!("http://{}/v1/", listener.local_addr().unwrap())],
    )
    .unwrap();
    listener
}
fn body() -> serde_json::Value {
    json!({"expectedAdapter":"chatbot-custom"})
}

async fn respond(listener: &TcpListener, status: &str, body: &str, change: impl FnOnce()) {
    let (mut peer, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        request.push(peer.read_u8().await.unwrap());
        assert!(request.len() < 4096);
    }
    let request = String::from_utf8(request).unwrap();
    assert!(request.starts_with("GET /v1/models HTTP/"));
    assert!(request.contains("Authorization: Bearer catalog-secret\r\n"));
    change();
    let data = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    peer.write_all(data.as_bytes()).await.unwrap();
}
#[tokio::test]
async fn member_catalog_requires_admin_exact_worker_and_explicit_adapter() {
    let (_file, state, c) = fixture().await;
    let listener = catalog(&c).await;
    let (admin, user) = tokens(&state).await;
    request(&state, &user, ENDPOINT, body(), 403).await;
    request(
        &state,
        &admin,
        &ENDPOINT.replace("/g/", "/other/"),
        body(),
        403,
    )
    .await;
    request(
        &state,
        &admin,
        ENDPOINT,
        json!({"expectedAdapter":"codex"}),
        409,
    )
    .await;
    request(
        &state,
        &admin,
        ENDPOINT,
        json!({"expectedAdapter":"chatbot-custom","url":"x"}),
        400,
    )
    .await;
    request(&state, &admin, ENDPOINT, json!({}), 400).await;
    request(
        &state,
        &admin,
        ENDPOINT,
        json!({"expectedAdapter":" "}),
        400,
    )
    .await;
    let result = request(
        &state,
        &admin,
        &ENDPOINT.replace("bot/", "a/"),
        json!({"expectedAdapter":"codex"}),
        200,
    )
    .await;
    assert_eq!(
        result,
        json!({"memberId":"a","adapter":"codex","source":"fallback","models":[]})
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(40), listener.accept())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn member_catalog_only_the_members_get_and_never_changes_a_model() {
    let (_file, state, c) = fixture().await;
    let listener = catalog(&c).await;
    let (admin, _) = tokens(&state).await;
    let valid = r#"{"data":[{"id":"a/b:3"},{"id":"--flag"},{"id":"a/b:3"}]}"#;
    let redirect = format!(
        "302 Found\r\nLocation: http://{}/other",
        listener.local_addr().unwrap()
    );
    for (status, data, live) in [
        ("200 OK", valid, true),
        ("503 Error", valid, false),
        (&redirect[..], valid, false),
        (
            "200 OK",
            r#"{"data":[{"id":"prefix-catalog-secret"}]}"#,
            false,
        ),
        ("200 OK", "not json", false),
    ] {
        let (reply, _) = tokio::join!(
            request(&state, &admin, ENDPOINT, body(), 200),
            respond(&listener, status, data, || {})
        );
        let (source, models) = if live {
            ("live", json!(["a/b:3"]))
        } else {
            ("fallback", json!([]))
        };
        assert_eq!(
            reply,
            json!({"memberId":"bot","adapter":"chatbot-custom","source":source,"models":models})
        );
    }
    assert_eq!(
        crate::db::get_member(&c, "bot").unwrap().model.as_deref(),
        Some("original")
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(40), listener.accept())
            .await
            .is_err()
    );
}
#[tokio::test]
async fn member_catalog_rechecks_server_configuration_and_permission_after_fetch() {
    let (_file, state, c) = fixture().await;
    let listener = catalog(&c).await;
    let (admin, _) = tokens(&state).await;
    for (sql, status) in [
        (
            "UPDATE agent_profiles SET model='other' WHERE member_id='bot'",
            409,
        ),
        (
            "UPDATE agent_profiles SET api_key='other' WHERE member_id='bot'",
            409,
        ),
        (
            "UPDATE agent_profiles SET adapter='chatbot-deepseek' WHERE member_id='bot'",
            409,
        ),
        ("UPDATE users SET is_admin=0 WHERE id='u-admin'", 403),
        (
            "DELETE FROM app_settings WHERE key='web_session_sha256:u-admin'",
            401,
        ),
    ] {
        tokio::join!(
            request(&state, &admin, ENDPOINT, body(), status),
            respond(&listener, "200 OK", r#"{"data":[{"id":"stale"}]}"#, || {
                c.execute(sql, []).unwrap();
            })
        );
        c.execute("UPDATE agent_profiles SET api_key='catalog-secret',adapter='chatbot-custom' WHERE member_id='bot'", []).unwrap();
        c.execute("UPDATE users SET is_admin=1 WHERE id='u-admin'", [])
            .unwrap();
    }
}
