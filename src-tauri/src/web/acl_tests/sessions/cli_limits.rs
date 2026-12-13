use super::account_management::{request, request_method, tokens};
use super::*;
use serde_json::Value;

const PATH: &str = "/api/groups/g/members/a/cli-limits";

#[tokio::test]
async fn cli_limits_require_current_admin_matching_adapter_and_matching_restriction() {
    let (_file, state, c) = fixture().await;
    let (admin, user) = tokens(&state).await;
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('a','g','agent','A','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES('a','codex','ready',1);
        INSERT INTO messages VALUES('m','g','sm',NULL,'task','completed',1);").unwrap();
    let put = |input: Value, status| request_method(&state, &admin, "PUT", PATH, input, status);
    let enable = json!({"expectedAdapter":"codex","expectedRestricted":false,"restricted":true});
    let disable = json!({"expectedAdapter":"codex","expectedRestricted":true,"restricted":false});
    let saved = json!({"memberId":"a","adapter":"codex","restricted":true});
    let mut events = state.tx.subscribe();
    request(&state, &user, PATH, Value::Null, 403).await;
    request_method(&state, &user, "PUT", PATH, enable.clone(), 403).await;
    request(
        &state,
        &admin,
        "/api/groups/other/members/a/cli-limits",
        Value::Null,
        403,
    )
    .await;
    for bad in [
        json!({"expectedAdapter":"codex","restricted":true}),
        json!({"expectedAdapter":"codex","expectedRestricted":false,"restricted":true,"args":[]}),
    ] {
        put(bad, 400).await;
    }
    put(
        json!({"expectedAdapter":"cursor","expectedRestricted":false,"restricted":true}),
        409,
    )
    .await;
    assert!(events.try_recv().is_err());
    assert_eq!(put(enable.clone(), 200).await, saved);
    let event: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "group_updated");
    put(
        json!({"expectedAdapter":"codex","expectedRestricted":false,"restricted":false}),
        409,
    )
    .await;
    let switch = json!({"expectedAdapter":"codex","adapter":"opencode"});
    request_method(
        &state,
        &admin,
        "PUT",
        "/api/groups/g/members/a/cli",
        switch.clone(),
        409,
    )
    .await;
    assert!(events.try_recv().is_err());
    let run = crate::db::create_task_run(&c, "g", "m", "a", None, 0).unwrap();
    for status in ["queued", "running"] {
        c.execute("UPDATE task_runs SET status=?1 WHERE id=?2", [status, &run])
            .unwrap();
        assert_eq!(request(&state, &admin, PATH, Value::Null, 200).await, saved);
        put(disable.clone(), 409).await;
    }
    c.execute("UPDATE task_runs SET status='completed' WHERE id=?1", [run])
        .unwrap();
    put(disable.clone(), 200).await;
    request_method(
        &state,
        &admin,
        "PUT",
        "/api/groups/g/members/a/cli",
        switch,
        200,
    )
    .await;
    put(
        json!({"expectedAdapter":"opencode","expectedRestricted":false,"restricted":true}),
        400,
    )
    .await;
    put(enable.clone(), 409).await;
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    request(&state, &admin, PATH, Value::Null, 403).await;
    let _ = sign_in(&state, "admin_u", "temporary test password")
        .await
        .unwrap();
    put(enable, 401).await;
}
