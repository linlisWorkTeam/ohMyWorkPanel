//! Availability changes happen after a real dispatch, before the next claim.
use super::{prepared_reply, setup_rules};
use crate::{
    db,
    groups::{
        completion, dispatch,
        queue::{self, QueueAction},
        queue_access,
    },
    scheduler,
};
use rusqlite::{params, Connection};

fn status(c: &Connection, member: &str, state: &str) {
    assert_eq!(
        c.execute(
            "UPDATE agent_profiles SET runtime_status=?2 WHERE member_id=?1",
            params![member, state]
        )
        .unwrap(),
        1
    );
}
fn action(kind: &str, run: &str, member: Option<&str>) -> QueueAction {
    QueueAction {
        group_id: "g".into(),
        run_id: Some(run.into()),
        action: kind.into(),
        agent_member_id: member.map(str::to_owned),
        ..Default::default()
    }
}
fn rejected(c: &mut Connection, action: QueueAction) {
    assert!(matches!(queue_access::act(c,None,&action),
        Err(queue_access::Error::Invalid(msg)) if msg==db::UNAVAILABLE));
}

#[test]
fn unavailable_before_claim_blocks_once_without_output_until_a_user_decides() {
    for choice in ["retry", "replace", "skip"] {
        let (file, state, mut c, ctx) = prepared_reply("finished", true);
        let id = queue::snapshot(&c, "g").unwrap().waiting[0].run_id.clone();
        let later = dispatch::send(&mut c, "g", "u", "another".into(), &[], None)
            .unwrap()
            .result
            .run_ids
            .remove(0);
        status(&c, "b", "unavailable");
        // The original worker still owns its response even after redetection.
        status(&c, "a", "unavailable");
        assert!(scheduler::get_execution_context(&state, &ctx.run.id).is_ok());
        completion::finish(&mut c, &ctx.run.id).unwrap().unwrap();
        let mut changed = false;
        assert!(scheduler::try_claim_next(&mut c, "g", &mut changed, None)
            .unwrap()
            .is_none());
        assert!(changed);
        let runs = db::get_runs(&c, "g").unwrap();
        assert_eq!(runs[0].status, "completed");
        assert_eq!(runs[1].id, id);
        assert_eq!(runs[1].status, "failed");
        assert_eq!(runs[1].error_message.as_deref(), Some(db::UNAVAILABLE));
        assert!(runs[1].output_message_id.is_none() && runs[1].started_at.is_none());
        assert_eq!(runs[2].status, "queued");
        drop(c);
        db::init_db(file.path()).unwrap();
        let mut c = db::open_db(file.path()).unwrap();
        rejected(&mut c, action("retry", &id, None));
        rejected(&mut c, action("retry", &id, Some("a")));
        assert_eq!(db::get_runs(&c, "g").unwrap().len(), 3);
        status(&c, "a", "ready");
        if choice == "retry" {
            status(&c, "b", "ready")
        }
        let mut changed = false;
        assert!(scheduler::try_claim_next(&mut c, "g", &mut changed, None)
            .unwrap()
            .is_none());
        assert!(!changed);
        assert_eq!(queue::snapshot(&c, "g").unwrap().pending[0].run_id, id);
        let request = match choice {
            "skip" => action("skip", &id, None),
            "replace" => action("retry", &id, Some("a")),
            _ => action("retry", &id, None),
        };
        let next = queue_access::act(&mut c, None, &request)
            .unwrap()
            .unwrap_or(later);
        assert_eq!(
            scheduler::claim_next_run(&mut c, "g").unwrap().unwrap().0,
            next
        );
        let expected = if choice == "retry" { "b" } else { "a" };
        assert_eq!(
            scheduler::get_execution_context(&state, &next)
                .unwrap()
                .agent
                .id,
            expected
        );
    }
}

#[test]
fn unavailable_cannot_jump_or_accept_an_append_but_existing_output_is_kept() {
    let (_file, _state, mut c, ctx) = prepared_reply("finished", true);
    let id = queue::snapshot(&c, "g").unwrap().waiting[0].run_id.clone();
    let mut add = action("append", &ctx.run.id, None);
    add.instruction = Some("one more thing".into());
    queue_access::act(&mut c, None, &add).unwrap();
    status(&c, "b", "unavailable");
    status(&c, "a", "unavailable");
    rejected(&mut c, action("jump", &id, None));
    rejected(&mut c, add);
    assert!(!queue::snapshot(&c, "g").unwrap().waiting[0].priority);
    completion::finish(&mut c, &ctx.run.id).unwrap().unwrap();
    let runs = db::get_runs(&c, "g").unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].status, "completed");
}

#[test]
fn unavailable_review_goes_to_a_human_before_or_after_enqueue() {
    for timing in ["explicit", "structured", "queued"] {
        let (_file, _state, mut c, ctx) = prepared_reply("first", true);
        completion::finish(&mut c, &ctx.run.id).unwrap();
        if timing != "explicit" {
            setup_rules(&c, vec![], Some("a"))
        }
        let (parent, msg) = scheduler::claim_next_run(&mut c, "g").unwrap().unwrap();
        let answer = if timing == "explicit" {
            "done\n!review @AgentA"
        } else {
            "done"
        };
        c.execute(
            "UPDATE messages SET content=?2 WHERE id=?1",
            params![msg, answer],
        )
        .unwrap();
        if timing != "queued" {
            status(&c, "a", "unavailable")
        }
        assert!(completion::finish(&mut c, &parent).unwrap().unwrap().1);
        status(&c, "a", "unavailable");
        assert!(scheduler::claim_next_run(&mut c, "g").unwrap().is_none());
        let runs = db::get_runs(&c, "g").unwrap();
        assert!(runs[1].reviewer_member_id.is_none());
        assert!(runs[1].error_message.as_deref().unwrap().contains("人工"));
        if timing == "queued" {
            assert_eq!(runs[2].status, "cancelled");
            assert!(runs[2].output_message_id.is_none());
        } else {
            assert_eq!(runs.len(), 2)
        }
        assert!(completion::human_review(&c, &parent, "approved").unwrap());
    }
}

#[test]
fn unavailable_delegate_does_not_publish_partial_mentions_or_rollback_the_reply() {
    let (_file, _state, mut c, ctx) =
        prepared_reply("done\n!delegate @AgentC\n!delegate @AgentB", false);
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('c','g','agent','AgentC','','',1);").unwrap();
    status(&c, "b", "unavailable");
    completion::finish(&mut c, &ctx.run.id).unwrap().unwrap();
    let runs = db::get_runs(&c, "g").unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, "completed");
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM mentions WHERE message_id=?1",
            [&ctx.run.output_message_id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn unavailable_queue_failure_is_atomic_even_if_a_decision_event_is_ignored() {
    let (_file, _state, mut c, ctx) = prepared_reply("finished", true);
    completion::finish(&mut c, &ctx.run.id).unwrap();
    status(&c, "b", "unavailable");
    c.execute_batch(
        "CREATE TRIGGER skip_event BEFORE INSERT ON run_events
        WHEN NEW.kind='queue_pending' BEGIN SELECT RAISE(IGNORE); END",
    )
    .unwrap();
    assert!(scheduler::claim_next_run(&mut c, "g").is_err());
    let run = db::get_runs(&c, "g").unwrap().remove(1);
    assert_eq!(run.status, "queued");
    assert!(run.output_message_id.is_none());
    c.execute_batch("DROP TRIGGER skip_event").unwrap();
    assert!(scheduler::claim_next_run(&mut c, "g").unwrap().is_none());
    assert_eq!(queue::snapshot(&c, "g").unwrap().pending.len(), 1);
}

#[test]
fn unavailable_legacy_chat_keeps_its_original_request_and_waits_for_manual_retry() {
    let file = tempfile::NamedTempFile::new().unwrap();
    super::seed_group(file.path());
    let mut c = db::open_db(file.path()).unwrap();
    c.execute_batch(
        "UPDATE groups SET group_kind='chat' WHERE id='g';
        DELETE FROM task_runs WHERE id!='r-a'",
    )
    .unwrap();
    status(&c, "a", "unavailable");
    assert!(scheduler::claim_next_run(&mut c, "g").unwrap().is_none());
    assert!(
        matches!(queue_access::retry(&mut c,None,"r-a"),Err(queue_access::Error::Invalid(m)) if m==db::UNAVAILABLE)
    );
    status(&c, "a", "ready");
    assert!(scheduler::claim_next_run(&mut c, "g").unwrap().is_none());
    let next = queue_access::retry(&mut c, None, "r-a").unwrap().unwrap().0;
    assert_eq!(
        scheduler::claim_next_run(&mut c, "g").unwrap().unwrap().0,
        next
    );
}

fn synthetic_tool(c: &Connection, dir: &std::path::Path) -> std::path::PathBuf {
    let tool = dir.join("offline-fixture.exe");
    std::fs::write(&tool, b"fixture only; never run").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    c.execute("UPDATE agent_profiles SET adapter='codex',executable_path=?1,runtime_status='ready' WHERE member_id='b'",[tool.to_str().unwrap()]).unwrap();
    tool
}

#[test]
fn preflight_removal_before_dispatch_is_atomic_and_reinstall_requires_resend() {
    let (_file, _state, mut c, _ctx) = prepared_reply("first", false);
    let dir = tempfile::tempdir().unwrap();
    let path = synthetic_tool(&c, dir.path());
    std::fs::remove_file(path).unwrap();
    let send = |c: &mut Connection| {
        dispatch::send(
            c,
            "g",
            "u",
            "atomic-missing".into(),
            &["a".into(), "b".into()],
            None,
        )
    };
    assert!(
        matches!(send(&mut c),Err(dispatch::SendError::Invalid(reason)) if reason==db::UNAVAILABLE)
    );
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM messages WHERE content='atomic-missing'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    synthetic_tool(&c, dir.path());
    assert_eq!(db::get_runs(&c, "g").unwrap().len(), 1);
    assert_eq!(send(&mut c).unwrap().result.run_ids.len(), 2);
}

#[test]
fn preflight_removed_or_foreign_tool_cannot_start_a_queued_task() {
    for web in [false, true] {
        let (_file, _state, mut c, ctx) = prepared_reply("first", false);
        let dir = tempfile::tempdir().unwrap();
        let tool = synthetic_tool(&c, dir.path());
        let run = dispatch::send(
            &mut c,
            "g",
            "u",
            "run when ready".into(),
            &["b".into()],
            None,
        )
        .unwrap()
        .result
        .run_ids
        .remove(0);
        if !web {
            std::fs::remove_file(tool).unwrap();
        }
        completion::finish(&mut c, &ctx.run.id).unwrap().unwrap();
        let mut changed = false;
        assert!(
            scheduler::try_claim_next(&mut c, "g", &mut changed, Some(web))
                .unwrap()
                .is_none()
        );
        assert!(changed);
        let stopped = db::get_runs(&c, "g")
            .unwrap()
            .into_iter()
            .find(|r| r.id == run)
            .unwrap();
        assert_eq!(stopped.status, "failed");
        assert!(stopped.started_at.is_none() && stopped.output_message_id.is_none());
        assert_eq!(queue::snapshot(&c, "g").unwrap().pending[0].run_id, run);
        assert_eq!(
            db::require_available_executor(&c, "b").unwrap_err(),
            db::UNAVAILABLE
        );
    }
}

#[test]
fn preflight_removed_worker_cannot_jump_or_retry_before_repair() {
    let (_file, _state, mut c, ctx) = prepared_reply("first", true);
    let dir = tempfile::tempdir().unwrap();
    let tool = synthetic_tool(&c, dir.path());
    let run = queue::snapshot(&c, "g").unwrap().waiting[0].run_id.clone();
    std::fs::remove_file(tool).unwrap();
    rejected(&mut c, action("jump", &run, None));
    completion::finish(&mut c, &ctx.run.id).unwrap().unwrap();
    assert!(
        scheduler::try_claim_next(&mut c, "g", &mut false, Some(false))
            .unwrap()
            .is_none()
    );
    status(&c, "b", "ready");
    rejected(&mut c, action("retry", &run, None));
    assert!(
        matches!(queue_access::retry(&mut c,None,&run),Err(queue_access::Error::Invalid(e)) if e==db::UNAVAILABLE)
    );
    assert_eq!(db::get_runs(&c, "g").unwrap().len(), 2);
    let retry = queue_access::act(&mut c, None, &action("retry", &run, Some("a")))
        .unwrap()
        .unwrap();
    assert_eq!(
        scheduler::try_claim_next(&mut c, "g", &mut false, Some(false))
            .unwrap()
            .unwrap()
            .0,
        retry
    );
}
