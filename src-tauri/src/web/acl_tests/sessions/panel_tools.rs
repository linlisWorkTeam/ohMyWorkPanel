use super::account_management::{request, request_method, tokens};
use super::*;
use serde_json::Value;

const PATH: &str = "/api/groups/g/members/a/panel-tools";

#[tokio::test]
async fn panel_tools_are_admin_only_and_require_an_idle_member_for_updates() {
    let (_file, state, c) = fixture().await;
    let (admin, user) = tokens(&state).await;
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('a','g','agent','A','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES('a','codex','ready',1);
        INSERT INTO messages VALUES('m','g','sm',NULL,'task','completed',1);").unwrap();
    let put = |body: Value, status| request_method(&state, &admin, "PUT", PATH, body, status);
    let input = json!({"contextLookup":false,"gitActions":true,"crossGroup":false});
    let mut events = state.tx.subscribe();
    request(&state, &user, PATH, Value::Null, 403).await;
    request_method(&state, &user, "PUT", PATH, input.clone(), 403).await;
    request(
        &state,
        &admin,
        "/api/groups/other/members/a/panel-tools",
        Value::Null,
        403,
    )
    .await;
    request(
        &state,
        &admin,
        "/api/groups/g/members/sm/panel-tools",
        Value::Null,
        403,
    )
    .await;
    for invalid in [
        json!({"contextLookup":false,"gitActions":true}),
        json!({"contextLookup":false,"gitActions":true,"crossGroup":false,"actor":"u-admin"}),
        json!({"contextLookup":null,"gitActions":true,"crossGroup":false}),
    ] {
        put(invalid, 400).await;
    }
    assert_eq!(
        request(&state, &admin, PATH, Value::Null, 200).await,
        json!({"contextLookup":true,"gitActions":true,"crossGroup":true})
    );
    assert!(events.try_recv().is_err());
    assert_eq!(put(input.clone(), 200).await, input);
    let event: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "group_updated");
    let run = crate::db::create_task_run(&c, "g", "m", "a", None, 0).unwrap();
    for status in ["queued", "running"] {
        c.execute("UPDATE task_runs SET status=?1 WHERE id=?2", [status, &run])
            .unwrap();
        assert_eq!(request(&state, &admin, PATH, Value::Null, 200).await, input);
        put(input.clone(), 409).await;
    }
    c.execute("UPDATE task_runs SET status='completed' WHERE id=?1", [run])
        .unwrap();
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    put(input.clone(), 403).await;
    c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    crate::db::set_setting_str(&c, "member.retiring.a", "remove").unwrap();
    put(input.clone(), 403).await;
    let _ = sign_in(&state, "admin_u", "temporary test password")
        .await
        .unwrap();
    put(input, 401).await;
}

#[tokio::test]
async fn panel_tools_stale_editor_cannot_restore_a_revoked_permission() {
    let (_file, state, c) = fixture().await;
    let (admin, _) = tokens(&state).await;
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('a','g','agent','A','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES('a','codex','ready',1);").unwrap();
    let put = |body: Value, status| request_method(&state, &admin, "PUT", PATH, body, status);
    let original = request(&state, &admin, PATH, Value::Null, 200).await;
    let mut first = original.clone();
    first["gitActions"] = json!(false);
    let mut stale = original.clone();
    stale["contextLookup"] = json!(false);
    for invalid in [
        Value::Null,
        json!({"gitActions":true}),
        json!([true, true, true]),
    ] {
        stale["expected"] = invalid;
        put(stale.clone(), 400).await;
    }
    stale["expected"] = original.clone();
    let mut change = first.clone();
    change["expected"] = original;
    assert_eq!(put(change, 200).await, first);
    let mut events = state.tx.subscribe();
    put(stale, 409).await;
    assert!(events.try_recv().is_err());
    assert_eq!(request(&state, &admin, PATH, Value::Null, 200).await, first);
    use crate::agents::panel_tools::{seal, Tool};
    assert_eq!(seal(&c, "a", Tool::GitActions, "legacy").unwrap(), None);
    assert_eq!(
        seal(&c, "a", Tool::ContextLookup, "legacy")
            .unwrap()
            .as_deref(),
        Some("legacy")
    );
}
