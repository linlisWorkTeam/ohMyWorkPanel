use super::*;

mod panel_tools;
const ROUTE: &str = r#"!collab {"group":"CI target","via":["CI third","CI fourth"],"scope":"conversation","question":"public question","wait":"hold"}"#;
fn start() -> Fixture {
    let f = Fixture::new();
    f.c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
      VALUES('i','CI third','other','w','c',1,'chat'),('j','CI fourth','other','x','d',1,'chat');
    INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
     VALUES('w','i','user','Member','','',1,'member'),('c','i','chatbot','C','','',1,NULL),
       ('x','j','user','Member','','',1,'member'),('d','j','chatbot','D','','',1,NULL);
    INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
       VALUES('c','chatbot','ready',1),('d','chatbot','ready',1);").unwrap();
    f
}
fn source(f: &mut Fixture) -> String {
    dispatch::send(
        &mut f.c,
        "g",
        "u",
        "Please ask CI target, CI third and CI fourth. Original private intent".into(),
        &[],
        Some("member"),
    )
    .unwrap()
    .result
    .run_ids[0]
        .clone()
}
fn outgoing(f: &Fixture, group: &str) -> Card {
    cards(&f.c, group)
        .unwrap()
        .into_iter()
        .find(|card| card.direction == "outgoing")
        .unwrap()
}
fn queued(f: &Fixture, group: &str) -> String {
    f.c.query_row(
        "SELECT id FROM task_runs WHERE group_id=?1 AND status='queued' ORDER BY rowid LIMIT 1",
        [group],
        |r| r.get(0),
    )
    .unwrap()
}
fn prompt(f: &Fixture, group: &str) -> String {
    let run = completion::run_by_id(&f.c, &queued(f, group)).unwrap();
    instructions(&f.c, &run, true).unwrap().unwrap().0
}
fn forward(f: &mut Fixture, group: &str, id: &str) {
    f.finish(
        &queued(f, group),
        &format!(r#"!collab-result {{"requestId":"{id}","decision":"forward"}}"#),
    );
}
fn respond(f: &mut Fixture, group: &str, id: &str, summary: &str) {
    f.finish(
        &queued(f, group),
        &accepted(id).replace("approved only", summary),
    );
}
fn launch(f: &mut Fixture) -> Card {
    let s = source(f);
    f.finish(&s, ROUTE);
    let card = outgoing(f, "g");
    assert_eq!(card.status, "pending");
    assert_eq!(card.depth, 1);
    card
}
#[test]
fn archive_work_prevents_late_claim_of_another_groups_nested_request_after_restore() {
    use crate::groups::archive_work;
    let mut f = start();
    let root = launch(&mut f);
    forward(&mut f, "h", &root.id);
    let child = queued(&f, "i");
    let tx = f.c.transaction().unwrap();
    let work = archive_work::inspect(&tx, "g").unwrap();
    archive_work::terminate(&tx, "g", &work).unwrap();
    tx.commit().unwrap();
    assert_eq!(queued(&f, "i"), child);
    assert!(retire_invalid(&f.c, &child, true).unwrap());
    assert!(!holds(&f.c, "g").unwrap());
}

#[test]
fn each_approval_returns_exactly_one_hop_without_routing_or_history_disclosure() {
    let mut f = start();
    let root = launch(&mut f);
    assert!(prompt(&f, "h").contains("\"forward\""));
    forward(&mut f, "h", &root.id);
    let second = outgoing(&f, "h");
    assert_eq!(outgoing(&f, "g").status, "forwarded");
    assert_eq!(
        serde_json::to_value(outgoing(&f, "g")).unwrap()["holding"],
        true
    );
    assert_ne!(root.id, second.id);
    assert_eq!(second.depth, 2);
    assert_eq!(second.scope, root.scope);
    assert_eq!(second.question, root.question);
    assert_eq!(cards(&f.c, "h").unwrap().len(), 2);
    assert!(holds(&f.c, "g").unwrap());
    assert_eq!(wakeups(&f.c, "h", true).unwrap(), vec!["i"]);
    forward(&mut f, "i", &second.id);
    let third = outgoing(&f, "i");
    assert_eq!(third.depth, 3);
    assert!(!prompt(&f, "j").contains("\"forward\""));
    for secret in [
        "CI source",
        "CI target",
        "Original private intent",
        &root.id,
        &second.id,
    ] {
        assert!(!prompt(&f, "j").contains(secret));
    }
    f.c = db::open_db(f.file.path()).unwrap();
    respond(&mut f, "j", &third.id, "D only to C");
    assert_eq!(wakeups(&f.c, "j", true).unwrap(), vec!["i"]);
    let material = prompt(&f, "i");
    assert!(material.contains("D only to C") && !material.contains("\"forward\""));
    assert!(outgoing(&f, "h").summary.is_none());
    assert!(outgoing(&f, "g").summary.is_none());
    assert!(holds(&f.c, "g").unwrap());
    respond(&mut f, "i", &second.id, "C only to B");
    let material = prompt(&f, "h");
    assert!(material.contains("C only to B") && !material.contains("D only to C"));
    assert!(!material.contains("\"forward\""));
    respond(&mut f, "h", &root.id, "B only to A");
    let result = prompt(&f, "g");
    assert!(result.contains("B only to A"));
    for hidden in [
        "CI third",
        "CI fourth",
        "D only to C",
        "C only to B",
        &second.id,
        &third.id,
    ] {
        assert!(!result.contains(hidden));
        assert!(!serde_json::to_string(&cards(&f.c, "g").unwrap())
            .unwrap()
            .contains(hidden));
    }
    assert_eq!(
        f.c.query_row(
            "SELECT COUNT(*) FROM run_events WHERE kind='collab_result'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(outgoing(&f, "g").status, "accepted");
    assert_eq!(
        serde_json::to_value(outgoing(&f, "g")).unwrap()["holding"],
        false
    );
    assert!(!holds(&f.c, "g").unwrap());
}

#[test]
fn newly_granted_or_unspecified_targets_cannot_be_added_after_the_original_message() {
    for mutation in [
        "UPDATE members SET is_active=0 WHERE id='x'",
        "UPDATE groups SET archived=1 WHERE id='i'",
    ] {
        let mut f = start();
        f.c.execute_batch(mutation).unwrap();
        let s = source(&mut f);
        f.c.execute_batch("UPDATE groups SET archived=0 WHERE id='i'; UPDATE members SET is_active=1 WHERE id='x'").unwrap();
        f.finish(&s, ROUTE);
        assert_eq!(outgoing(&f, "g").status, "unavailable");
        assert_eq!(
            serde_json::to_value(outgoing(&f, "g")).unwrap()["holding"],
            false
        );
        assert!(cards(&f.c, "h").unwrap().is_empty());
    }
    let mut f = start();
    let s = f.send(Some("member"));
    f.finish(&s, ROUTE);
    assert_eq!(outgoing(&f, "g").status, "unavailable");
}

#[test]
fn a_downstream_rejection_or_cancellation_releases_every_ancestor() {
    for cancelled in [false, true] {
        let mut f = start();
        let root = launch(&mut f);
        forward(&mut f, "h", &root.id);
        let middle = outgoing(&f, "h");
        forward(&mut f, "i", &middle.id);
        let last = outgoing(&f, "i");
        let id = queued(&f, "j");
        if cancelled {
            db::cancel_run(&f.c, &id).unwrap();
        } else {
            f.finish(&id,&format!(r#"!collab-result {{"requestId":"{}","decision":"reject","reason":"confidential"}}"#,last.id));
        }
        for group in ["g", "h", "i"] {
            let row = outgoing(&f, group);
            assert!(matches!(row.status.as_str(), "rejected" | "unavailable"));
            assert!(row.summary.is_none());
            assert!(!holds(&f.c, group).unwrap());
        }
        assert!(peers(&f.c, "j", true).unwrap().contains(&"g".into()));
    }
}

#[test]
fn id_aliases_cannot_bypass_cycles_or_a_fourth_edge() {
    for route in [
        ROUTE.replace("\"CI fourth\"", "\"i\""),
        ROUTE.replace("\"CI fourth\"", "\"g\""),
        ROUTE.replace("\"CI third\"", "\"h\""),
        ROUTE.replace("\"CI fourth\"", "\"CI fourth\",\"one more\""),
    ] {
        let mut f = start();
        let id = source(&mut f);
        f.finish(&id, &route);
        assert!(cards(&f.c, "h").unwrap().is_empty());
        assert!(wakeups(&f.c, "g", true).unwrap().is_empty());
        assert!(!holds(&f.c, "g").unwrap());
    }
    let mut f = start();
    let root = launch(&mut f);
    forward(&mut f, "h", &root.id);
    let child = outgoing(&f, "h");
    forward(&mut f, "i", &child.id);
    let third = outgoing(&f, "i");
    forward(&mut f, "j", &third.id);
    assert_eq!(outgoing(&f, "g").status, "unavailable");
    assert_eq!(
        f.c.query_row(
            "SELECT COUNT(*) FROM run_events WHERE kind='collab_request'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        3
    );
}

#[test]
fn an_authorized_administrator_can_decline_forwarding_and_a_child_id_cannot_authorize_the_parent() {
    let mut f = start();
    let root = launch(&mut f);
    respond(&mut f, "h", &root.id, "No further question");
    assert!(cards(&f.c, "i").unwrap().is_empty());
    assert_eq!(
        outgoing(&f, "g").summary.as_deref(),
        Some("No further question")
    );
    let mut f = start();
    let root = launch(&mut f);
    forward(&mut f, "h", &root.id);
    let child = outgoing(&f, "h");
    respond(&mut f, "i", &child.id, "private to B");
    respond(&mut f, "h", &child.id, "wrong ID");
    assert_eq!(outgoing(&f, "g").status, "unavailable");
    assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
}

#[test]
fn administrative_approval_or_refusal_may_not_rewrite_a_forwarded_question() {
    for changes in [
        r#","question":"changed""#,
        r#","scope":"memory""#,
        r#","group":"CI fourth""#,
        r#","summary":"wrong""#,
    ] {
        let mut f = start();
        let root = launch(&mut f);
        let run = queued(&f, "h");
        f.finish(
            &run,
            &format!(
                r#"!collab-result {{"requestId":"{}","decision":"forward"{changes}}}"#,
                root.id
            ),
        );
        assert_eq!(outgoing(&f, "g").status, "unavailable");
        assert!(cards(&f.c, "i").unwrap().is_empty());
    }
}

#[test]
fn any_revoked_ancestor_stops_a_delayed_privileged_result() {
    for mutation in [
        "UPDATE members SET is_active=0 WHERE id='v'",
        "UPDATE groups SET archived=1 WHERE id='g'",
        "UPDATE groups SET admin_member_id='r' WHERE id='h'",
        "UPDATE members SET is_active=0 WHERE id='x'",
        "UPDATE messages SET content='altered' WHERE group_id='h' AND parent_run_id IS NOT NULL",
    ] {
        let mut f = start();
        let root = launch(&mut f);
        forward(&mut f, "h", &root.id);
        let child = outgoing(&f, "h");
        f.c.execute_batch(mutation).unwrap();
        respond(&mut f, "i", &child.id, "sensitive material");
        assert!(outgoing(&f, "g").summary.is_none());
        assert!(outgoing(&f, "h").summary.is_none());
        assert!(wakeups(&f.c, "i", true).unwrap().is_empty());
        assert!(!holds(&f.c, "g").unwrap());
    }
}

#[test]
fn human_decision_releases_the_root_slot_and_can_end_only_its_own_local_request() {
    use crate::groups::queue::QueueAction;
    let mut f = start();
    let root = launch(&mut f);
    forward(&mut f, "h", &root.id);
    let child = outgoing(&f, "h");
    forward(&mut f, "i", &child.id);
    let run = completion::run_by_id(&f.c, &queued(&f, "j")).unwrap();
    for n in 1..=2 {
        let tx = f.c.unchecked_transaction().unwrap();
        let groups = tick(&tx, true, run.created_at + n * 300_000).unwrap();
        assert_eq!(groups, vec!["g", "h", "i", "j"]);
        tx.commit().unwrap();
    }
    assert!(!holds(&f.c, "g").unwrap());
    let pending = outgoing(&f, "i");
    assert_eq!(
        serde_json::to_value(outgoing(&f, "g")).unwrap()["holding"],
        false
    );
    assert_eq!(pending.status, "manual");
    assert_eq!(pending.requester_member_id.as_deref(), Some("w"));
    let mut action = QueueAction {
        action: "collab_end".into(),
        group_id: "g".into(),
        run_id: pending.run_id,
        decision_id: pending.decision_id,
        ..Default::default()
    };
    assert!(decide(&f.c, &action, true).is_err());
    action.group_id = "i".into();
    decide(&f.c, &action, true).unwrap();
    assert_eq!(outgoing(&f, "g").status, "unavailable");
    assert_eq!(outgoing(&f, "h").status, "unavailable");
    assert_eq!(outgoing(&f, "i").status, "ended");
    assert!(peers(&f.c, "i", true).unwrap().contains(&"g".to_string()));
}
