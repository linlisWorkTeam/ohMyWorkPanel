use super::{open_db, seed_group};
use crate::{db, groups::queue_lifecycle, scheduler::claim_next_run};
use rusqlite::Connection;

fn fixture() -> (tempfile::NamedTempFile, Connection) {
    let file = tempfile::NamedTempFile::new().unwrap();
    seed_group(file.path());
    let c = open_db(file.path()).unwrap();
    // The user intentionally types the same marker. Only the registered
    // internal run has an authoritative campaign binding.
    c.execute_batch(
        "UPDATE messages SET content='[[MARKETING_INTERNAL:job:planning]]' WHERE id='m';
         INSERT INTO messages VALUES
           ('internal','g','u',NULL,'[[MARKETING_INTERNAL:job:planning]]','completed',1),
           ('partial','g','a','r-run','keep partial','streaming',2);
         UPDATE task_runs SET root_message_id='internal',output_message_id='partial' WHERE id='r-run';
         INSERT INTO content_campaigns(id,group_id,requested_by,planner_agent_id,writer_agent_id,
             status,source_mode,head_ref,snapshot_json,planner_run_id,created_at,updated_at)
         VALUES('job','g','u','a','b','planning','local','ref','old snapshot','r-run',1,1);"
    ).unwrap();
    db::insert_run_event(&c, "r-a", "user_dispatch", "{}").unwrap();
    (file, c)
}

fn status(c: &Connection, id: &str) -> String {
    c.query_row("SELECT status FROM task_runs WHERE id=?1", [id], |r| {
        r.get(0)
    })
    .unwrap()
}

#[test]
fn retired_marketing_restart_keeps_history_and_releases_regular_queue() {
    let (file, mut c) = fixture();
    db::init_db(file.path()).unwrap();
    assert_eq!(status(&c, "r-run"), "cancelled");
    assert!(c
        .query_row(
            "SELECT status='cancelled' AND content='keep partial' FROM messages WHERE id='partial'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    assert!(c
        .query_row(
            "SELECT status='failed' AND snapshot_json='old snapshot' FROM content_campaigns",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    db::init_db(file.path()).unwrap();
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM run_events WHERE run_id='r-run' AND kind='queue_terminated'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert!(db::retry_run(&c, "r-run").is_err());
    assert_eq!(queue_lifecycle::desktop_wakeups(&c).unwrap(), ["g"]);
    assert_eq!(claim_next_run(&mut c, "g").unwrap().unwrap().0, "r-a");
    assert_eq!(status(&c, "r-b"), "queued");
}

#[test]
fn retired_marketing_queued_writer_and_legacy_retries_never_reach_output() {
    let (_file, mut c) = fixture();
    c.execute_batch("UPDATE task_runs SET status='completed' WHERE id='r-run';
        UPDATE task_runs SET root_message_id='internal',agent_member_id='b' WHERE id='r-a';
        UPDATE messages SET content='[[MARKETING_INTERNAL:job:revising]]' WHERE id='internal';
        UPDATE content_campaigns SET status='writing',writer_run_id='r-a';
        INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at)
            VALUES('old','g','internal','b',0,'failed',2),('retry','g','internal','b',0,'queued',2);"
    ).unwrap();
    db::insert_run_event(&c, "old", "retry_of", r#"{"runId":"r-a"}"#).unwrap();
    db::insert_run_event(&c, "retry", "retry_of", r#"{"runId":"old"}"#).unwrap();
    db::insert_run_event(&c, "old", "user_dispatch", "{}").unwrap();
    db::insert_run_event(&c, "old", "queue_pending", "{}").unwrap();
    assert_eq!(claim_next_run(&mut c, "g").unwrap().unwrap().0, "r-b");
    assert_eq!(status(&c, "retry"), "cancelled");
    assert_eq!(status(&c, "r-a"), "cancelled");
    assert_eq!(status(&c, "r-run"), "completed");
    assert_eq!(status(&c, "old"), "failed");
    assert!(db::retry_run(&c, "old").is_err());
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM messages WHERE parent_run_id IN ('retry','r-a')",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn retired_marketing_late_callbacks_do_not_create_reviews_or_retry_prompts() {
    for succeeded in [true, false] {
        let (_file, state, c, ctx) = super::prepared_reply("stale answer\n!review @AgentB", false);
        c.execute(
            "INSERT INTO content_campaigns(id,group_id,requested_by,planner_agent_id,writer_agent_id,
                 status,source_mode,head_ref,snapshot_json,planner_run_id,created_at,updated_at)
             VALUES('job','g','u','a','b','planning','local','ref','frozen',?1,1,1)",[&ctx.run.id]
        ).unwrap();
        if succeeded {
            crate::scheduler::finish_completed(&state, &ctx).await;
        } else {
            crate::scheduler::finish_failed(&state, &ctx.run.id, "old failure").await;
        }
        let jobs = db::get_runs(&c, "g").unwrap();
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].status, "cancelled");
        assert!(crate::groups::queue::snapshot(&c, "g")
            .unwrap()
            .pending
            .is_empty());
    }
}

#[test]
fn retired_marketing_recovery_and_review_cancellation_are_atomic() {
    let (file, mut c) = fixture();
    c.execute_batch("UPDATE task_runs SET status='awaiting_review',review_status='pending' WHERE id='r-run';
        UPDATE messages SET status='completed' WHERE id='partial';
        INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,parent_run_id,status,created_at)
          VALUES('review','g','partial','b',1,'r-run','queued',1);
        CREATE TRIGGER block_stop BEFORE INSERT ON run_events WHEN NEW.kind='queue_terminated'
          BEGIN SELECT RAISE(ABORT,'refuse'); END;").unwrap();
    assert!(queue_lifecycle::recover(&c).is_err());
    assert_eq!(status(&c, "r-run"), "awaiting_review");
    assert_eq!(status(&c, "review"), "queued");
    c.execute("DROP TRIGGER block_stop", []).unwrap();
    db::init_db(file.path()).unwrap();
    assert_eq!(status(&c, "r-run"), "cancelled");
    assert_eq!(status(&c, "review"), "cancelled");
    assert_eq!(claim_next_run(&mut c, "g").unwrap().unwrap().0, "r-a");
}

#[test]
fn retired_marketing_closed_jobs_cannot_be_retried_without_restart() {
    let (_file, c) = fixture();
    c.execute_batch(
        "UPDATE task_runs SET status='failed' WHERE id='r-run';
        UPDATE content_campaigns SET status='failed';",
    )
    .unwrap();
    assert!(db::retry_run(&c, "r-run").is_err());
    assert_eq!(
        c.query_row("SELECT count(*) FROM task_runs", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert!(db::retry_run(&c, "r-b").unwrap().is_some());
}

#[test]
fn retired_marketing_ignores_archived_groups_and_foreign_or_mismatched_bindings() {
    let (file, mut c) = fixture();
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    db::init_db(file.path()).unwrap();
    assert!(claim_next_run(&mut c, "g").unwrap().is_none());
    assert_eq!(status(&c, "r-run"), "running");
    assert!(c
        .query_row("SELECT status='planning' FROM content_campaigns", [], |r| r
            .get::<_, bool>(0))
        .unwrap());
    c.execute_batch(
        "UPDATE groups SET archived=0 WHERE id='g';
        UPDATE content_campaigns SET group_id='another';",
    )
    .unwrap();
    db::init_db(file.path()).unwrap();
    assert_eq!(status(&c, "r-run"), "interrupted");
    assert!(c.query_row("SELECT status='interrupted' AND content='keep partial' FROM messages WHERE id='partial'", [],|r|r.get::<_,bool>(0)).unwrap());
    // Check an unstarted task in a separate database, without replaying the interrupted attempt.
    let (_queued_file, mut c) = fixture();
    c.execute(
        "UPDATE task_runs SET status='queued',output_message_id=NULL WHERE id='r-run'",
        [],
    )
    .unwrap();
    c.execute(
        "UPDATE content_campaigns SET group_id='g',planner_agent_id='b'",
        [],
    )
    .unwrap();
    assert_eq!(claim_next_run(&mut c, "g").unwrap().unwrap().0, "r-run");
}
