use super::*;
use serde_json::json;

fn event(c: &Connection, output: &str, kind: &str, count: i32) {
    let payload = json!({"outputMessageId":output,"kind":kind,"count":count});
    db::insert_run_event(c, "run", "context_read", &payload.to_string()).unwrap()
}

fn observe(c: &Connection, r: &TaskRun, tokens: u64, file: &str) {
    record(
        c,
        r,
        &Evidence {
            tokens: Some(tokens),
            files: vec![file.into()],
            ..Default::default()
        },
    )
    .unwrap()
}

fn read_card(c: &Connection) -> serde_json::Value {
    let r = db::get_runs(c, "g")
        .unwrap()
        .into_iter()
        .find(|r| r.id == "run")
        .unwrap();
    serde_json::to_value(r).unwrap()
}

fn message(c: &Connection, id: &str) -> crate::models::Message {
    let all = db::get_messages_recent(c, "g", 100).unwrap();
    db::project_messages_for_client(c, all)
        .unwrap()
        .into_iter()
        .find(|m| m.id == id)
        .unwrap()
}

#[test]
fn usage_is_latest_per_invocation_and_only_final_evidence_is_public() {
    let (file, mut c, r) = fixture();
    observe(&c, &r, 2, "private-1");
    observe(&c, &r, 8, "private-1");
    event(&c, "out", "knowledge", 0);
    observe(&c, &r, 3, "private-2");
    observe(&c, &r, 0, "private-2");
    event(&c, "out", "history", 5);
    event(&c, "out", "knowledge", 1);
    observe(&c, &r, 1, "public");
    observe(&c, &r, 4, "public");
    completion::finish(&mut c, &r.id).unwrap();
    drop(c);
    let c = db::open_db(file.path()).unwrap();
    let delivery = get(&c, "run").unwrap();
    assert_eq!(delivery.adapter.tokens, Some(15));
    assert_eq!(delivery.adapter.files, vec!["public"]);
    assert_eq!(
        read_card(&c)["contextReads"],
        json!([
          {"kind":"knowledge","count":0},{"kind":"history","count":5},{"kind":"knowledge","count":1}
        ])
    );
    let other = serde_json::to_value(db::get_runs(&c, "h").unwrap()).unwrap();
    assert!(other[0].get("contextReads").is_none());
}

#[test]
fn malformed_and_stale_events_cannot_synthesize_cost_or_display_private_input() {
    let (_file, c, r) = fixture();
    observe(&c, &r, 60, "first");
    event(&c, "other", "knowledge", 2);
    event(&c, "out", "private", 1);
    event(&c, "out", "history", 11);
    event(&c, "out", "knowledge", -1);
    db::insert_run_event(&c, "run", "context_read", "broken").unwrap();
    db::insert_run_event(
        &c,
        "run",
        "context_read",
        r#"{"outputMessageId":"out","kind":"history","count":1,"query":"secret"}"#,
    )
    .unwrap();
    observe(&c, &r, 75, "second");
    assert_eq!(get(&c, "run").unwrap().adapter.tokens, Some(75));
    assert!(read_card(&c).get("contextReads").is_none());
    event(&c, "out", "history", 1);
    assert_eq!(
        read_card(&c)["contextReads"],
        json!([{"kind":"history","count":1}])
    );
    c.execute_batch(
        "INSERT INTO messages VALUES('next','g','a','run','next reply','streaming',5);
    UPDATE task_runs SET output_message_id='next' WHERE id='run'",
    )
    .unwrap();
    assert!(read_card(&c).get("contextReads").is_none());
    assert_eq!(get(&c, "run").unwrap().adapter.tokens, None);
    assert_eq!(message(&c, "next").content, "next reply");
}

#[test]
fn active_reads_hold_partial_replies_and_hide_tools_after_completion() {
    let (_file, mut c, r) = fixture();
    event(&c, "out", "knowledge", 3);
    let content = apply_channel_delta("answer", "thinking", "private reasoning", false);
    let content = apply_channel_delta(&content, "artifact", "private tool", false);
    c.execute("UPDATE messages SET content=?1 WHERE id='out'", [content])
        .unwrap();
    assert!(!message(&c, "out").content.contains("answer"));
    assert!(!db::get_message_channel_text(&c, "g", "out", "final")
        .unwrap()
        .contains("answer"));
    completion::finish(&mut c, &r.id).unwrap();
    let m = message(&c, "out");
    assert!(m.content.contains("answer"));
    assert!(!m.has_artifact && !m.has_thinking);
    for channel in ["thinking", "artifact"] {
        assert!(db::get_message_channel_text(&c, "g", "out", channel)
            .unwrap()
            .is_empty());
    }
    assert_eq!(
        db::get_message_channel_text(&c, "g", "out", "final").unwrap(),
        "answer"
    );
}

#[test]
fn split_and_malformed_controls_are_never_visible_but_user_messages_and_prose_survive() {
    let (_file, c, _) = fixture();
    let query = "!context-read {\"query\":\"private\"}";
    c.execute("UPDATE messages SET content=?1 WHERE id='m'", [query])
        .unwrap();
    assert_eq!(message(&c, "m").content, query);
    assert_eq!(
        db::get_message_channel_text(&c, "g", "m", "final").unwrap(),
        query
    );
    for (status, text) in [
        ("streaming", "!contex"),
        ("failed", "  !context-read \nprivate"),
        (
            "completed",
            "preamble\n!context-read {\"secret\":true}\nprivate",
        ),
    ] {
        let content = apply_channel_delta(text, "artifact", "private log", false);
        c.execute(
            "UPDATE messages SET status=?1,content=?2 WHERE id='out'",
            params![status, content],
        )
        .unwrap();
        let projected = message(&c, "out");
        assert!(!projected.has_artifact);
        assert!(!projected.content.contains("!contex") && !projected.content.contains("private"));
        for channel in ["final", "artifact"] {
            let shown = db::get_message_channel_text(&c, "g", "out", channel).unwrap();
            assert!(!shown.contains("!contex") && !shown.contains("private"));
        }
    }
    let normal = "示例中的 !context-read 需要独立成行。";
    c.execute("UPDATE messages SET content=?1 WHERE id='out'", [normal])
        .unwrap();
    assert_eq!(message(&c, "out").content, normal);
    c.execute(
        "INSERT INTO messages VALUES('legacy','g','a',NULL,?1,'completed',4)",
        [query],
    )
    .unwrap();
    assert!(!message(&c, "legacy").content.contains("private"));
    assert!(!db::get_message_channel_text(&c, "g", "legacy", "final")
        .unwrap()
        .contains("private"));
}

#[test]
fn hidden_tool_query_cannot_unlock_a_private_final_response() {
    let (_file, c, _) = fixture();
    let body = apply_channel_delta(
        "private knowledge draft",
        "thinking",
        "!context-read {",
        false,
    );
    db::insert_run_event(&c, "run", "knowledge_request", "{}").unwrap();
    c.execute(
        "UPDATE messages SET status='completed',content=?1 WHERE id='out'",
        [body],
    )
    .unwrap();
    for shown in [
        message(&c, "out").content,
        db::get_message_channel_text(&c, "g", "out", "final").unwrap(),
    ] {
        assert!(!shown.contains("private"));
        assert!(!shown.contains("!context-read"));
    }
}

#[test]
fn intermediate_usage_survives_failure_without_disclosing_evidence_or_overflowing() {
    let (_file, c, r) = fixture();
    observe(&c, &r, u64::MAX, "private");
    event(&c, "out", "knowledge", 2);
    observe(&c, &r, 1, "private");
    c.execute(
        "UPDATE messages SET status='failed',content='error' WHERE id='out'",
        [],
    )
    .unwrap();
    let delivery = get(&c, "run").unwrap();
    assert_eq!(delivery.adapter.tokens, Some(u64::MAX));
    assert!(delivery.adapter.files.is_empty());
    assert!(delivery.reported == Evidence::default());
}

#[test]
fn delivery_metadata_must_not_redisplay_a_lookup_or_its_raw_payload() {
    let (_file, mut c, r) = fixture();
    let hidden = "!context-read {\"query\":\"private\"}";
    let body = format!(
        "answer\n!delivery {}",
        json!({"files":["public"],"tests":[hidden]})
    );
    c.execute("UPDATE messages SET content=?1 WHERE id='out'", [body])
        .unwrap();
    event(&c, "out", "knowledge", 2);
    record(
        &c,
        &r,
        &Evidence {
            diff: Some("[CONTEXT_RESULT]\nprivate".into()),
            tokens: Some(10),
            ..Default::default()
        },
    )
    .unwrap();
    completion::finish(&mut c, &r.id).unwrap();
    let result = get(&c, "run").unwrap();
    assert_eq!(result.adapter.tokens, Some(10));
    assert_eq!(result.reported.files, vec!["public"]);
    assert!(!serde_json::to_string(&result).unwrap().contains("private"));
    assert!(!message(&c, "out").content.contains("private"));
}

#[test]
fn a_window_of_messages_uses_only_each_tasks_own_read_receipts() {
    let (_file, c, _) = fixture();
    c.execute_batch("INSERT INTO messages VALUES('out2','g','a','run2','second reply','streaming',2);
      INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,output_message_id,created_at)
      VALUES('run2','g','m','a',0,'running','out2',2);").unwrap();
    // Even in one window, an event cannot name the other task's output.
    event(&c, "out2", "history", 10);
    event(&c, "out", "knowledge", 3);
    assert_eq!(message(&c, "out2").content, "second reply");
    db::insert_run_event(
        &c,
        "run2",
        "context_read",
        r#"{"outputMessageId":"out2","kind":"history","count":0}"#,
    )
    .unwrap();
    let runs = serde_json::to_value(db::get_runs(&c, "g").unwrap()).unwrap();
    assert_eq!(
        runs[0]["contextReads"],
        json!([{"kind":"knowledge","count":3}])
    );
    assert_eq!(
        runs[1]["contextReads"],
        json!([{"kind":"history","count":0}])
    );
    let current = serde_json::to_value(db::get_runs_recent(&c, "g", 1).unwrap()).unwrap();
    assert_eq!(current[0], runs[1]);
    assert!(!message(&c, "out2").content.contains("second reply"));
}

#[test]
fn cli_status_uses_the_last_verified_receipt_of_the_matching_output() {
    let (_file, c, r) = fixture();
    let state = || read_card(&c)["cliSession"].clone();
    db::insert_run_event(&c, "run", "cli_session", r#"{"state":"new"}"#).unwrap();
    assert_eq!(state(), "new");
    crate::groups::conversation::session::report(&c, &r, "resumed").unwrap();
    assert_eq!(state(), "resumed");
    db::insert_run_event(
        &c,
        "run",
        "cli_session",
        r#"{"outputMessageId":"unrelated","state":"unavailable"}"#,
    )
    .unwrap();
    db::insert_run_event(&c, "run", "cli_session", "not json").unwrap();
    assert_eq!(state(), "resumed");
    c.execute_batch(
        "INSERT INTO messages VALUES('next','g','a','run','retry','streaming',5);
        UPDATE task_runs SET output_message_id='next' WHERE id='run'",
    )
    .unwrap();
    db::insert_run_event(&c, "run", "cli_session", r#"{"state":"isolated"}"#).unwrap();
    assert!(state().is_null());
    db::insert_run_event(
        &c,
        "run",
        "cli_session",
        r#"{"state":"new","outputMessageId":"next"}"#,
    )
    .unwrap();
    db::insert_run_event(
        &c,
        "run",
        "cli_session",
        r#"{"state":"rebuilt","outputMessageId":"next"}"#,
    )
    .unwrap();
    c.execute(
        "UPDATE run_events SET seq=1 WHERE payload LIKE '%rebuilt%'",
        [],
    )
    .unwrap();
    assert_eq!(state(), "new");
    db::insert_run_event(
        &c,
        "run",
        "cli_session",
        r#"{"state":"do-not-publish","outputMessageId":"next"}"#,
    )
    .unwrap();
    assert_eq!(state(), "new");
    event(&c, "next", "history", 3);
    assert_eq!(
        read_card(&c)["contextReads"],
        json!([{"kind":"history","count":3}])
    );
}
