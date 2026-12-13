//! Only local SQLite calls and controlled final messages. No workers or timers.
use super::super::collaboration::tick;
use super::*;
use crate::groups::{queue::QueueAction, queue_access};

fn send(f: &mut Fixture, group: &str, body: &str) -> String {
    let user = if group == "g" { "u" } else { "v" };
    dispatch::send(&mut f.c, group, user, body.into(), &[], Some("actor"))
        .unwrap()
        .result
        .run_ids
        .remove(0)
}
fn head(f: &Fixture, group: &str) -> Option<String> {
    queue::next(&f.c, group).unwrap().map(|t| t.0)
}
fn jump(f: &mut Fixture, group: &str, id: &str) {
    queue_access::act(
        &mut f.c,
        Some("actor"),
        &QueueAction {
            action: "jump".into(),
            group_id: group.into(),
            run_id: Some(id.into()),
            ..Default::default()
        },
    )
    .unwrap();
}
fn request(f: &mut Fixture, run: &TaskRun, name: &str, mode: &str) -> String {
    f.finish(run,&format!(r#"!collab {{"group":"{name}","scope":"conversation","question":"public question","wait":"{mode}"}}"#));
    collaboration::cards(&f.c, &run.group_id)
        .unwrap()
        .into_iter()
        .find(|card| Some(&card.message_id) == run.output_message_id.as_ref())
        .unwrap()
        .id
}
fn start(f: &mut Fixture, mode: &str) -> (String, String) {
    let source = send(f, "g", "ask Target");
    let task = f.claim("g");
    let id = request(f, &task.run, "Target", mode);
    (source, id)
}
fn accept(f: &mut Fixture, run: &TaskRun, id: &str) {
    f.finish(run,&format!(r#"!collab-result {{"requestId":"{id}","decision":"accept","summary":"approved summary"}}"#));
}

#[test]
fn hold_is_persistent_and_resumes_after_jumps_while_yield_uses_normal_fifo() {
    for mode in ["hold", "yield"] {
        let mut f = Fixture::new();
        f.c.execute(
            "UPDATE groups SET group_kind='project',workspace_path=id WHERE id IN ('g','h')",
            [],
        )
        .unwrap();
        let (_, request) = start(&mut f, mode);
        let waiting = send(&mut f, "g", "normal request");
        f.c = db::open_db(f._file.path()).unwrap();
        assert_eq!(head(&f, "g"), (mode == "yield").then(|| waiting.clone()));
        let extra = send(&mut f, "g", "manual request");
        jump(&mut f, "g", &extra);
        let manual = f.claim("g");
        assert_eq!(manual.run.id, extra);
        let target = f.claim("h");
        accept(&mut f, &target.run, &request);
        assert!(try_claim_next(&mut f.c, "g", &mut false, Some(true))
            .unwrap()
            .is_none());
        f.finish(&manual.run, "done");
        let next = f.claim("g");
        assert_eq!(next.run.id == waiting, mode == "yield");
        assert_eq!(
            collaboration::isolated(&f.c, &next.run.id).unwrap(),
            mode == "hold"
        );
        if mode == "hold" {
            assert!(next.prompt.contains("approved summary"));
        }
    }
}

#[test]
fn simultaneous_holds_allow_each_other_to_answer_and_never_overtake_pause() {
    let mut f = Fixture::new();
    // Both sides are disclosure authorities in a reciprocal request.
    f.c.execute_batch(
        "UPDATE members SET kind='agent' WHERE id='a';
         UPDATE agent_profiles SET adapter='mock' WHERE member_id='a';",
    )
    .unwrap();
    f.c.execute(
        "UPDATE groups SET group_kind='project',workspace_path=id WHERE id IN ('g','h')",
        [],
    )
    .unwrap();
    send(&mut f, "g", "ask Target");
    send(&mut f, "h", "ask Source");
    let a = f.claim("g");
    let b = f.claim("h");
    let ordinary = send(&mut f, "g", "this should wait");
    send(&mut f, "h", "so should this");
    let ab = request(&mut f, &a.run, "Target", "hold");
    let ba = request(&mut f, &b.run, "Source", "hold");
    let incoming_g = f.claim("g");
    let incoming_h = f.claim("h");
    assert!(incoming_g.prompt.contains(&ba) && incoming_h.prompt.contains(&ab));
    assert_ne!(incoming_g.run.id, ordinary);
    accept(&mut f, &incoming_h.run, &ab);
    accept(&mut f, &incoming_g.run, &ba);
    let bad = send(&mut f, "g", "manual task that fails");
    jump(&mut f, "g", &bad);
    assert_eq!(f.claim("g").run.id, bad);
    queue_lifecycle::fail(&mut f.c, &bad, "deliberate").unwrap();
    assert_eq!(head(&f, "g"), None);
    let resume = queue::snapshot(&f.c, "g").unwrap().waiting.remove(0);
    assert_eq!(resume.collaboration_priority.as_deref(), Some("resume"));
    jump(&mut f, "g", &resume.run_id);
    assert_eq!(head(&f, "g"), Some(resume.run_id));
}

#[test]
fn target_tiers_survive_restart_and_cannot_be_changed_by_reordering() {
    for level in ["high", "normal", "low"] {
        let mut f = Fixture::new();
        f.c.execute(
            "UPDATE groups SET group_kind='project',workspace_path=id WHERE id IN ('g','h')",
            [],
        )
        .unwrap();
        let (_, id) = start(&mut f, "yield");
        let target = f.claim("h");
        let old = send(&mut f, "h", "old");
        f.finish(&target.run,&format!(r#"!collab-result {{"requestId":"{id}","decision":"schedule","priority":"{level}"}}"#));
        let new = send(&mut f, "h", "new");
        f.c = db::open_db(f._file.path()).unwrap();
        let state = db::group_state(&f.c, "h").unwrap();
        let queued = &state.queue.waiting;
        let next = queued
            .iter()
            .find(|item| item.collaboration_priority.as_deref() == Some(level))
            .unwrap();
        let resume = next.run_id.clone();
        assert!(state
            .isolated_collaboration_run_ids
            .contains(&target.run.id));
        assert!(state.isolated_collaboration_run_ids.contains(&resume));
        assert!(!state.isolated_collaboration_run_ids.contains(&old));
        let expected = match level {
            "high" => vec![&resume, &old, &new],
            "low" => vec![&old, &new, &resume],
            _ => vec![&old, &resume, &new],
        };
        assert_eq!(
            queued.iter().map(|i| &i.run_id).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(head(&f, "h").as_ref(), Some(expected[0]));
        let order = QueueAction {
            group_id: "h".into(),
            action: "reorder".into(),
            order: Some(
                queued
                    .iter()
                    .rev()
                    .map(|item| item.run_id.clone())
                    .collect(),
            ),
            ..Default::default()
        };
        assert_eq!(
            queue_access::act(&mut f.c, Some("actor"), &order).is_ok(),
            level == "normal"
        );
        jump(&mut f, "h", &new);
        assert_eq!(head(&f, "h"), Some(new));
    }
}

#[test]
fn isolated_ids_include_unstarted_work_and_its_reviewer_outside_the_hot_window() {
    let mut f = Fixture::new();
    let (_, root) = f.request();
    let input: String =
        f.c.query_row(
            "SELECT root_message_id FROM task_runs WHERE id=?1",
            [&root],
            |r| r.get(0),
        )
        .unwrap();
    let output = db::id();
    f.c.execute("INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES(?1,'h','b',?2,'summary','completed',1)",params![output,root]).unwrap();
    f.c.execute(
        "UPDATE task_runs SET status='awaiting_review',output_message_id=?1 WHERE id=?2",
        params![output, root],
    )
    .unwrap();
    let review = db::create_task_run(&f.c, "h", &output, "r", Some(&root), 1).unwrap();
    db::insert_run_event(&f.c, &review, "review_request", "{}").unwrap();
    for _ in 0..=db::HOT_RUN_LIMIT {
        db::create_task_run(&f.c, "h", &input, "b", None, 0).unwrap();
    }
    let state = db::group_state(&f.c, "h").unwrap();
    assert!(!state.runs.iter().any(|r| r.id == review));
    assert!(state.isolated_collaboration_run_ids.contains(&review));
    assert!(state.isolated_collaboration_run_ids.contains(&root));
    assert!(db::group_state(&f.c, "g")
        .unwrap()
        .isolated_collaboration_run_ids
        .is_empty());
}

#[test]
fn timer_replaces_expired_queued_work_once_then_releases_hold_for_a_manual_decision() {
    let mut f = Fixture::new();
    f.c.execute_batch("INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('owner','owner','',1,0);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
        VALUES('owner-member','g','user','Owner','','',1,'owner');
        UPDATE groups SET owner_member_id='owner-member' WHERE id='g'").unwrap();
    let (source, _) = start(&mut f, "hold");
    let previous = head(&f, "h").unwrap();
    let local = send(&mut f, "g", "new task");
    let created = |f: &Fixture, id: &str| {
        f.c.query_row("SELECT created_at FROM task_runs WHERE id=?1", [id], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    let at = created(&f, &previous) + 300_000;
    assert!(tick(&mut f.c, true, at - 1).unwrap().is_empty());
    assert!(tick(&mut f.c, false, at).unwrap().is_empty());
    let changed = tick(&mut f.c, true, at).unwrap();
    assert!(changed.contains(&"g".into()) && changed.contains(&"h".into()));
    let second = head(&f, "h").unwrap();
    assert_ne!(second, previous);
    assert!(head(&f, "g").is_none());
    let at = created(&f, &second) + 300_000;
    tick(&mut f.c, true, at).unwrap();
    assert_eq!(head(&f, "g"), Some(local));
    assert_eq!(head(&f, "h"), None);
    let card = serde_json::to_value(collaboration::cards(&f.c, "g").unwrap().remove(0)).unwrap();
    assert_eq!(card["status"], "manual");
    let action = QueueAction {
        group_id: "g".into(),
        run_id: Some(source),
        action: "collab_retry".into(),
        decision_id: card["decisionId"].as_str().map(str::to_owned),
        ..Default::default()
    };
    f.c.execute_batch("INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('guest','guest','',1,0);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
        VALUES('guest-member','g','user','Guest','','',1,'guest')").unwrap();
    assert!(queue_access::act(&mut f.c, Some("guest"), &action).is_err());
    assert!(queue_access::act(&mut f.c, None, &action).is_err());
    queue_access::act(&mut f.c, Some("actor"), &action).unwrap();
    assert!(queue_access::act(&mut f.c, Some("actor"), &action).is_err());
    assert_eq!(queue::snapshot(&f.c, "h").unwrap().waiting.len(), 1);
}

#[test]
fn chat_uses_hold_even_without_a_project_queue_row_and_rejection_releases_it() {
    for mode in ["hold", "yield"] {
        let mut f = Fixture::new();
        let (_, id) = start(&mut f, mode);
        let next = send(&mut f, "g", "plain chat");
        assert!(queue::snapshot(&f.c, "g").unwrap().waiting.is_empty());
        assert_eq!(head(&f, "g"), (mode == "yield").then(|| next.clone()));
        let target = f.claim("h");
        f.finish(&target.run,&format!(r#"!collab-result {{"requestId":"{id}","decision":"reject","reason":"not available"}}"#));
        assert_eq!(head(&f, "g"), Some(next));
        assert!(collaboration::wakeups(&f.c, "h", true).unwrap().is_empty());
        assert_eq!(collaboration::peers(&f.c, "h", true).unwrap(), vec!["g"]);
        assert!(tick(&mut f.c, true, db::now() + 900_000)
            .unwrap()
            .is_empty());
    }
}

#[test]
fn idle_poll_is_read_only_and_an_expired_head_cannot_start_between_ticks() {
    let mut f = Fixture::new();
    let mut reader = db::open_db(f._file.path()).unwrap();
    reader.busy_timeout(Duration::ZERO).unwrap();
    let writer =
        f.c.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
    assert!(tick(&mut reader, true, db::now()).unwrap().is_empty());
    writer.rollback().unwrap();
    start(&mut f, "hold");
    let expired = head(&f, "h").unwrap();
    f.c.execute(
        "UPDATE task_runs SET created_at=?1 WHERE id=?2",
        params![db::now() - 300_000, expired],
    )
    .unwrap();
    let replacement = f.claim("h");
    assert_ne!(replacement.run.id, expired);
    assert_eq!(collaboration::cards(&f.c, "g").unwrap()[0].attempt, 2);
    assert!(tick(&mut f.c, true, db::now() + 600_000)
        .unwrap()
        .is_empty());
}

#[test]
fn busy_retries_once_and_a_new_ticket_can_end_but_not_approve_a_request() {
    let mut f = Fixture::new();
    let (source, id) = start(&mut f, "hold");
    let local = send(&mut f, "g", "chat waiting");
    let busy =
        format!(r#"!collab-result {{"requestId":"{id}","decision":"busy","reason":"try later"}}"#);
    let target = f.claim("h");
    let before = db::now();
    f.finish(&target.run, &busy);
    let card = collaboration::cards(&f.c, "g").unwrap().remove(0);
    let deadline = card.next_retry_at.unwrap();
    assert!((before + 30_000..=db::now() + 30_000).contains(&deadline));
    f.c = db::open_db(f._file.path()).unwrap();
    assert!(tick(&mut f.c, true, deadline - 1).unwrap().is_empty());
    assert_eq!(head(&f, "g"), None);
    assert_eq!(head(&f, "h"), None);
    assert!(!tick(&mut f.c, true, deadline).unwrap().is_empty());
    assert!(tick(&mut f.c, true, deadline).unwrap().is_empty());
    let second = f.claim("h");
    f.finish(&second.run, &busy);
    assert_eq!(head(&f, "g"), Some(local));
    let card = collaboration::cards(&f.c, "g").unwrap().remove(0);
    assert_eq!(card.status, "manual");
    let end = QueueAction {
        group_id: "g".into(),
        run_id: Some(source),
        action: "collab_end".into(),
        decision_id: card.decision_id,
        ..Default::default()
    };
    queue_access::act(&mut f.c, Some("actor"), &end).unwrap();
    assert!(queue_access::act(&mut f.c, Some("actor"), &end).is_err());
    assert_eq!(collaboration::cards(&f.c, "g").unwrap()[0].status, "ended");
    assert!(head(&f, "h").is_none());
}

#[test]
fn desktop_recovers_ordinary_chat_after_rejection_committed_before_wakeup() {
    let mut f = Fixture::new();
    f.c.execute(
        "UPDATE members SET auth_user_id='seed-user-root' WHERE id IN ('u','v')",
        [],
    )
    .unwrap();
    let send_local = |f: &mut Fixture, body: &str| {
        dispatch::send(&mut f.c, "g", "u", body.into(), &[], None)
            .unwrap()
            .result
            .run_ids
            .remove(0)
    };
    let claim_local = |f: &mut Fixture, group: &str| {
        let (id, _) = try_claim_next(&mut f.c, group, &mut false, Some(false))
            .unwrap()
            .unwrap();
        db::get_runs_recent(&f.c, group, 10)
            .unwrap()
            .into_iter()
            .find(|run| run.id == id)
            .unwrap()
    };
    send_local(&mut f, "ask Target");
    let source = claim_local(&mut f, "g");
    let id = request(&mut f, &source, "Target", "hold");
    let queued = send_local(&mut f, "ordinary desktop message");
    assert_eq!(queue_lifecycle::desktop_wakeups(&f.c).unwrap(), vec!["h"]);
    let target = claim_local(&mut f, "h");
    f.finish(
        &target,
        &format!(r#"!collab-result {{"requestId":"{id}","decision":"reject","reason":"no"}}"#),
    );
    f.c = db::open_db(f._file.path()).unwrap();
    queue_lifecycle::recover(&f.c).unwrap();
    assert_eq!(head(&f, "g"), Some(queued));
    assert_eq!(queue_lifecycle::desktop_wakeups(&f.c).unwrap(), vec!["g"]);
}
