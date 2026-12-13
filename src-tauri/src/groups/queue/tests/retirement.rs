use super::*;

fn status(conn: &Connection, id: &str) -> String {
    conn.query_row("SELECT status FROM task_runs WHERE id=?1", [id], |r| {
        r.get(0)
    })
    .unwrap()
}

#[test]
fn remove_only_assigned_waiting_including_derived_and_background() {
    let (_file, mut conn) = fixture();
    let running = enqueue(&conn, "m1", "a");
    conn.execute(
        "UPDATE task_runs SET status='running' WHERE id=?1",
        [&running],
    )
    .unwrap();
    let same = enqueue(&conn, "m1", "b");
    let waiting = enqueue(&conn, "m1", "a");
    let derived = db::create_task_run(&conn, "g", "m2", "a", Some(&same), 1).unwrap();
    db::insert_run_event(&conn, &derived, "delegated", "{}").unwrap();
    let background = db::create_task_run(&conn, "g", "m3", "a", None, 0).unwrap();
    let failed = enqueue(&conn, "m1", "a");
    fail(&conn, &failed);
    act(&conn, action("jump", &same)).unwrap();
    let tx = conn.transaction().unwrap();
    withdrawal::cancel_assigned(&tx, "g", "a").unwrap();
    tx.commit().unwrap();
    for id in [waiting, derived, background] {
        assert_eq!(status(&conn, &id), "cancelled");
    }
    assert_eq!(status(&conn, &running), "running");
    assert_eq!(status(&conn, &same), "queued");
    assert_eq!(status(&conn, &failed), "failed");
    let state = snapshot(&conn, "g").unwrap();
    assert_eq!(state.pending[0].run_id, failed);
    assert!(state.waiting[0].priority);
    assert_eq!(state.waiting[0].run_id, same);
}

fn review_pair(conn: &Connection) -> (String, String) {
    let parent = enqueue(conn, "m1", "a");
    conn.execute(
        "UPDATE task_runs SET status='awaiting_review',review_status='pending',
             reviewer_member_id='b',output_message_id='out' WHERE id=?1",
        [&parent],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO messages VALUES('out','g','a',?1,'ready','completed',2)",
        [&parent],
    )
    .unwrap();
    let review = db::create_task_run(conn, "g", "out", "b", Some(&parent), 1).unwrap();
    db::insert_run_event(conn, &review, "review_request", "{}").unwrap();
    (parent, review)
}

#[test]
fn removing_queued_reviewer_returns_parent_for_manual_review() {
    let (_file, mut conn) = fixture();
    let (parent, review) = review_pair(&conn);
    let tx = conn.transaction().unwrap();
    withdrawal::cancel_assigned(&tx, "g", "b").unwrap();
    tx.commit().unwrap();
    let manual: bool = conn
        .query_row(
            "SELECT reviewer_member_id IS NULL AND review_status='pending'
               AND status='awaiting_review' AND error_message LIKE '%人工%' FROM task_runs WHERE id=?1",
            [&parent],
            |r| r.get(0),
        )
        .unwrap();
    assert!(manual);
    assert_eq!(status(&conn, &review), "cancelled");
}

#[test]
fn stale_queue_cannot_promote_or_edit_a_retiring_chatbot() {
    let (_file, conn) = fixture();
    let waiting = enqueue(&conn, "m1", "c");
    let other = enqueue(&conn, "m2", "a");
    db::set_setting_str(&conn, "member.retiring.c", "purge").unwrap();
    let mut edit = action("edit", &waiting);
    edit.instruction = Some("change".into());
    let mut reorder = action("reorder", "");
    reorder.order = Some(vec![waiting.clone(), other.clone()]);
    for request in [edit, action("jump", &waiting), reorder] {
        assert!(act(&conn, request).is_err());
    }
    assert!(instruction(&conn, &waiting).unwrap().is_none());
    act(&conn, action("jump", &other)).unwrap();
    act(&conn, action("cancel", &waiting)).unwrap();
    assert_eq!(status(&conn, &waiting), "cancelled");
}

#[test]
fn failed_can_retry_only_with_an_available_replacement() {
    let (_file, conn) = fixture();
    let failed = enqueue(&conn, "m1", "a");
    fail(&conn, &failed);
    db::set_setting_str(&conn, "member.retiring.a", "remove").unwrap();
    db::set_setting_str(&conn, "member.retiring.c", "purge").unwrap();
    assert!(act(&conn, action("retry", &failed)).is_err());
    let mut retry = action("retry", &failed);
    retry.agent_member_id = Some("c".into());
    assert!(act(&conn, retry.clone()).is_err());
    retry.agent_member_id = Some("b".into());
    let new_id = act(&conn, retry).unwrap().unwrap();
    let state = snapshot(&conn, "g").unwrap();
    assert_eq!(state.waiting[0].run_id, new_id);
    assert_eq!(state.waiting[0].agent_member_id, "b");
    assert_eq!(status(&conn, &failed), "failed");
    assert!(state.pending.is_empty());
}

#[test]
fn ignored_review_handoff_rolls_back_cancellation() {
    let (_file, mut conn) = fixture();
    let (_, review) = review_pair(&conn);
    conn.execute_batch(
        "CREATE TRIGGER ignore_review BEFORE UPDATE OF reviewer_member_id ON task_runs
        WHEN OLD.reviewer_member_id='b' BEGIN SELECT RAISE(IGNORE); END",
    )
    .unwrap();
    let tx = conn.transaction().unwrap();
    assert!(withdrawal::cancel_assigned(&tx, "g", "b").is_err());
    drop(tx);
    assert_eq!(status(&conn, &review), "queued");
}

#[test]
fn stale_output_reference_cannot_retire_another_groups_stream() {
    let (_file, mut conn) = fixture();
    let first = enqueue(&conn, "m1", "a");
    let second = enqueue(&conn, "m2", "a");
    conn.execute_batch("INSERT INTO messages VALUES ('foreign','other','x','different','unfinished','streaming',1);").unwrap();
    conn.execute(
        "UPDATE task_runs SET output_message_id='foreign' WHERE id=?1",
        [&second],
    )
    .unwrap();
    let tx = conn.transaction().unwrap();
    assert!(withdrawal::cancel_assigned(&tx, "g", "a").is_err());
    drop(tx);
    assert_eq!(status(&conn, &first), "queued");
    assert_eq!(status(&conn, &second), "queued");
    let streaming: bool = conn
        .query_row(
            "SELECT status='streaming' FROM messages WHERE id='foreign'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(streaming);
}
