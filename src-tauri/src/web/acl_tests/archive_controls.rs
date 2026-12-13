use super::*;
use crate::{
    db,
    groups::{completion, run_control},
};

#[tokio::test]
async fn archived_controls_reject_queue_actions_even_when_legacy_work_is_still_pending() {
    let (_file, state, mut conn) = queue_fixture().await;
    conn.execute_batch(
        "UPDATE groups SET archived=1 WHERE id='g';
         UPDATE task_runs SET status='running',started_at=1 WHERE id='my-child';",
    )
    .unwrap();
    let mut events = state.tx.subscribe();
    let before: i64 = conn
        .query_row("SELECT count(*) FROM run_events", [], |r| r.get(0))
        .unwrap();
    for (action, task) in [
        ("clear", "other-wait"),
        ("jump", "other-wait"),
        ("reorder", "other-wait"),
        ("edit", "other-wait"),
        ("cancel", "other-wait"),
        ("skip", "other-fail"),
        ("retry", "other-fail"),
        ("terminate", "other-fail"),
        ("pause", "my-child"),
        ("append", "my-child"),
        ("continue_waiting", "my-child"),
        ("collab_retry", "parent"),
    ] {
        let body = json!({"groupId":"g","action":action,"runId":task,"instruction":"later"});
        let result = queue_request(&state, "u-admin", body).await;
        assert!(
            matches!(result, Err((StatusCode::FORBIDDEN, _))),
            "{action}: {result:?}"
        );
    }
    assert!(!run_control::check_silence(&mut conn, "my-child", 300001).unwrap());
    let control = QueueAction {
        group_id: "g".into(),
        run_id: Some("my-child".into()),
        action: "append".into(),
        instruction: Some("late".into()),
        ..Default::default()
    };
    assert!(queue_access::act(&mut conn, None, &control).is_err());
    assert!(run_control::appended(&conn, "my-child").unwrap().is_empty());
    assert_eq!(
        conn.query_row("SELECT count(*) FROM run_events", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        before
    );
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn archived_controls_reject_legacy_cancel_retry_and_human_review() {
    let (_file, state, mut conn) = queue_fixture().await;
    conn.execute_batch(
        "UPDATE groups SET archived=1 WHERE id='g';
         UPDATE task_runs SET status='awaiting_review',review_status='pending' WHERE id='other-wait';"
    ).unwrap();
    let mut events = state.tx.subscribe();
    let admin = || claims("u-admin", "admin");
    assert!(matches!(
        cancel_run_web(State(state.clone()), admin(), Path("my-child".into())).await,
        Err((StatusCode::FORBIDDEN, _))
    ));
    assert!(matches!(
        retry_run_web(State(state.clone()), admin(), Path("other-fail".into())).await,
        Err((StatusCode::FORBIDDEN, _))
    ));
    for run in ["other-wait", "parent"] {
        let review = Json(SetRunReviewBody {
            decision: "rejected".into(),
        });
        assert!(matches!(
            set_run_review_web(State(state.clone()), admin(), Path(run.into()), review).await,
            Err((StatusCode::FORBIDDEN, _))
        ));
    }
    assert!(completion::human_review(&conn, "other-wait", "rejected").is_err());
    assert!(queue_access::retry(&mut conn, None, "other-fail").is_err());
    assert!(queue_access::cancel(&mut conn, None, "my-child").is_err());
    assert!(db::cancel_run(&conn, "my-child").is_err());
    assert!(db::retry_run(&conn, "parent").is_err());
    assert_eq!(
        conn.query_row("SELECT count(*) FROM task_runs", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        4
    );
    assert!(events.try_recv().is_err());
    conn.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    assert!(completion::human_review(&conn, "other-wait", "rejected").unwrap());
}

#[tokio::test]
async fn archived_controls_preserve_personal_drafts_until_restore_or_membership_revocation() {
    let (_file, state, conn) = version_fixture().await;
    conn.execute_batch("DELETE FROM task_runs; UPDATE project_versions SET status='released',released_at=2 WHERE id='v';").unwrap();
    let actor = || claims("u-scoped", "scoped");
    let draft = || {
        Json(waiting::Input {
            sender_member_id: "sm".into(),
            content: "private draft".into(),
            mention_member_ids: vec!["a".into()],
        })
    };
    let save =
        || save_waiting_request_web(State(state.clone()), actor(), Path("g".into()), draft());
    let entry = save().await.unwrap().0;
    let key = || Path(("g".into(), entry.id.clone()));
    let remove = || remove_waiting_request_web(State(state.clone()), actor(), key());
    conn.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    assert!(matches!(remove().await, Err((StatusCode::FORBIDDEN, _))));
    assert!(matches!(save().await, Err((StatusCode::FORBIDDEN, _))));
    let result = send_waiting_request_web(
        State(state.clone()),
        actor(),
        key(),
        Json(SendWaitingInput {
            version_id: "v".into(),
        }),
    )
    .await;
    assert!(matches!(result, Err((StatusCode::FORBIDDEN, _))));
    assert_eq!(
        waiting::list(&conn, "g", Some("u-scoped")).unwrap()[0].id,
        entry.id
    );
    assert!(waiting::list(&conn, "g", Some("u-admin"))
        .unwrap()
        .is_empty());
    assert!(get_runs(&conn, "g").unwrap().is_empty());
    conn.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    let _ = remove().await.unwrap();
    let _ = save().await.unwrap();
    conn.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    conn.execute(
        "INSERT INTO app_settings(key,value) VALUES('web_account_status:u-scoped','disabled')",
        [],
    )
    .unwrap();
    assert!(waiting::list(&conn, "g", Some("u-scoped")).is_err());
    conn.execute(
        "DELETE FROM app_settings WHERE key='web_account_status:u-scoped'",
        [],
    )
    .unwrap();
    let _ = remove_member_web(
        State(state.clone()),
        claims("u-admin", "admin"),
        Path(("g".into(), "sm".into())),
    )
    .await
    .unwrap();
    assert!(waiting::list(&conn, "g", Some("u-scoped")).is_err());
    conn.execute("UPDATE members SET is_active=1 WHERE id='sm'", [])
        .unwrap();
    assert!(waiting::list(&conn, "g", Some("u-scoped"))
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn archived_controls_history_stays_scoped_to_the_original_group() {
    let (_file, state, conn) = queue_fixture().await;
    conn.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    let viewer = || claims("u-scoped", "scoped");
    let history = || list_runs_web(State(state.clone()), viewer(), Path("g".into()));
    let active = || list_active_runs_web(State(state.clone()), viewer(), Path("g".into()));
    let phases = || get_run_phases_web(State(state.clone()), viewer(), Path("parent".into()));
    let delivery = || get_run_delivery_web(State(state.clone()), viewer(), Path("parent".into()));
    assert!(history()
        .await
        .unwrap()
        .iter()
        .any(|run| run.id == "parent"));
    assert!(!active().await.unwrap().is_empty());
    assert!(phases().await.is_ok());
    assert!(delivery().await.is_ok());
    conn.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
        .unwrap();
    assert!(matches!(history().await, Err((StatusCode::FORBIDDEN, _))));
    assert!(matches!(active().await, Err((StatusCode::FORBIDDEN, _))));
    assert!(matches!(phases().await, Err((StatusCode::FORBIDDEN, _))));
    assert!(matches!(delivery().await, Err((StatusCode::FORBIDDEN, _))));
}

#[tokio::test]
async fn archived_controls_late_worker_cannot_reopen_a_cancelled_run() {
    use crate::groups::{lifecycle, queue_lifecycle};
    let (_file, _state, mut conn) = queue_fixture().await;
    conn.execute(
        "UPDATE task_runs SET status='running',started_at=1 WHERE id='my-child'",
        [],
    )
    .unwrap();
    let snapshot = json!(lifecycle::preview(&mut conn, None, "g", true).unwrap());
    assert_eq!(snapshot["running"], 1);
    lifecycle::apply(&conn, None, "g", true, snapshot["confirmation"].as_str()).unwrap();
    assert!(
        queue_lifecycle::fail(&mut conn, "my-child", "late callback")
            .unwrap()
            .is_none()
    );
    assert!(get_runs(&conn, "g")
        .unwrap()
        .iter()
        .any(|run| run.id == "my-child" && run.status == "cancelled"));
    let pending: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM run_events WHERE run_id='my-child' AND kind='queue_pending'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(pending, 0);
    let restore = json!(lifecycle::preview(&mut conn, None, "g", false).unwrap());
    assert_eq!(restore["confirmation"], serde_json::Value::Null);
}
