use super::account_management::{request, request_method, tokens};
use super::leave::{enrolled, status};
use super::*;
use crate::db;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

async fn preview(state: &Arc<AppState>, token: &str, archived: bool) -> Value {
    request(
        state,
        token,
        &format!("/api/groups/g/archive-preview?archived={archived}"),
        Value::Null,
        200,
    )
    .await
}
async fn apply(state: &Arc<AppState>, token: &str, input: Value, expected: u16) -> Value {
    request_method(
        state,
        token,
        "PUT",
        "/api/groups/g/archive",
        input,
        expected,
    )
    .await
}
fn confirm(preview: &Value) -> Value {
    json!({"archived":preview["archived"],"confirmation":preview["confirmation"]})
}

#[tokio::test]
async fn lifecycle_old_entry_cannot_archive_ongoing_work() {
    let (_file, state, conn, admin, _member) = enrolled().await;
    apply(&state, &admin, json!({"archived":true}), 409).await;
    assert!(!db::get_group(&conn, "g").unwrap().archived);
    assert_eq!(status(&conn, "working"), "running");
}

#[tokio::test]
async fn lifecycle_creator_or_platform_admin_only_and_no_system_group() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let id = crate::groups::guide::GROUP;
    request(
        &state,
        &admin,
        &format!("/api/groups/{id}/archive-preview?archived=true"),
        Value::Null,
        403,
    )
    .await;
    request_method(
        &state,
        &admin,
        "PUT",
        &format!("/api/groups/{id}/archive"),
        json!({"archived":true}),
        403,
    )
    .await;
    request(
        &state,
        &member,
        "/api/groups/g/archive-preview?archived=true",
        Value::Null,
        403,
    )
    .await;
    apply(&state, &member, json!({"archived":true}), 403).await;
    conn.execute("UPDATE groups SET owner_member_id='sm' WHERE id='g'", [])
        .unwrap();
    let plan = preview(&state, &member, true).await;
    assert_eq!(
        plan,
        json!({"groupId":"g","archived":true,"running":0,"queued":0,"waiting":0,"goals":0,"confirmation":null,"blockedReason":null})
    );
    assert_eq!(
        apply(&state, &member, confirm(&plan), 200).await["archived"],
        true
    );
    assert_eq!(
        apply(&state, &admin, json!({"archived":false}), 200).await["archived"],
        false
    );
    conn.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
        .unwrap();
    apply(&state, &member, json!({"archived":true}), 403).await;
    apply(
        &state,
        &admin,
        json!({"archived":true,"userId":"u-scoped"}),
        400,
    )
    .await;
}

#[tokio::test]
async fn lifecycle_approval_binds_session_group_direction_state_and_exact_work() {
    let (_file, state, conn, admin, member) = enrolled().await;
    conn.execute("UPDATE groups SET owner_member_id='sm' WHERE id='g'", [])
        .unwrap();
    let plan = preview(&state, &admin, true).await;
    assert_eq!(plan["running"], 1);
    assert_eq!(plan["queued"], 2);
    assert!(plan["confirmation"].is_string());
    assert!(!plan.to_string().contains("working"));
    let mut wrong = confirm(&plan);
    wrong["archived"] = json!(false);
    apply(&state, &admin, wrong, 409).await;
    apply(&state, &member, confirm(&plan), 409).await;
    let mine = preview(&state, &member, true).await;
    conn.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
        .unwrap();
    apply(&state, &member, confirm(&mine), 403).await;
    request_method(
        &state,
        &admin,
        "PUT",
        "/api/groups/other/archive",
        confirm(&plan),
        409,
    )
    .await;
    let old = auth::WebSession::authenticate(&conn, &admin).unwrap();
    let (new_admin, _) = tokens(&state).await;
    let delayed = crate::groups::lifecycle::apply(
        &conn,
        Some(&old),
        "g",
        true,
        plan["confirmation"].as_str(),
    );
    assert!(matches!(
        delayed,
        Err(crate::groups::lifecycle::Error::Session(
            auth::SessionError::Invalid
        ))
    ));
    apply(&state, &admin, confirm(&plan), 401).await;
    apply(&state, &new_admin, confirm(&plan), 409).await;
    let current = preview(&state, &new_admin, true).await;
    conn.execute(
        "UPDATE task_runs SET status='running' WHERE id='waiting'",
        [],
    )
    .unwrap();
    apply(&state, &new_admin, confirm(&current), 409).await;
    conn.execute(
        "UPDATE task_runs SET status='completed' WHERE id='waiting'",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at)
          VALUES('replacement','g','mine','bot',0,'queued',1)",
        [],
    )
    .unwrap();
    apply(&state, &new_admin, confirm(&current), 409).await;
    let before = preview(&state, &new_admin, true).await;
    conn.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    apply(&state, &new_admin, confirm(&before), 409).await;
    apply(&state, &new_admin, json!({"archived":false}), 409).await;
    let restore = preview(&state, &new_admin, false).await;
    assert!(restore["confirmation"].is_string());
    assert_eq!(
        apply(&state, &new_admin, confirm(&restore), 200).await["archived"],
        false
    );
    assert_eq!(status(&conn, "replacement"), "cancelled");
    apply(&state, &new_admin, confirm(&restore), 409).await;
}

#[tokio::test]
async fn lifecycle_signals_only_after_a_successful_commit_and_never_replays_cancelled_runs() {
    let (file, state, conn, admin, _member) = enrolled().await;
    let mut events = state.tx.subscribe();
    let running = Arc::new(AtomicBool::new(false));
    let other = Arc::new(AtomicBool::new(false));
    state.sched.cancellations.lock().unwrap().extend([
        ("working".into(), running.clone()),
        ("remote".into(), other.clone()),
    ]);
    let plan = preview(&state, &admin, true).await;
    conn.execute_batch("CREATE TRIGGER ignore_archive BEFORE UPDATE OF archived ON groups WHEN NEW.id='g' BEGIN SELECT RAISE(IGNORE); END;").unwrap();
    apply(&state, &admin, confirm(&plan), 500).await;
    assert_eq!(status(&conn, "working"), "running");
    assert_eq!(status(&conn, "waiting"), "queued");
    assert!(!running.load(Ordering::SeqCst));
    assert!(events.try_recv().is_err());
    conn.execute_batch("DROP TRIGGER ignore_archive;").unwrap();
    assert_eq!(
        apply(&state, &admin, confirm(&plan), 200).await["archived"],
        true
    );
    let event: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "group_updated");
    assert_eq!(event["groupId"], "g");
    assert!(running.load(Ordering::SeqCst));
    assert!(!other.load(Ordering::SeqCst));
    assert_eq!(status(&conn, "remote"), "queued");
    drop(conn);
    db::init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    assert!(db::get_group(&conn, "g").unwrap().archived);
    assert_eq!(
        apply(&state, &admin, json!({"archived":false}), 200).await["archived"],
        false
    );
    for id in ["working", "waiting", "peer"] {
        assert_eq!(status(&conn, id), "cancelled");
    }
}

#[tokio::test]
async fn lifecycle_git_operation_blocks_even_previously_approved_work() {
    let (_file, state, conn, admin, _member) = enrolled().await;
    let approved = preview(&state, &admin, true).await;
    conn.execute_batch(
        "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
        VALUES('v','g','v1','draft','planning',1,1);",
    )
    .unwrap();
    db::set_setting_str(
        &conn,
        "version.git-release.operation.v",
        r#"{"status":"pending"}"#,
    )
    .unwrap();
    let blocked = preview(&state, &admin, true).await;
    assert!(blocked["confirmation"].is_null());
    assert!(blocked["blockedReason"]
        .as_str()
        .is_some_and(|reason| reason.contains("Git")));
    apply(&state, &admin, confirm(&approved), 409).await;
    apply(&state, &admin, confirm(&blocked), 409).await;
    assert_eq!(status(&conn, "working"), "running");
    assert!(!db::get_group(&conn, "g").unwrap().archived);
}
