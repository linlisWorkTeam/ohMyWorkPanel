use super::account_management::{request, request_method};
use super::leave::{enrolled, status};
use super::*;
use crate::db;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

async fn plan(state: &Arc<AppState>, token: &str) -> Value {
    request(
        state,
        token,
        "/api/groups/g/deletion-preview",
        Value::Null,
        200,
    )
    .await
}
async fn remove(state: &Arc<AppState>, token: &str, p: &Value, code: u16) -> Value {
    request_method(
        state,
        token,
        "DELETE",
        "/api/groups/g",
        json!({"name":p["name"],"confirmation":p["confirmation"]}),
        code,
    )
    .await
}

#[tokio::test]
async fn deletion_rollback_keeps_running_work_and_success_signals_only_this_group() {
    let (file, state, c, admin, guest) = enrolled().await;
    c.execute("UPDATE groups SET group_kind='project' WHERE id='g'", [])
        .unwrap();
    let mut events = state.tx.subscribe();
    let running = Arc::new(AtomicBool::new(false));
    let other = Arc::new(AtomicBool::new(false));
    state.sched.cancellations.lock().unwrap().extend([
        ("working".into(), running.clone()),
        ("remote".into(), other.clone()),
    ]);
    let p = plan(&state, &admin).await;
    assert_eq!(p["running"], 1);
    assert_eq!(p["queued"], 2);
    remove(&state, &guest, &p, 403).await;
    let archive = request(
        &state,
        &admin,
        "/api/groups/g/archive-preview?archived=true",
        Value::Null,
        200,
    )
    .await;
    let mut wrong = p.clone();
    wrong["confirmation"] = archive["confirmation"].clone();
    remove(&state, &admin, &wrong, 409).await;
    c.execute_batch("CREATE TRIGGER stop_delete BEFORE DELETE ON groups WHEN OLD.id='g' BEGIN SELECT RAISE(IGNORE); END;").unwrap();
    remove(&state, &admin, &p, 500).await;
    assert!(!running.load(Ordering::SeqCst));
    assert!(events.try_recv().is_err());
    assert_eq!(status(&c, "working"), "running");
    assert_eq!(status(&c, "waiting"), "queued");
    c.execute_batch("DROP TRIGGER stop_delete;").unwrap();
    assert_eq!(remove(&state, &admin, &p, 200).await["groupId"], "g");
    assert!(running.load(Ordering::SeqCst));
    assert!(!other.load(Ordering::SeqCst));
    let mut notified = false;
    while let Ok(text) = events.try_recv() {
        let event: Value = serde_json::from_str(&text).unwrap();
        if event["kind"] == "group_deleted" {
            assert_eq!(event["groupId"], "g");
            assert!(!audience::visible(&c, "u-alone", &text));
            notified |= audience::visible(&c, "u-scoped", &text);
        }
    }
    assert!(notified);
    remove(&state, &admin, &p, 403).await;
    assert_eq!(status(&c, "remote"), "queued");
    drop(c);
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    assert!(db::get_group(&c, "g").is_err());
    assert!(db::get_group(&c, "other").is_ok());
    assert!(db::user_can_access_group(&c, "u-scoped", "other").unwrap());
}

#[tokio::test]
async fn deletion_previews_cannot_transfer_to_creator_or_survive_changed_tasks() {
    let (_file, state, c, admin, guest) = enrolled().await;
    c.execute(
        "UPDATE groups SET group_kind='project',owner_member_id='sm' WHERE id='g'",
        [],
    )
    .unwrap();
    let p = plan(&state, &admin).await;
    remove(&state, &guest, &p, 409).await;
    let mine = plan(&state, &guest).await;
    c.execute(
        "UPDATE task_runs SET status='completed' WHERE id='waiting'",
        [],
    )
    .unwrap();
    remove(&state, &guest, &mine, 409).await;
    let next = plan(&state, &guest).await;
    c.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
        .unwrap();
    remove(&state, &guest, &next, 403).await;
    c.execute("UPDATE members SET is_active=1 WHERE id='sm'", [])
        .unwrap();
    remove(&state, &guest, &plan(&state, &guest).await, 200).await;
}
