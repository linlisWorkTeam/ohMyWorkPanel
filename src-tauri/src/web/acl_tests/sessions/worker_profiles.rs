use super::account_management::{request, request_method, tokens};
use super::profile::{image, png_bytes};
use super::*;
use serde_json::Value;

const ONE: &str = "/api/groups/g/members/executor/profile";
const ALL: &str = "/api/groups/g/worker-profiles";

#[tokio::test]
async fn worker_profiles_only_return_prompts_to_current_platform_admin() {
    let (_file, state, conn) = fixture().await;
    let (admin, user) = tokens(&state).await;
    conn.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
        VALUES('other','x','.','x',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('executor','g','chatbot','old','','',1),('foreign','other','agent','F','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
        VALUES('executor','chatbot','ready',1),('foreign','codex','ready',1);",
    )
    .unwrap();
    let avatar = image(&png_bytes(64, false));
    let input = json!({"displayName":"new","roleDescription":"role","systemPrompt":"private","avatar":avatar});
    let mut events = state.tx.subscribe();
    request(&state, &user, ONE, Value::Null, 403).await;
    request(
        &state,
        &user,
        "/api/groups/other/worker-profiles",
        Value::Null,
        403,
    )
    .await;
    request_method(&state, &user, "PUT", ONE, input.clone(), 403).await;
    request_method(
        &state,
        &admin,
        "PUT",
        "/api/groups/g/members/foreign/profile",
        input.clone(),
        403,
    )
    .await;
    for bad in [
        json!({"displayName":"incomplete","roleDescription":"","systemPrompt":""}),
        json!({"displayName":"bad","roleDescription":"","systemPrompt":"","avatar":null,"id":"foreign"}),
    ] {
        request_method(&state, &admin, "PUT", ONE, bad, 400).await;
    }
    assert!(events.try_recv().is_err());
    assert_eq!(
        request_method(&state, &admin, "PUT", ONE, input.clone(), 200).await,
        input
    );
    let event: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "group_updated");
    assert_eq!(event["groupId"], "g");
    assert!(!event.to_string().contains("private"));
    assert_eq!(request(&state, &admin, ONE, Value::Null, 200).await, input);
    assert_eq!(
        request(&state, &user, ALL, Value::Null, 200).await,
        json!([{"memberId":"executor","avatar":avatar}])
    );
    let mut settings = request(&state, &user, "/api/settings", Value::Null, 200).await;
    assert!(!settings.to_string().contains("private"));
    settings["worker.prompt.executor"] = json!("ignored");
    request_method(&state, &admin, "PUT", "/api/settings", settings, 200).await;
    assert_eq!(request(&state, &admin, ONE, Value::Null, 200).await, input);
    conn.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
        .unwrap();
    request(&state, &user, ALL, Value::Null, 403).await;
    let _ = sign_in(&state, "admin_u", "temporary test password")
        .await
        .unwrap();
    request_method(&state, &admin, "PUT", ONE, input, 401).await;
    request(&state, &admin, ONE, Value::Null, 401).await;
}
