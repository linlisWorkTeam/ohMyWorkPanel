use super::{open_db, seed_group};
use crate::{adapters::RETIRED, db, groups::queue_lifecycle, scheduler};
use rusqlite::{params, Connection};

fn fixture(adapter: &str) -> (tempfile::NamedTempFile, Connection) {
    let file = tempfile::NamedTempFile::new().unwrap();
    seed_group(file.path());
    let c = open_db(file.path()).unwrap();
    c.execute(
        "UPDATE agent_profiles SET adapter=?1 WHERE member_id='a'",
        [adapter],
    )
    .unwrap();
    c.execute_batch("INSERT INTO messages VALUES('old-output','g','a','r-run','earlier response','streaming',10);
    UPDATE task_runs SET output_message_id='old-output',provider_dispatch_id='legacy-handle' WHERE id='r-run';").unwrap();
    (file, c)
}
fn assert_retired(c: &Connection, id: &str) {
    let state: (String, Option<String>) = c
        .query_row(
            "SELECT status,error_message FROM task_runs WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, ("interrupted".to_owned(), Some(RETIRED.to_owned())));
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM run_events WHERE run_id=?1 AND kind='interrupted'",
            [id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn recovery_retains_partial_outputs_and_does_not_replay_a_remote_dispatch() {
    for adapter in ["connecter-remote", "acme-cli", "mock"] {
        let (file, c) = fixture(adapter);
        drop(c);
        db::init_db(file.path()).unwrap();
        let mut c = open_db(file.path()).unwrap();
        queue_lifecycle::recover(&c).unwrap();
        assert_retired(&c, "r-run");
        let (output,handle):(String,String)=c.query_row("SELECT m.content,t.provider_dispatch_id FROM task_runs t JOIN messages m ON t.output_message_id=m.id WHERE t.id='r-run'",[],|r| Ok((r.get(0)?,r.get(1)?))).unwrap();
        assert_eq!(output, "earlier response");
        assert_eq!(handle, "legacy-handle");
        if adapter != "mock" {
            assert_retired(&c, "r-a");
        }
        assert_eq!(
            scheduler::claim_next_run(&mut c, "g").unwrap().unwrap().0,
            if adapter == "mock" { "r-a" } else { "r-b" }
        );
    }
}

#[test]
fn a_retired_executor_cannot_claim_or_replace_an_archived_message() {
    for archived in [false, true] {
        let (_file, mut c) = fixture("connecter-remote");
        c.execute("UPDATE groups SET archived=?1 WHERE id='g'", [archived])
            .unwrap();
        if archived {
            queue_lifecycle::recover(&c).unwrap();
            assert_eq!(
                c.query_row("SELECT status FROM task_runs WHERE id='r-run'", [], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap(),
                "running"
            );
            assert!(scheduler::claim_next_run(&mut c, "g").unwrap().is_none());
            continue;
        }
        c.execute(
            "UPDATE task_runs SET status='completed' WHERE id='r-run'",
            [],
        )
        .unwrap();
        db::insert_run_event(&c, "r-a", "user_dispatch", "{}").unwrap();
        let mut refresh = false;
        assert!(scheduler::try_claim_next(&mut c, "g", &mut refresh, None)
            .unwrap()
            .is_none());
        assert!(refresh);
        assert_retired(&c, "r-a");
        assert_eq!(
            c.query_row(
                "SELECT COUNT(*) FROM messages WHERE parent_run_id='r-a'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        assert!(crate::groups::queue::next(&c, "g").unwrap().is_none());
        let mut decision = crate::groups::queue::QueueAction {
            group_id: "g".into(),
            run_id: Some("r-a".into()),
            action: "retry".into(),
            ..Default::default()
        };
        let tx = c.transaction().unwrap();
        assert!(crate::groups::queue::apply(&tx, &decision).is_err());
        drop(tx);
        decision.action = "skip".into();
        let tx = c.transaction().unwrap();
        crate::groups::queue::apply(&tx, &decision).unwrap();
        tx.commit().unwrap();
        assert_eq!(
            scheduler::claim_next_run(&mut c, "g").unwrap().unwrap().0,
            "r-b"
        );
    }
}

#[tokio::test]
async fn a_late_execution_cannot_poll_a_stale_dispatch_or_reuse_its_context() {
    let (_file, state, c, ctx) = super::prepared_reply("partial", false);
    c.execute(
        "UPDATE task_runs SET provider_dispatch_id='legacy-handle' WHERE id=?1",
        params![ctx.run.id],
    )
    .unwrap();
    assert_eq!(
        scheduler::get_execution_context(&state, &ctx.run.id)
            .err()
            .as_deref(),
        Some(RETIRED)
    );
    let token = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    assert_eq!(
        scheduler::run_agent(&state, &ctx, &token)
            .await
            .unwrap_err(),
        RETIRED
    );
}
