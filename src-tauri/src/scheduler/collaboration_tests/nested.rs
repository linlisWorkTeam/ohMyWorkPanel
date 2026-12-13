//! Real SQLite scheduling for each adjacent disclosure. No provider calls.
use super::super::collaboration::tick;
use super::*;
use crate::groups::{queue::QueueAction, queue_access};

const REQUEST: &str = r#"!collab {"group":"Target","scope":"conversation","question":"one question","wait":"hold","via":["Third","Fourth"]}"#;
const FORWARD: &str = r#""decision":"forward""#;

fn fixture() -> Fixture {
    let f = Fixture::new();
    f.c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
        VALUES ('third','Third','private-path','u3','a3',1,'chat'),('fourth','Fourth','private-path','u4','a4',1,'chat');
      INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
        ('u3','third','user','U3','','',1,'actor'),('u4','fourth','user','U4','','',1,'actor'),
        ('a3','third','chatbot','Admin3','','',1,NULL),('a4','fourth','chatbot','Admin4','','',1,NULL);
      INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES
        ('a3','chatbot','ready',1),('a4','chatbot','ready',1);
      INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES
        ('sample3','third','u3','third-private','completed',1),
        ('sample4','fourth','u4','fourth-private','completed',1);").unwrap();
    f
}

fn send(f: &mut Fixture, text: &str) -> String {
    dispatch::send(&mut f.c, "g", "u", text.into(), &[], Some("actor"))
        .unwrap()
        .result
        .run_ids
        .remove(0)
}
fn start(f: &mut Fixture) -> (String, String) {
    send(
        f,
        "Ask Target then Third and Fourth about one question. user-private-intent",
    );
    let root = f.claim("g");
    assert!(root.prompt.contains("via"));
    f.finish(&root.run, REQUEST);
    let req = incoming(f, "h");
    let held = send(f, "another ordinary task");
    (req, held)
}
fn incoming(f: &Fixture, group: &str) -> String {
    collaboration::cards(&f.c, group)
        .unwrap()
        .into_iter()
        .find(|card| card.direction == "incoming")
        .unwrap()
        .id
}
fn head(f: &Fixture, group: &str) -> Option<String> {
    queue::next(&f.c, group).unwrap().map(|row| row.0)
}
fn forward(f: &mut Fixture, group: &str, id: &str) -> TaskRun {
    let turn = f.claim(group);
    assert!(turn.prompt.contains(FORWARD));
    for hidden in ["Third", "Fourth", "user-private-intent", "继续请求其他群"] {
        assert!(!turn.prompt.contains(hidden), "{hidden}");
    }
    f.finish(
        &turn.run,
        &format!(r#"!collab-result {{"requestId":"{id}","decision":"forward"}}"#),
    );
    turn.run
}
fn disclose(f: &mut Fixture, group: &str, id: &str, summary: &str) -> String {
    let task = f.claim(group);
    assert!(task.prompt.contains(id) && task.prompt.contains("one question"));
    assert!(!task.prompt.contains(FORWARD) && !task.prompt.contains("user-private-intent"));
    assert!(!crate::groups::review_context::saved(&f.c, &task.run).unwrap());
    f.finish(
        &task.run,
        &format!(
            r#"!collab-result {{"requestId":"{id}","decision":"accept","summary":"{summary}"}}"#
        ),
    );
    task.prompt
}

#[test]
fn every_administrator_must_authorize_an_independent_return_without_route_or_raw_messages() {
    let mut f = fixture();
    let (ab, held) = start(&mut f);
    forward(&mut f, "h", &ab);
    assert_eq!(head(&f, "g"), None);
    let bc = incoming(&f, "third");
    assert_ne!(bc, ab);
    forward(&mut f, "third", &bc);
    let cd = incoming(&f, "fourth");
    assert_ne!(cd, bc);
    assert_eq!(head(&f, "g"), None);
    let final_prompt = disclose(&mut f, "fourth", &cd, "fourth-approved");
    assert!(final_prompt.contains("fourth-private"));
    for hidden in [&ab, &bc, "third-private", "target-only-evidence"] {
        assert!(!final_prompt.contains(hidden));
    }
    f.c = db::open_db(f._file.path()).unwrap();
    queue_lifecycle::recover(&f.c).unwrap();
    assert_eq!(head(&f, "g"), None);
    assert_eq!(head(&f, "h"), None);
    let c = disclose(&mut f, "third", &bc, "third-approved");
    assert!(c.contains("fourth-approved"));
    for hidden in [&ab, &cd, "fourth-private", "target-only-evidence"] {
        assert!(!c.contains(hidden));
    }
    assert_eq!(head(&f, "g"), None);
    let b = disclose(&mut f, "h", &ab, "second-approved");
    assert!(b.contains("third-approved"));
    for hidden in [&bc, &cd, "third-private", "fourth-approved"] {
        assert!(!b.contains(hidden));
    }
    let source = f.claim("g");
    assert_ne!(source.run.id, held);
    assert!(source.prompt.contains("second-approved"));
    assert!(
        !source.prompt.contains("third-approved") && !source.prompt.contains("fourth-approved")
    );
    assert_eq!(
        collaboration::cards(&f.c, "g").unwrap()[0]
            .summary
            .as_deref(),
        Some("second-approved")
    );
}

#[test]
fn review_of_a_transfer_has_no_authority_to_add_a_destination() {
    use crate::groups::rules::{self, ReviewRule, RuleConfig};
    let mut f = fixture();
    f.c.execute("UPDATE groups SET group_kind='project' WHERE id='h'", [])
        .unwrap();
    rules::save(
        &f.c,
        Some("actor"),
        &RuleConfig {
            group_id: "h".into(),
            review_rules: vec![ReviewRule {
                mode: "all".into(),
                reviewer_member_id: "r".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    )
    .unwrap();
    let (ab, _) = start(&mut f);
    forward(&mut f, "h", &ab);
    assert_eq!(head(&f, "third"), None);
    let review = f.claim("h");
    for hidden in [
        "target-only-evidence",
        "user-private-intent",
        "Third",
        "Fourth",
        FORWARD,
    ] {
        assert!(!review.prompt.contains(hidden), "{hidden}");
    }
    f.finish(&review.run, "APPROVED");
    assert!(head(&f, "third").is_some());
    assert!(head(&f, "fourth").is_none());
}

#[test]
fn terminal_events_on_the_third_hop_release_the_original_hold_and_wake_the_neighbors() {
    for action in ["cancel", "failed", "interrupted", "denied"] {
        let mut f = fixture();
        let (ab, held) = start(&mut f);
        forward(&mut f, "h", &ab);
        let bc = incoming(&f, "third");
        forward(&mut f, "third", &bc);
        let cd = incoming(&f, "fourth");
        let task = f.claim("fourth");
        match action{
            "cancel"=>{queue_access::cancel(&mut f.c,Some("actor"),&task.run.id).unwrap().unwrap();},
            "failed"=>{queue_lifecycle::fail(&mut f.c,&task.run.id,"private-error").unwrap();},
            "interrupted"=>queue_lifecycle::recover(&f.c).unwrap(),
            _=>f.finish(&task.run,&format!(r#"!collab-result {{"requestId":"{cd}","decision":"reject","reason":"private-reason"}}"#)),
        }
        assert_eq!(head(&f, "g"), Some(held), "{action}");
        assert_eq!(head(&f, "h"), None);
        assert_eq!(head(&f, "third"), None);
        let peers = collaboration::peers(&f.c, "fourth", true).unwrap();
        assert!(
            peers.contains(&"g".to_owned()) && peers.contains(&"third".to_owned()),
            "{action}: {peers:?}"
        );
        let cards = serde_json::to_string(&collaboration::cards(&f.c, "g").unwrap()).unwrap();
        for hidden in ["private-", "Third", "Fourth"] {
            assert!(!cards.contains(hidden));
        }
    }
}

#[test]
fn nested_timeouts_release_the_original_hold_and_only_the_local_authority_may_decide() {
    for admin in [false, true] {
        let mut f = fixture();
        if admin {
            f.c.execute_batch(
                "UPDATE users SET is_admin=1 WHERE id='actor';
                UPDATE members SET auth_user_id=NULL WHERE id='v';",
            )
            .unwrap();
        }
        let (ab, held) = start(&mut f);
        let originating = forward(&mut f, "h", &ab);
        for attempt in 1..=2 {
            let id = head(&f, "third").unwrap();
            let created: i64 =
                f.c.query_row(
                    "SELECT created_at FROM task_runs WHERE id=?1",
                    [id],
                    |row| row.get(0),
                )
                .unwrap();
            let changes = tick(&mut f.c, true, created + 300_000).unwrap();
            if attempt == 2 {
                assert!(changes.contains(&"g".to_owned()));
            }
        }
        assert_eq!(head(&f, "g"), Some(held));
        let card = collaboration::cards(&f.c, "h")
            .unwrap()
            .into_iter()
            .find(|c| c.status == "manual")
            .unwrap();
        assert_eq!(card.run_id.as_deref(), Some(originating.id.as_str()));
        let end = QueueAction {
            group_id: "h".into(),
            action: "collab_end".into(),
            run_id: card.run_id,
            decision_id: card.decision_id,
            ..Default::default()
        };
        let other = QueueAction {
            group_id: "g".into(),
            ..end.clone()
        };
        assert!(queue_access::act(&mut f.c, Some("actor"), &other).is_err());
        f.c.execute_batch("INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('guest','guest','',1,0);
            INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
            VALUES('guest-member','h','user','Guest','','',1,'guest')").unwrap();
        assert!(queue_access::act(&mut f.c, Some("guest"), &end).is_err());
        queue_access::act(&mut f.c, Some("actor"), &end).unwrap();
        assert!(queue_access::act(&mut f.c, Some("actor"), &end).is_err());
        assert_eq!(head(&f, "third"), None);
    }
}

#[test]
fn a_revoked_downstream_grant_is_retired_before_start_and_releases_the_held_sender() {
    let mut f = fixture();
    let (ab, held) = start(&mut f);
    forward(&mut f, "h", &ab);
    let child = head(&f, "third").unwrap();
    f.c.execute("UPDATE members SET is_active=0 WHERE id='u3'", [])
        .unwrap();
    let mut changed = false;
    assert!(try_claim_next(&mut f.c, "third", &mut changed, Some(true))
        .unwrap()
        .is_none());
    assert!(changed);
    let status: String =
        f.c.query_row(
            "SELECT status FROM task_runs WHERE id=?1 AND started_at IS NULL",
            [child],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "cancelled");
    assert_eq!(head(&f, "g"), Some(held));
    assert!(collaboration::cards(&f.c, "g").unwrap()[0]
        .summary
        .is_none());
}

#[test]
fn an_administrators_second_decision_cannot_change_actor_or_forward_twice() {
    let mut f = fixture();
    let (ab, held) = start(&mut f);
    forward(&mut f, "h", &ab);
    let bc = incoming(&f, "third");
    let third = f.claim("third");
    f.finish(&third.run,&format!(r#"!collab-result {{"requestId":"{bc}","decision":"accept","summary":"third-approved"}}"#));
    let next = head(&f, "h").unwrap();
    let action = QueueAction {
        action: "edit".into(),
        group_id: "h".into(),
        run_id: Some(next.clone()),
        instruction: Some("fetch other material".into()),
        ..Default::default()
    };
    assert!(queue_access::act(&mut f.c, Some("actor"), &action).is_err());
    assert!(db::retry_run(&f.c, &next).is_err());
    let decision = f.claim("h");
    assert!(!decision.prompt.contains(FORWARD));
    f.finish(
        &decision.run,
        &format!(r#"!collab-result {{"requestId":"{ab}","decision":"forward"}}"#),
    );
    assert_eq!(head(&f, "g"), Some(held));
    assert_eq!(head(&f, "third"), None);
    assert_eq!(head(&f, "fourth"), None);
    assert!(collaboration::cards(&f.c, "g").unwrap()[0]
        .summary
        .is_none());
}

#[test]
fn revocation_seen_by_a_woken_claimant_immediately_refreshes_upstream() {
    let mut f = Fixture::new();
    f.request();
    // Simulate a previously consumed refresh and the target becoming
    // inaccessible between notification and its scheduler claim.
    collaboration::peers(&f.c, "g", true).unwrap();
    f.c.execute("UPDATE members SET is_active=0 WHERE id='v'", [])
        .unwrap();
    let mut events = web_sender(&f.state).unwrap().subscribe();
    super::super::collaboration::wake(&f.state, "g").unwrap();
    let mut refreshed = Vec::new();
    while let Ok(raw) = events.try_recv() {
        let event: serde_json::Value = serde_json::from_str(&raw).unwrap();
        if event["kind"] == "refresh" {
            refreshed.push(event["groupId"].as_str().unwrap().to_owned());
        }
    }
    assert!(refreshed.contains(&"g".to_owned()), "{refreshed:?}");
    assert!(collaboration::peers(&f.c, "h", true).unwrap().is_empty());
}

#[test]
fn broken_parent_link_cannot_keep_a_child_at_the_head_of_another_groups_queue() {
    let mut f = fixture();
    let (ab, _) = start(&mut f);
    forward(&mut f, "h", &ab);
    let bc = incoming(&f, "third");
    let child = head(&f, "third").unwrap();
    let later = dispatch::send(
        &mut f.c,
        "third",
        "u3",
        "local work".into(),
        &[],
        Some("actor"),
    )
    .unwrap()
    .result
    .run_ids
    .remove(0);
    let changed =
        f.c.execute(
            "UPDATE app_settings SET value=json_set(value,'$.route.parent',?1) WHERE key=?2",
            params![bc, format!("a2a.context.{bc}")],
        )
        .unwrap();
    assert_eq!(changed, 1);
    let claimed = try_claim_next(&mut f.c, "third", &mut false, Some(true))
        .unwrap()
        .unwrap();
    assert_eq!(claimed.0, later);
    assert_eq!(
        f.c.query_row("SELECT status FROM task_runs WHERE id=?1", [child], |row| {
            row.get::<_, String>(0)
        })
        .unwrap(),
        "cancelled"
    );
    assert!(collaboration::cards(&f.c, "g").unwrap()[0]
        .summary
        .is_none());
}
