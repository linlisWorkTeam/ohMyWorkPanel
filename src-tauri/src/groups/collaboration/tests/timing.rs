use super::*;
use crate::groups::queue::QueueAction;
use serde_json::{json, Value};

fn only(f: &Fixture, group: &str) -> Value {
    let board = cards(&f.c, group).unwrap();
    assert_eq!(board.len(), 1);
    serde_json::to_value(&board[0]).unwrap()
}
fn begin(f: &mut Fixture, mode: &str) -> (String, TaskRun) {
    let id = f.send(Some("member"));
    let command = REQUEST.replace("}", &format!(r#","wait":"{mode}"}}"#));
    f.finish(&id, &command);
    let card = only(f, "g");
    assert_eq!(card["attempt"], 1);
    assert_eq!(card["priority"], "normal");
    assert_eq!(card["waitMode"], mode);
    (
        card["id"].as_str().unwrap().into(),
        f.task("collab_request"),
    )
}
fn active(f: &Fixture) -> TaskRun {
    let run: String =
        f.c.query_row(
            "SELECT id FROM task_runs WHERE group_id='h' AND status='queued'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    completion::run_by_id(&f.c, &run).unwrap()
}
fn step(f: &Fixture, now: i64) -> Vec<String> {
    let tx = f.c.unchecked_transaction().unwrap();
    let groups = tick(&tx, true, now).unwrap();
    tx.commit().unwrap();
    groups
}
fn busy(id: &str) -> String {
    format!(r#"!collab-result {{"requestId":"{id}","decision":"busy","reason":"temporary"}}"#)
}
fn schedule(id: &str, p: &str) -> String {
    format!(r#"!collab-result {{"requestId":"{id}","decision":"schedule","priority":"{p}"}}"#)
}
fn action(f: &Fixture, kind: &str) -> QueueAction {
    let card = only(f, "g");
    assert_eq!(card["status"], "manual");
    assert_eq!(card["requesterMemberId"], "u");
    let incoming = only(f, "h");
    for field in ["runId", "requesterMemberId", "decisionId"] {
        assert!(incoming.get(field).is_none());
    }
    QueueAction {
        group_id: "g".into(),
        action: kind.into(),
        run_id: Some(card["runId"].as_str().unwrap().into()),
        decision_id: Some(card["decisionId"].as_str().unwrap().into()),
        ..Default::default()
    }
}

#[test]
fn queued_timeout_is_exact_restarts_once_then_requires_a_unique_human_ticket() {
    let mut f = Fixture::new();
    let (id, first) = begin(&mut f, "hold");
    assert!(holds(&f.c, "g").unwrap());
    let at = first.created_at + 300_000;
    assert!(!due(&f.c, true, at - 1).unwrap());
    assert!(!due(&f.c, false, at).unwrap());
    assert!(step(&f, at - 1).is_empty());
    assert!(due(&f.c, true, at).unwrap());
    assert_eq!(step(&f, at), vec!["g", "h"]);
    assert!(step(&f, at).is_empty());
    assert_eq!(
        completion::run_by_id(&f.c, &first.id).unwrap().status,
        "cancelled"
    );
    assert!(completion::finish(&mut f.c, &first.id).unwrap().is_none());
    assert!(instructions(&f.c, &first, true).is_err());
    let next = active(&f);
    assert_ne!(first.id, next.id);
    assert_eq!(next.root_message_id, first.root_message_id);
    assert_eq!(only(&f, "h")["attempt"], 2);
    assert_eq!(only(&f, "g")["id"], id);
    f.c = db::open_db(f.file.path()).unwrap();
    assert!(step(&f, at + 299_999).is_empty());
    assert_eq!(step(&f, at + 300_000), vec!["g", "h"]);
    assert!(!holds(&f.c, "g").unwrap());
    let retry = action(&f, "collab_retry");
    for invalid in [
        QueueAction {
            group_id: "h".into(),
            ..retry.clone()
        },
        QueueAction {
            decision_id: None,
            ..retry.clone()
        },
        QueueAction {
            run_id: Some(first.id.clone()),
            ..retry.clone()
        },
        QueueAction {
            agent_member_id: Some("r".into()),
            ..retry.clone()
        },
    ] {
        assert!(decide(&f.c, &invalid, true).is_err());
    }
    assert!(decide(&f.c, &retry, false).is_err());
    decide(&f.c, &retry, true).unwrap();
    assert!(decide(&f.c, &retry, true).is_err());
    assert_eq!(only(&f, "g")["attempt"], 3);
    assert!(holds(&f.c, "g").unwrap());
    let last = active(&f);
    f.finish(&last.id, &busy(&id));
    let end = action(&f, "collab_end");
    assert_ne!(end.decision_id, retry.decision_id);
    assert!(decide(&f.c, &retry, true).is_err());
    decide(&f.c, &end, true).unwrap();
    assert!(decide(&f.c, &end, true).is_err());
    assert_eq!(only(&f, "g")["status"], "ended");
    assert!(!holds(&f.c, "g").unwrap());
    assert!(step(&f, at + 900_000).is_empty());
}

#[test]
fn busy_waits_thirty_seconds_without_reissuing_a_completed_or_inflight_task() {
    let mut f = Fixture::new();
    let (id, r) = begin(&mut f, "hold");
    f.finish(&r.id, &busy(&id));
    let card = only(&f, "h");
    assert_eq!(card["status"], "retrying");
    let due_at = card["nextRetryAt"].as_i64().unwrap();
    assert!(holds(&f.c, "g").unwrap());
    assert!(wakeups(&f.c, "g", true).unwrap().is_empty());
    f.c = db::open_db(f.file.path()).unwrap();
    assert!(step(&f, due_at - 1).is_empty());
    assert_eq!(step(&f, due_at), vec!["g", "h"]);
    let retry = active(&f);
    assert!(step(&f, due_at).is_empty());
    assert!(!due(&f.c, true, due_at).unwrap());
    f.c.execute(
        "UPDATE task_runs SET status='running',started_at=?2 WHERE id=?1",
        params![retry.id, due_at],
    )
    .unwrap();
    assert!(step(&f, due_at + 600_000).is_empty());
    f.finish(&retry.id, &accepted(&id));
    let result = f.task("collab_result");
    assert_eq!(
        priority(&f.c, &result.id).unwrap().as_deref(),
        Some("resume")
    );
    assert!(!holds(&f.c, "g").unwrap());
    assert!(step(&f, due_at + 900_000).is_empty());
    assert_eq!(only(&f, "g")["summary"], "approved only");
}

#[test]
fn recipient_can_schedule_once_without_counting_an_attempt_or_sending_a_result() {
    for tier in ["high", "normal", "low"] {
        let mut f = Fixture::new();
        let (id, first) = begin(&mut f, "yield");
        assert!(!holds(&f.c, "g").unwrap());
        f.finish(&first.id, &schedule(&id, tier));
        let second = active(&f);
        assert_ne!(first.id, second.id);
        assert_eq!(priority(&f.c, &second.id).unwrap(), Some(tier.to_owned()));
        assert_eq!(only(&f, "g")["attempt"], 1);
        assert_eq!(only(&f, "h")["priority"], tier);
        assert!(!instructions(&f.c, &second, true)
            .unwrap()
            .unwrap()
            .0
            .contains("\"schedule\""));
        f.finish(&second.id, &schedule(&id, "high"));
        assert_eq!(only(&f, "g")["status"], "unavailable");
        assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
    }
}

#[test]
fn definitive_rejection_or_pending_review_never_retries_and_legacy_defaults_to_yield() {
    let mut f = Fixture::new();
    let (id, r) = f.request();
    // Before B23 neither field existed. The stored event envelope must
    // still verify after restart without converting a yield to a hold.
    let key = format!("a2a.context.{id}");
    f.c.execute(
        "UPDATE app_settings SET value=json_remove(value,'$.request.wait','$.timing') WHERE key=?1",
        [&key],
    )
    .unwrap();
    f.c = db::open_db(f.file.path()).unwrap();
    assert!(instructions(&f.c, &r, true).unwrap().is_some());
    assert!(!holds(&f.c, "g").unwrap());
    assert_eq!(only(&f, "g")["waitMode"], json!("yield"));
    require_review(&f.c, &r, "r");
    let no = format!(r#"!collab-result {{"requestId":"{id}","decision":"reject","reason":"no"}}"#);
    f.finish(&r.id, &no);
    assert!(step(&f, r.created_at + 900_000).is_empty());
    assert_eq!(only(&f, "h")["status"], "pending");
    let reviewer = f.task("review_request");
    f.finish(&reviewer.id, "APPROVED");
    assert_eq!(only(&f, "g")["status"], "rejected");
    assert!(step(&f, r.created_at + 1_200_000).is_empty());
}

#[test]
fn claim_after_deadline_expires_only_its_own_queued_request() {
    let mut f = Fixture::new();
    let (_, first) = begin(&mut f, "hold");
    f.c.execute(
        "UPDATE task_runs SET created_at=?2 WHERE id=?1",
        params![first.id, db::now() - 300_000],
    )
    .unwrap();
    let tx = f.c.unchecked_transaction().unwrap();
    assert!(!retire_invalid(&tx, &first.id, false).unwrap());
    assert!(retire_invalid(&tx, &first.id, true).unwrap());
    tx.commit().unwrap();
    assert_ne!(active(&f).id, first.id);
    assert!(step(&f, db::now()).is_empty());
    assert_eq!(only(&f, "h")["attempt"], 2);
}

#[test]
fn authority_is_rechecked_after_backoff_and_before_manual_retry() {
    for revoke_at_manual in [false, true] {
        let mut f = Fixture::new();
        let (id, r) = begin(&mut f, "hold");
        let before = db::now();
        f.finish(&r.id, &busy(&id));
        let at = only(&f, "g")["nextRetryAt"].as_i64().unwrap();
        assert!((before + 30_000..=db::now() + 30_000).contains(&at));
        let ticket = if revoke_at_manual {
            step(&f, at);
            let next = active(&f);
            f.finish(&next.id, &busy(&id));
            Some(action(&f, "collab_retry"))
        } else {
            None
        };
        f.c.execute("UPDATE members SET is_active=0 WHERE id='v'", [])
            .unwrap();
        if let Some(action) = ticket {
            assert!(decide(&f.c, &action, true).is_err());
        } else {
            step(&f, at);
        }
        assert!(!holds(&f.c, "g").unwrap());
        assert_eq!(only(&f, "g")["status"], "unavailable");
        assert!(only(&f, "g").get("decisionId").is_none());
        assert!(wakeups(&f.c, "g", true).unwrap().is_empty());
    }
}

#[test]
fn rescheduled_priority_persists_across_the_retry_and_old_results_are_not_accepted() {
    let mut f = Fixture::new();
    let (id, first) = begin(&mut f, "hold");
    f.finish(&first.id, &schedule(&id, "low"));
    let scheduled = active(&f);
    f.finish(&scheduled.id, &busy(&id));
    let at = only(&f, "g")["nextRetryAt"].as_i64().unwrap();
    step(&f, at);
    f.c = db::open_db(f.file.path()).unwrap();
    let current = active(&f);
    assert_eq!(priority(&f.c, &current.id).unwrap().as_deref(), Some("low"));
    assert!(priority(&f.c, &first.id).unwrap().is_none());
    assert!(priority(&f.c, &scheduled.id).unwrap().is_none());
    assert!(!instructions(&f.c, &current, true)
        .unwrap()
        .unwrap()
        .0
        .contains("\"schedule\""));
    // Even a completed old output with the same request ID cannot replace
    // the active recipient attempt after a restart.
    f.finish(&scheduled.id, &accepted(&id));
    assert_eq!(active(&f).id, current.id);
    assert!(only(&f, "g").get("summary").is_none());
    assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
    f.finish(&current.id, &accepted(&id));
    assert_eq!(only(&f, "g")["status"], "accepted");
    assert_eq!(only(&f, "g")["attempt"], 2);
}

#[test]
fn delayed_timer_retires_only_one_attempt_and_rolls_back_failed_replacement() {
    let mut f = Fixture::new();
    let (_, first) = begin(&mut f, "hold");
    let late = first.created_at + 9_000_000;
    f.c.execute_batch(
        "CREATE TRIGGER reject_retry BEFORE INSERT ON run_events WHEN NEW.kind='collab_request'
   BEGIN SELECT RAISE(ABORT,'no retry'); END;",
    )
    .unwrap();
    {
        let tx = f.c.unchecked_transaction().unwrap();
        assert!(tick(&tx, true, late).is_err());
    }
    assert_eq!(active(&f).id, first.id);
    assert_eq!(only(&f, "g")["attempt"], 1);
    f.c.execute_batch("DROP TRIGGER reject_retry").unwrap();
    assert_eq!(step(&f, late), vec!["g", "h"]);
    assert_eq!(active(&f).created_at, late);
    assert!(step(&f, late).is_empty());
    assert_eq!(only(&f, "h")["attempt"], 2);
    assert!(!due(&f.c, true, late + 299_999).unwrap());
    let current = active(&f);
    db::cancel_run(&f.c, &current.id).unwrap();
    assert!(!holds(&f.c, "g").unwrap());
    assert!(step(&f, late + 600_000).is_empty());
    assert_eq!(only(&f, "g")["status"], "unavailable");
}

#[test]
fn requester_cannot_select_priority_or_resubmit_unapproved_schedules() {
    let mut f = Fixture::new();
    for bad in [
        REQUEST.replace('}', r#","priority":"high"}"#),
        REQUEST.replace('}', r#","wait":"now"}"#),
    ] {
        let id = f.send(Some("member"));
        f.finish(&id, &bad);
        assert!(cards(&f.c, "h").unwrap().is_empty());
    }
    let (id, run) = begin(&mut f, "hold");
    require_review(&f.c, &run, "r");
    f.finish(&run.id, &schedule(&id, "high"));
    assert_eq!(only(&f, "g")["priority"], "normal");
    assert!(step(&f, run.created_at + 600_000).is_empty());
    completion::human_review(&f.c, &run.id, "rejected").unwrap();
    assert_eq!(only(&f, "h")["status"], "unavailable");
    assert!(!holds(&f.c, "g").unwrap());
    assert!(wakeups(&f.c, "g", true).unwrap().is_empty());
}
