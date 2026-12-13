use super::account_management::{request, request_method, tokens};
use super::*;
use serde_json::Value;

const PATH: &str = "/api/groups/g/members/a/effort";

#[tokio::test]
async fn effort_checks_admin_live_session_member_state_and_explicit_null() {
    let (_file, state, c) = fixture().await;
    let (admin, user) = tokens(&state).await;
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('a','g','agent','A','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES('a','codex','ready',1);
        INSERT INTO messages VALUES('m','g','sm',NULL,'task','completed',1);").unwrap();
    let put = |input: Value, status| request_method(&state, &admin, "PUT", PATH, input, status);
    let input = json!({"expectedAdapter":"codex","effort":"medium"});
    let saved = json!({"memberId":"a","adapter":"codex","effort":"medium"});
    let mut events = state.tx.subscribe();
    request(&state, &user, PATH, Value::Null, 403).await;
    request_method(&state, &user, "PUT", PATH, input.clone(), 403).await;
    request(
        &state,
        &admin,
        "/api/groups/other/members/a/effort",
        Value::Null,
        403,
    )
    .await;
    for bad in [
        json!({"expectedAdapter":"codex"}),
        json!({"effort":"high"}),
        json!({"expectedAdapter":"codex","effort":"extreme"}),
        json!({"expectedAdapter":"codex","effort":null,"id":"b"}),
    ] {
        put(bad, 400).await;
    }
    put(json!({"expectedAdapter":"cursor","effort":null}), 409).await;
    assert!(events.try_recv().is_err());
    assert_eq!(put(input.clone(), 200).await, saved);
    let event: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "group_updated");
    let run = crate::db::create_task_run(&c, "g", "m", "a", None, 0).unwrap();
    for status in ["queued", "running"] {
        c.execute("UPDATE task_runs SET status=?1 WHERE id=?2", [status, &run])
            .unwrap();
        assert_eq!(request(&state, &admin, PATH, Value::Null, 200).await, saved);
        put(input.clone(), 409).await;
    }
    c.execute("UPDATE task_runs SET status='completed' WHERE id=?1", [run])
        .unwrap();
    assert_eq!(
        put(json!({"expectedAdapter":"codex","effort":null}), 200).await,
        json!({"memberId":"a","adapter":"codex","effort":null})
    );
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    request(&state, &admin, PATH, Value::Null, 403).await;
    put(input.clone(), 403).await;
    c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    crate::db::set_setting_str(&c, "member.retiring.a", "remove").unwrap();
    request(&state, &admin, PATH, Value::Null, 403).await;
    put(input.clone(), 403).await;
    let _ = sign_in(&state, "admin_u", "temporary test password")
        .await
        .unwrap();
    put(input, 401).await;
}
