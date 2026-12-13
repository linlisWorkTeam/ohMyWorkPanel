use super::account_management::{request_method, tokens};
use super::*;
use serde_json::Value;

const CLI: &str = "/api/groups/g/members/cli-agent/cli";

#[tokio::test]
async fn cli_switch_rechecks_live_admin_group_and_original_adapter() {
    let (_file, state, conn) = fixture().await;
    let (admin, user) = tokens(&state).await;
    conn.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
    VALUES ('other','other','.','owner',1);
    INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
    VALUES('cli-agent','g','agent','CLI','','',1);
    INSERT INTO agent_profiles(member_id,adapter,api_key,model,runtime_status,updated_at)
    VALUES('cli-agent','codex','private-key','old','ready',1);",
    )
    .unwrap();
    let put = |body: Value, expected| request_method(&state, &admin, "PUT", CLI, body, expected);
    let input = json!({"expectedAdapter":"codex","adapter":"cursor"});
    let mut events = state.tx.subscribe();
    request_method(&state, &user, "PUT", CLI, input.clone(), 403).await;
    request_method(
        &state,
        &admin,
        "PUT",
        "/api/groups/other/members/cli-agent/cli",
        input.clone(),
        403,
    )
    .await;
    for invalid in [
        json!({"adapter":"cursor"}),
        json!({"expectedAdapter":"codex","adapter":"mock"}),
        json!({"expectedAdapter":"codex","adapter":"cursor","executablePath":"untrusted"}),
    ] {
        put(invalid, 400).await;
    }
    assert!(events.try_recv().is_err());
    let saved = put(input.clone(), 200).await;
    assert_eq!(saved["id"], "cli-agent");
    assert_eq!(saved["adapter"], "cursor");
    assert_eq!(saved["apiKeySet"], false);
    assert_eq!(saved["runtimeStatus"], "unknown");
    assert!(!saved.to_string().contains("private-key"));
    let event: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "group_updated");
    assert_eq!(event["groupId"], "g");
    put(input, 409).await;
    assert!(events.try_recv().is_err());
    conn.execute("UPDATE users SET is_admin=0 WHERE id='u-admin'", [])
        .unwrap();
    let next = json!({"expectedAdapter":"cursor","adapter":"dsh"});
    put(next.clone(), 403).await;
    conn.execute("UPDATE users SET is_admin=1 WHERE id='u-admin'", [])
        .unwrap();
    let _ = sign_in(&state, "admin_u", "temporary test password")
        .await
        .unwrap();
    put(next, 401).await;
    assert_eq!(
        crate::db::get_member(&conn, "cli-agent")
            .unwrap()
            .adapter
            .as_deref(),
        Some("cursor")
    );
}
