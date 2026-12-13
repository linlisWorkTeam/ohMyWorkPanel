use super::account_management::{request, tokens};
use super::*;
use crate::db;
const DETECT: &str = "/api/members/a/detect";
fn seed(c: &rusqlite::Connection) {
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('a','g','agent','A','','',1),('b','g','chatbot','B','','',2),('x','g','agent','X','','',3);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
        VALUES('a','mock','unavailable',1),('b','chatbot-custom','ready',1),('x','retired-adapter','unknown',1);
        UPDATE groups SET admin_member_id='a' WHERE id='g';").unwrap();
}

#[tokio::test]
async fn availability_gate_authorized_local_detection_recovers_without_dispatch() {
    let (file, state, c) = fixture().await;
    seed(&c);
    let (admin, user) = tokens(&state).await;
    let detect = |status| request(&state, &admin, DETECT, json!({}), status);
    request(&state, &user, DETECT, json!({}), 403).await;
    request(&state, &admin, DETECT, json!({"memberId":"x"}), 400).await;
    request(&state, &admin, "/api/members/x/detect", json!({}), 403).await;
    request(
        &state,
        &admin,
        "/api/members/a/detect?adapter=mock",
        json!({}),
        400,
    )
    .await;
    assert_eq!(
        db::require_available_executor(&c, "a").unwrap_err(),
        db::UNAVAILABLE
    );
    for (start, end) in [
        (
            "UPDATE agent_profiles SET runtime_status='disabled' WHERE member_id='a'",
            "UPDATE agent_profiles SET runtime_status='unavailable' WHERE member_id='a'",
        ),
        (
            "UPDATE groups SET archived=1 WHERE id='g'",
            "UPDATE groups SET archived=0 WHERE id='g'",
        ),
        (
            "UPDATE members SET is_active=0 WHERE id='a'",
            "UPDATE members SET is_active=1 WHERE id='a'",
        ),
        (
            "UPDATE agent_profiles SET system_locked=1 WHERE member_id='a'",
            "UPDATE agent_profiles SET system_locked=0 WHERE member_id='a'",
        ),
        (
            "INSERT INTO app_settings(key,value) VALUES('member.retiring.a','remove')",
            "DELETE FROM app_settings WHERE key='member.retiring.a'",
        ),
    ] {
        c.execute(start, []).unwrap();
        detect(403).await;
        c.execute(end, []).unwrap();
    }
    c.execute(
        "UPDATE agent_profiles SET runtime_status='missing' WHERE member_id='a'",
        [],
    )
    .unwrap();
    assert_eq!(
        db::require_available_executor(&c, "a").unwrap_err(),
        db::UNAVAILABLE
    );
    let mut events = state.tx.subscribe();
    assert_eq!(detect(200).await, "ready");
    assert!(events.try_recv().unwrap().contains("group_updated"));
    drop(c);
    let c = db::open_db(file.path()).unwrap();
    db::require_available_executor(&c, "a").unwrap();
    let count: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM task_runs WHERE group_id='g'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    c.execute("UPDATE users SET is_admin=0 WHERE id='u-admin'", [])
        .unwrap();
    detect(403).await;
    let _ = sign_in(&state, "admin_u", "temporary test password")
        .await
        .unwrap();
    detect(401).await;
}

#[tokio::test]
async fn availability_gate_chatbot_rechecks_real_configuration_without_contacting_provider() {
    let (_file, state, c) = fixture().await;
    seed(&c);
    let (admin, _) = tokens(&state).await;
    let detect = || request(&state, &admin, "/api/members/b/detect", json!({}), 200);
    let unavailable = || {
        assert_eq!(
            db::require_available_executor(&c, "b").unwrap_err(),
            db::UNAVAILABLE
        )
    };
    unavailable();
    assert_eq!(detect().await, "unavailable");
    db::set_member_api_key(&c, "b", Some("test-key")).unwrap();
    unavailable();
    db::set_member_api_url(&c, "b", Some("https://example.invalid/v1")).unwrap();
    db::require_available_executor(&c, "b").unwrap();
    assert_eq!(detect().await, "ready");
    c.execute(
        "UPDATE agent_profiles SET api_key='v1:bad' WHERE member_id='b'",
        [],
    )
    .unwrap();
    unavailable();
    assert_eq!(detect().await, "unavailable");
    db::set_member_api_key(&c, "b", Some("test-key")).unwrap();
    db::set_member_api_url(&c, "b", Some("http://")).unwrap();
    unavailable();
    db::set_member_api_url(&c, "b", Some("https://example.invalid/v1")).unwrap();
    db::set_member_api_key(&c, "b", None).unwrap();
    unavailable();
}

#[tokio::test]
async fn availability_gate_rejects_stale_detection_and_does_not_repair_cli_with_model_edits() {
    let (_file, _state, c) = fixture().await;
    seed(&c);
    let probe = crate::agents::availability::probe(&c, "a").unwrap();
    db::set_member_model(&c, "a", Some("another")).unwrap();
    assert_eq!(
        db::require_available_executor(&c, "a").unwrap_err(),
        db::UNAVAILABLE
    );
    c.execute(
        "UPDATE agent_profiles SET adapter='codex' WHERE member_id='a'",
        [],
    )
    .unwrap();
    assert!(probe.save(&c, "a", true).is_err());
    assert_eq!(
        db::require_available_executor(&c, "a").unwrap_err(),
        db::UNAVAILABLE
    );
    db::set_member_executable(&c, "a", Some("other/codex")).unwrap();
    assert_eq!(
        db::get_member(&c, "a").unwrap().runtime_status.as_deref(),
        Some("unknown")
    );
    db::require_available_executor(&c, "a").unwrap();
}
