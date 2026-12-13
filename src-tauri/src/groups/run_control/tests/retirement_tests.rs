//! Retirement must commit together with the final state of the running task.
use super::*;
use crate::groups::{admin, archive_work, completion, retirement};

fn retire(c: &mut Connection) {
    let tx = c.transaction().unwrap();
    admin::deactivate(&tx, "g", "a").unwrap();
    tx.commit().unwrap();
}

fn finished(c: &Connection, state: &str) {
    let run = completion::run_by_id(c, "job").unwrap();
    assert_eq!(run.status, state);
    assert_eq!(run.output_message_id.as_deref(), Some("out"));
    assert_eq!(completion::final_output(c, &run).unwrap(), "partial work");
    assert!(!db::get_member(c, "a").unwrap().is_active);
    assert!(!retirement::pending(c, "a").unwrap());
    let total: i64 = c
        .query_row(
            "SELECT count(*) FROM task_runs WHERE group_id='g'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(total, 1);
}

#[test]
fn prior_append_does_not_replay_or_rollback_the_retiring_agents_last_output() {
    let (_file, mut c) = fixture();
    let mut add = action("append");
    add.instruction = Some("additional note".into());
    queue_access::act(&mut c, None, &add).unwrap();
    retire(&mut c);
    completion::finish(&mut c, "job").unwrap().unwrap();
    assert_eq!(appended(&c, "job").unwrap(), ["additional note"]);
    finished(&c, "completed");
}

#[test]
fn retiring_agent_can_be_paused_but_cannot_accept_more_append_requests() {
    let (_file, mut c) = fixture();
    retire(&mut c);
    let mut add = action("append");
    add.instruction = Some("late".into());
    assert!(queue_access::act(&mut c, None, &add).is_err());
    assert!(appended(&c, "job").unwrap().is_empty());
    queue_access::act(&mut c, None, &action("pause")).unwrap();
    finished(&c, "interrupted");
}

#[test]
fn confirmed_archive_closes_the_retirement_in_the_same_transaction() {
    let (_file, mut c) = fixture();
    retire(&mut c);
    let tx = c.transaction().unwrap();
    let work = archive_work::inspect(&tx, "g").unwrap();
    archive_work::terminate(&tx, "g", &work).unwrap();
    finished(&tx, "cancelled");
    tx.rollback().unwrap();
    assert_eq!(completion::run_by_id(&c, "job").unwrap().status, "running");
    assert!(db::get_member(&c, "a").unwrap().is_active);
    assert!(retirement::pending(&c, "a").unwrap());
}

#[test]
fn interrupted_chat_keeps_its_output_and_is_never_requeued_for_a_retiring_agent() {
    let (file, mut c) = fixture();
    c.execute_batch(
        "UPDATE groups SET group_kind='chat' WHERE id='g';
         DELETE FROM run_events WHERE run_id='job' AND kind='user_dispatch';",
    )
    .unwrap();
    retire(&mut c);
    drop(c);
    for _ in 0..2 {
        db::init_db(file.path()).unwrap();
        let c = db::open_db(file.path()).unwrap();
        finished(&c, "interrupted");
        let pending: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM run_events
             WHERE run_id='job' AND kind='queue_pending')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!pending);
    }
}

#[test]
fn failed_member_update_rolls_back_the_entire_completion() {
    let (_file, mut c) = fixture();
    retire(&mut c);
    c.execute_batch(
        "CREATE TRIGGER deny_retirement BEFORE UPDATE OF is_active ON members
         WHEN OLD.id='a' AND NEW.is_active=0
         BEGIN SELECT RAISE(ABORT,'retirement denied'); END;",
    )
    .unwrap();
    assert!(completion::finish(&mut c, "job").is_err());
    assert_eq!(completion::run_by_id(&c, "job").unwrap().status, "running");
    let status: String = c
        .query_row("SELECT status FROM messages WHERE id='out'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(status, "streaming");
    assert!(retirement::pending(&c, "a").unwrap());
    c.execute_batch("DROP TRIGGER deny_retirement").unwrap();
    completion::finish(&mut c, "job").unwrap().unwrap();
    finished(&c, "completed");
}
