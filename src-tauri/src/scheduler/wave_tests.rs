//! The real dispatcher, claimant, completion transaction and review queue
//! operate on an isolated SQLite file. No adapter process is started.
use super::{claim_next_run, get_execution_context, EventSender, SchedulerState};
use crate::{
    db,
    groups::{completion, dispatch, handoff, queue::QueueAction, queue_access, queue_lifecycle},
    models::ExecutionContext,
    workflow::{self, wave, ApproveWaveItem, ApproveWavesInput},
};
use rusqlite::{params, Connection};

const PLAN: &str = r#"!wave-plan {"title":"offline","tasks":[{"memberId":"b","instruction":"first-only"},{"memberId":"c","instruction":"second-only"}]}"#;
const ONE: &str =
    r#"!wave-plan {"title":"offline","tasks":[{"memberId":"b","instruction":"first-only"}]}"#;
const COMPLETE: &str = r#"!wave-check {"decision":"complete","reason":"all good"}"#;

fn fixture() -> (tempfile::NamedTempFile, Connection) {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let conn = db::open_db(file.path()).unwrap();
    conn.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,announcement,created_at)
           VALUES ('g','Group','shared','u','a','trusted-rule',1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
           ('u','g','user','Owner','','',1,'seed-user-root'),('a','g','agent','Leader','','',1,NULL),
           ('b','g','agent','Builder','','',1,NULL),('c','g','agent','Reviewer','','',1,NULL);
         INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES
           ('a','codex','ready',1),('b','codex','ready',1),('c','codex','ready',1);
         INSERT INTO messages VALUES ('old','g','u',NULL,'private-ordinary-history','completed',1);
         INSERT INTO project_versions(id,group_id,name,kind,status,what,created_at,updated_at)
           VALUES ('v','g','v1','draft','planning','approved-goal',1,1);"
    ).unwrap();
    (file, conn)
}

fn start(conn: &mut Connection) -> String {
    let (_, waves) = workflow::approve_waves(
        conn,
        "v",
        &ApproveWavesInput {
            waves: vec![ApproveWaveItem {
                title: "offline".into(),
            }],
        },
    )
    .unwrap();
    let id = waves[0].id.clone();
    let group = db::get_group(conn, "g").unwrap();
    let tx = conn.transaction().unwrap();
    let current = workflow::play_wave(&tx, &id).unwrap();
    let root = wave::start(&tx, &group, "u", &current).unwrap();
    assert!(wave::marked(&tx, &root).unwrap());
    tx.commit().unwrap();
    id
}

fn claim(file: &tempfile::NamedTempFile, conn: &mut Connection, agent: &str) -> ExecutionContext {
    let (run, _) = claim_next_run(conn, "g").unwrap().unwrap();
    assert!(claim_next_run(conn, "g").unwrap().is_none());
    let state = SchedulerState {
        db_path: file.path().to_owned(),
        event_sender: EventSender::Web(tokio::sync::broadcast::channel(1).0),
        cancellations: Default::default(),
        scheduling_groups: Default::default(),
        live_sessions: Default::default(),
    };
    let ctx = get_execution_context(&state, &run).unwrap();
    assert_eq!(ctx.agent.id, agent);
    ctx
}

fn complete(conn: &mut Connection, ctx: &ExecutionContext, output: &str) -> bool {
    conn.execute(
        "UPDATE messages SET content=?1 WHERE id=?2",
        params![output, ctx.run.output_message_id],
    )
    .unwrap();
    completion::finish(conn, &ctx.run.id).unwrap().unwrap().1
}

fn visible(conn: &Connection, id: &str) -> String {
    db::project_messages_for_client(conn, db::get_messages_recent(conn, "g", 50).unwrap())
        .unwrap()
        .into_iter()
        .find(|m| m.parent_run_id.as_deref() == Some(id))
        .unwrap()
        .content
}

fn action(conn: &mut Connection, id: &str, kind: &str, note: Option<&str>) -> Option<String> {
    queue_access::act(
        conn,
        None,
        &QueueAction {
            group_id: "g".into(),
            run_id: Some(id.into()),
            action: kind.into(),
            instruction: note.map(str::to_owned),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn ordinary_output_cannot_launch_a_wave_or_mix_its_commands_with_delegation() {
    let (file, mut conn) = fixture();
    dispatch::send(&mut conn, "g", "u", "ordinary".into(), &[], None).unwrap();
    let task = claim(&file, &mut conn, "a");
    let text = format!("!delegate @Builder\n{PLAN}");
    complete(&mut conn, &task, &text);
    assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 1);
    assert_eq!(
        workflow::get_version(&conn, "v").unwrap().status,
        "planning"
    );
    assert!(!db::get_message_channel_text(
        &conn,
        "g",
        task.run.output_message_id.as_deref().unwrap(),
        "final"
    )
    .unwrap()
    .contains("!wave-plan"));
    let examples = format!("> {PLAN}\n~~~\n{COMPLETE}\n~~~\n    {PLAN}");
    assert_eq!(
        handoff::visible_text(&format!("{examples}\n{PLAN}")),
        examples
    );
    assert!(!handoff::visible_text(COMPLETE).contains("!wave-check"));
}

#[test]
fn precheck_commands_in_ordinary_outputs_do_not_create_delegation_or_a_verdict() {
    let (file, mut conn) = fixture();
    dispatch::send(&mut conn, "g", "u", "test".into(), &[], None).unwrap();
    let task = claim(&file, &mut conn, "a");
    complete(&mut conn, &task, &format!("!delegate @Builder\n{PASS}"));
    assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 1);
    assert!(!visible(&conn, &task.run.id).contains("!precheck"));
    assert_eq!(
        workflow::get_version(&conn, "v").unwrap().status,
        "planning"
    );
    let example = format!("> {PASS}\n~~~\n{PASS}\n~~~");
    assert_eq!(handoff::visible_text(&example), example);
}

#[test]
fn wave_is_serial_review_gated_and_delivers_only_the_reviewed_outputs_to_the_manager() {
    let (file, mut conn) = fixture();
    let wave_id = start(&mut conn);
    let plan = claim(&file, &mut conn, "a");
    for value in ["approved-goal", "!wave-plan", "trusted-rule"] {
        assert!(plan.prompt.contains(value), "missing {value}");
    }
    for value in [
        "private-ordinary-history",
        "!delegate ",
        "!version ",
        "!ask ",
    ] {
        assert!(!plan.prompt.contains(value), "leaked {value}");
    }
    assert!(complete(
        &mut conn,
        &plan,
        &format!("!review @Reviewer\n{PLAN}")
    ));
    db::insert_run_event(&conn, &plan.run.id, "trace", "not JSON").unwrap();
    let preview = visible(&conn, &plan.run.id);
    assert!(
        preview.contains("first-only") && preview.contains("second-only"),
        "{preview}"
    );
    assert!(!preview.contains("!wave-plan"));
    let review = claim(&file, &mut conn, "c");
    assert!(review.root_task.contains("first-only"));
    assert!(!review.prompt.contains("private-ordinary-history"));
    assert!(!complete(&mut conn, &review, "APPROVED"));
    assert!(!visible(&conn, &plan.run.id).contains("first-only"));
    assert!(completion::finish(&mut conn, &plan.run.id)
        .unwrap()
        .is_none());
    let first = claim(&file, &mut conn, "b");
    assert!(first.root_task.contains("first-only"));
    assert!(!first.prompt.contains("second-only"));
    assert!(first.recent_chat.is_empty());
    assert!(complete(&mut conn, &first, "result-1\n!review @Reviewer"));
    assert!(completion::human_review(&conn, &first.run.id, "approved").unwrap());
    assert!(!completion::human_review(&conn, &first.run.id, "approved").unwrap());
    let second = claim(&file, &mut conn, "c");
    assert!(second.root_task.contains("second-only"));
    assert!(!second.prompt.contains("result-1"));
    complete(&mut conn, &second, "result-2");
    let check = claim(&file, &mut conn, "a");
    for value in ["result-1", "result-2", "!wave-check"] {
        assert!(check.prompt.contains(value), "missing {value}");
    }
    assert!(complete(
        &mut conn,
        &check,
        &format!("!review @Reviewer\n{COMPLETE}")
    ));
    let preview = visible(&conn, &check.run.id);
    assert!(preview.contains("all good") && !preview.contains("!wave-check"));
    assert!(completion::human_review(&conn, &check.run.id, "approved").unwrap());
    assert_eq!(workflow::get_wave(&conn, &wave_id).unwrap().status, "done");
    assert_eq!(
        workflow::get_version(&conn, "v").unwrap().status,
        "awaiting_acceptance"
    );
    let precheck = claim(&file, &mut conn, "a");
    assert!(workflow::precheck::marked(&conn, &precheck.run.id).unwrap());
    assert!(precheck.continued);
    for value in ["!precheck", "trusted-rule", "approved-goal"] {
        assert!(precheck.prompt.contains(value), "missing {value}");
    }
    for value in [
        "private-ordinary-history",
        "!wave-plan ",
        "!delegate ",
        "!ask ",
    ] {
        assert!(!precheck.prompt.contains(value), "leaked {value}");
    }
    let text = format!("!review @Reviewer\n{PASS}");
    assert!(complete(&mut conn, &precheck, &text));
    let preview = visible(&conn, &precheck.run.id);
    for value in ["evidence-verified", "one-issue", "one-risk"] {
        assert!(preview.contains(value), "{preview}");
    }
    assert!(!preview.contains("!precheck"));
    assert!(!db::get_message_channel_text(
        &conn,
        "g",
        precheck.run.output_message_id.as_deref().unwrap(),
        "final"
    )
    .unwrap()
    .contains("!precheck"));
    let reviewer = claim(&file, &mut conn, "c");
    assert!(reviewer.root_task.contains("one-risk"));
    assert!(!reviewer.prompt.contains("private-ordinary-history"));
    assert!(!workflow::precheck::marked(&conn, &reviewer.run.id).unwrap());
    assert!(workflow::acceptance::active(&conn, &precheck.run.id)
        .unwrap()
        .is_some());
    complete(&mut conn, &reviewer, "APPROVED");
    assert!(workflow::acceptance::active(&conn, &precheck.run.id)
        .unwrap()
        .is_none());
    let report = acceptance(&file, &conn);
    assert_eq!(report.status, "pending");
    assert_eq!(report.issues, ["one-issue"]);
    assert_eq!(report.risks, ["one-risk"]);
    assert_eq!(
        workflow::get_version(&conn, "v").unwrap().status,
        "awaiting_acceptance"
    );
    assert!(claim_next_run(&mut conn, "g").unwrap().is_none());
}

const PASS: &str = r#"!precheck {"decision":"pass","reason":"evidence-verified","issues":["one-issue"],"risks":["one-risk"]}"#;

fn acceptance(file: &tempfile::NamedTempFile, c: &Connection) -> workflow::acceptance::Acceptance {
    workflow::board_with_git(
        file.path(),
        &db::get_group(c, "g").unwrap(),
        crate::git_inspect::GitSnapshot::unavailable("offline"),
    )
    .unwrap()
    .acceptance
    .remove(0)
}

fn precheck_fixture() -> (tempfile::NamedTempFile, Connection, String) {
    let (file, mut c) = fixture();
    c.execute(
        "UPDATE project_versions SET status='awaiting_release' WHERE id='v'",
        [],
    )
    .unwrap();
    let tx = c.transaction().unwrap();
    let result = workflow::acceptance::decide(
        &tx,
        &db::get_group(&tx, "g").unwrap(),
        &workflow::get_version(&tx, "v").unwrap(),
        "u",
        "recheck",
        None,
        None,
    )
    .unwrap();
    tx.commit().unwrap();
    (file, c, result.run_id.unwrap())
}

#[test]
fn admin_controls_do_not_leak_as_partial_streams_or_failed_attempts_but_work_still_streams() {
    for (stage, fragment) in [
        ("precheck", "!prech"),
        ("plan", "!wave-pl"),
        ("check", "!wave-ch"),
        ("work", "work-progress"),
    ] {
        let (file, mut conn) = fixture();
        start(&mut conn);
        let mut ctx = claim(&file, &mut conn, "a");
        if stage != "plan" {
            complete(&mut conn, &ctx, ONE);
            ctx = claim(&file, &mut conn, "b");
            if stage != "work" {
                complete(&mut conn, &ctx, "finished work");
                ctx = claim(&file, &mut conn, "a");
                if stage == "precheck" {
                    complete(&mut conn, &ctx, COMPLETE);
                    ctx = claim(&file, &mut conn, "a");
                }
            }
        }
        let (sender, mut rx) = tokio::sync::broadcast::channel(4);
        let state = SchedulerState {
            db_path: file.path().to_owned(),
            event_sender: EventSender::Web(sender),
            cancellations: Default::default(),
            scheduling_groups: Default::default(),
            live_sessions: Default::default(),
        };
        super::append_delta(&state, &ctx.run, "final", fragment, false).unwrap();
        let work = stage == "work";
        assert_eq!(rx.try_recv().is_ok(), work, "{stage}");
        let id = &ctx.run.id;
        let raw = || {
            db::get_message_channel_text(
                &conn,
                "g",
                ctx.run.output_message_id.as_deref().unwrap(),
                "final",
            )
            .unwrap_or_default()
        };
        assert_eq!(raw().contains(fragment), work);
        assert_eq!(visible(&conn, id).contains(fragment), work);
        queue_lifecycle::fail(&mut conn, id, "timeout").unwrap();
        assert_eq!(visible(&conn, id).contains(fragment), work);
    }
}

#[test]
fn precheck_snapshot_waits_for_review_settlement_and_ignores_overridden_replies() {
    for override_review in [false, true] {
        let (file, mut conn) = fixture();
        start(&mut conn);
        let plan = claim(&file, &mut conn, "a");
        complete(&mut conn, &plan, ONE);
        let task = claim(&file, &mut conn, "b");
        complete(&mut conn, &task, "delivered");
        let check = claim(&file, &mut conn, "a");
        assert!(complete(
            &mut conn,
            &check,
            &format!("!review @Reviewer\n{COMPLETE}")
        ));
        let review = claim(&file, &mut conn, "c");
        if override_review {
            assert!(completion::human_review(&conn, &check.run.id, "approved").unwrap());
            complete(&mut conn, &review, "CHANGES_REQUESTED: obsolete");
        } else {
            complete(&mut conn, &review, "APPROVED");
        }
        assert_eq!(acceptance(&file, &conn).status, "checking");
        let precheck = claim(&file, &mut conn, "a");
        complete(&mut conn, &precheck, PASS);
        assert_eq!(acceptance(&file, &conn).status, "pending");
    }
}

#[test]
fn precheck_retry_and_rework_replace_the_checked_run_without_promoting_partial_outputs() {
    let (file, mut c, first) = precheck_fixture();
    let s = claim(&file, &mut c, "a");
    queue_lifecycle::fail(&mut c, &s.run.id, "timeout").unwrap();
    let replacement = action(&mut c, &first, "retry", Some("check twice")).unwrap();
    assert!(workflow::acceptance::active(&c, &first).unwrap().is_none());
    let retry = claim(&file, &mut c, "a");
    assert_eq!(retry.run.id, replacement);
    assert!(retry.root_task.contains("check twice"));
    assert!(complete(
        &mut c,
        &retry,
        &format!("!review @Reviewer\n{PASS}")
    ));
    let review = claim(&file, &mut c, "c");
    complete(&mut c, &review, "CHANGES_REQUESTED: verify more");
    let decision = claim(&file, &mut c, "a");
    assert!(!workflow::precheck::marked(&c, &decision.run.id).unwrap());
    complete(
        &mut c,
        &decision,
        r#"!rework {"action":"rework","feedback":"verify the docs"}"#,
    );
    let next = claim(&file, &mut c, "a");
    assert!(workflow::precheck::marked(&c, &next.run.id).unwrap());
    assert!(next.prompt.contains("verify the docs"));
    assert!(complete(&mut c, &next, PASS));
    assert_eq!(acceptance(&file, &c).status, "checking");
    assert!(completion::human_review(&c, &next.run.id, "approved").unwrap());
    let report = acceptance(&file, &c);
    assert_eq!(report.run_id.as_deref(), Some(next.run.id.as_str()));
    assert_eq!(report.status, "pending");
    assert_eq!(report.report.runs, 0);
}

#[test]
fn precheck_rejects_mixed_operations_and_cancellation_never_advances_approval() {
    for op in ["invalid", "cancel", "reject", "skip"] {
        let (file, mut c, id) = precheck_fixture();
        if op == "cancel" {
            action(&mut c, &id, "cancel", None);
        } else {
            let check = claim(&file, &mut c, "a");
            if op == "skip" {
                queue_lifecycle::fail(&mut c, &id, "timeout").unwrap();
                action(&mut c, &id, "skip", None);
            } else if op == "reject" {
                assert!(complete(
                    &mut c,
                    &check,
                    &format!("!review @Reviewer\n{PASS}")
                ));
                assert!(completion::human_review(&c, &id, "rejected").unwrap());
            } else {
                complete(&mut c, &check, &format!("!delegate @Builder\n{PASS}"));
            }
        }
        assert_eq!(acceptance(&file, &c).status, "blocked", "{op}");
        assert!(claim_next_run(&mut c, "g").unwrap().is_none());
    }
}

#[test]
fn precheck_of_a_changed_report_is_retired_before_claim_or_during_completion() {
    for running in [true, false] {
        let (file, mut c, _) = precheck_fixture();
        let running = running.then(|| claim(&file, &mut c, "a"));
        c.execute(
            "UPDATE project_versions SET what='changed' WHERE id='v'",
            [],
        )
        .unwrap();
        if let Some(check) = running {
            complete(&mut c, &check, PASS);
        }
        assert!(claim_next_run(&mut c, "g").unwrap().is_none());
        assert_eq!(acceptance(&file, &c).status, "stale");
    }
}

#[test]
fn interrupted_work_can_be_retried_once_and_an_append_never_advances_the_partial_result() {
    let (file, mut conn) = fixture();
    start(&mut conn);
    let plan = claim(&file, &mut conn, "a");
    complete(&mut conn, &plan, ONE);
    let task = claim(&file, &mut conn, "b");
    drop(conn);
    let mut conn = db::open_db(file.path()).unwrap();
    queue_lifecycle::recover(&conn).unwrap();
    assert!(claim_next_run(&mut conn, "g").unwrap().is_none());
    let retry = action(&mut conn, &task.run.id, "retry", Some("extra-check")).unwrap();
    assert!(wave::marked(&conn, &retry).unwrap());
    let retried = claim(&file, &mut conn, "b");
    assert_eq!(retried.run.id, retry);
    assert!(retried.root_task.contains("extra-check"));
    action(&mut conn, &retry, "append", Some("additional-note"));
    complete(&mut conn, &retried, "partial-delivery");
    let followup = claim(&file, &mut conn, "b");
    assert!(wave::marked(&conn, &followup.run.id).unwrap());
    assert!(followup.root_task.contains("additional-note"));
    complete(&mut conn, &followup, "final-delivery");
    let check = claim(&file, &mut conn, "a");
    assert!(check.prompt.contains("final-delivery"));
    assert!(!check.prompt.contains("partial-delivery"));
}

#[test]
fn rework_replaces_the_assigned_step_and_only_its_approved_output_reaches_check() {
    let (file, mut conn) = fixture();
    start(&mut conn);
    let plan = claim(&file, &mut conn, "a");
    complete(&mut conn, &plan, ONE);
    let work = claim(&file, &mut conn, "b");
    assert!(complete(
        &mut conn,
        &work,
        "unsafe-initial-result\n!review @Reviewer"
    ));
    let review = claim(&file, &mut conn, "c");
    complete(&mut conn, &review, "CHANGES_REQUESTED: verify loading");
    let decision = claim(&file, &mut conn, "a");
    assert!(!wave::marked(&conn, &decision.run.id).unwrap());
    complete(
        &mut conn,
        &decision,
        r#"!rework {"action":"rework","feedback":"check the cache"}"#,
    );
    let retry = claim(&file, &mut conn, "b");
    assert!(wave::marked(&conn, &retry.run.id).unwrap());
    assert!(retry.root_task.contains("first-only"));
    assert!(retry.root_task.contains("check the cache"));
    assert!(complete(&mut conn, &retry, "approved-later-result"));
    let review = claim(&file, &mut conn, "c");
    complete(&mut conn, &review, "APPROVED");
    let check = claim(&file, &mut conn, "a");
    assert!(check.prompt.contains("approved-later-result"));
    assert!(!check.prompt.contains("unsafe-initial-result"));
}

#[test]
fn pause_allows_a_user_jump_and_resume_does_not_replay_an_inflight_delivery() {
    let (file, mut conn) = fixture();
    let wave_id = start(&mut conn);
    let plan = claim(&file, &mut conn, "a");
    complete(&mut conn, &plan, ONE);
    let work = claim(&file, &mut conn, "b");
    workflow::pause_wave(&conn, &wave_id).unwrap();
    let jump = dispatch::send(
        &mut conn,
        "g",
        "u",
        "ordinary-jump".into(),
        &["c".into()],
        None,
    )
    .unwrap()
    .result
    .run_ids
    .remove(0);
    action(&mut conn, &jump, "jump", None);
    assert!(claim_next_run(&mut conn, "g").unwrap().is_none());
    complete(&mut conn, &work, "completed-while-paused");
    let urgent = claim(&file, &mut conn, "c");
    assert_eq!(urgent.run.id, jump);
    complete(&mut conn, &urgent, "unrelated-ordinary-answer");
    assert!(claim_next_run(&mut conn, "g").unwrap().is_none());
    let group = db::get_group(&conn, "g").unwrap();
    let tx = conn.transaction().unwrap();
    let current = workflow::play_wave(&tx, &wave_id).unwrap();
    let resumed = wave::start(&tx, &group, "u", &current).unwrap();
    tx.commit().unwrap();
    let check = claim(&file, &mut conn, "a");
    assert_eq!(check.run.id, resumed);
    assert!(check.prompt.contains("completed-while-paused"));
    assert!(!check.prompt.contains("ordinary-jump"));
    assert!(!check.prompt.contains("unrelated-ordinary-answer"));
}

#[test]
fn editing_an_assignment_cannot_inject_quoted_conversation_or_keep_an_old_instruction() {
    let (file, mut conn) = fixture();
    start(&mut conn);
    let plan = claim(&file, &mut conn, "a");
    complete(&mut conn, &plan, ONE);
    let task = db::get_runs(&conn, "g")
        .unwrap()
        .into_iter()
        .find(|t| t.status == "queued")
        .unwrap();
    let quoted = plan.run.output_message_id.unwrap();
    let note = format!("[引用消息 {quoted}]\nnew-instruction");
    action(&mut conn, &task.id, "edit", Some(&note));
    let work = claim(&file, &mut conn, "b");
    assert!(work.root_task.contains("new-instruction"));
    assert!(!work.prompt.contains("first-only"));
    assert!(!work.prompt.contains("!wave-plan"));
    assert!(work.continued);
}

#[test]
fn review_sees_the_complete_plan_even_when_the_intro_is_long_or_the_request_was_edited() {
    let (file, mut conn) = fixture();
    start(&mut conn);
    let plan = claim(&file, &mut conn, "a");
    let text = format!("{}\n!review @Reviewer\n{PLAN}", "x".repeat(8300));
    assert!(complete(&mut conn, &plan, &text));
    let reviewer = claim(&file, &mut conn, "c");
    assert!(reviewer.root_task.contains("second-only"));
    queue_lifecycle::fail(&mut conn, &reviewer.run.id, "timeout").unwrap();
    action(&mut conn, &reviewer.run.id, "retry", Some("please verify"));
    let reviewer = claim(&file, &mut conn, "c");
    assert!(reviewer.root_task.contains("please verify"));
    assert!(reviewer.root_task.contains("second-only"));
}

#[test]
fn a_missing_or_self_reviewer_cannot_silently_release_the_wave() {
    for reviewer in ["Unknown", "Leader"] {
        let (file, mut conn) = fixture();
        start(&mut conn);
        let plan = claim(&file, &mut conn, "a");
        assert!(complete(
            &mut conn,
            &plan,
            &format!("!review @{reviewer}\n{ONE}")
        ));
        assert!(claim_next_run(&mut conn, "g").unwrap().is_none());
        assert!(completion::human_review(&conn, &plan.run.id, "approved").unwrap());
        claim(&file, &mut conn, "b");
    }
}

#[test]
fn empty_outputs_mixed_actions_and_human_rejections_never_reach_acceptance() {
    for output in [
        "",
        "!delegate @Reviewer",
        "!delivery {}",
        "body\n!review @Reviewer",
    ] {
        let (file, mut conn) = fixture();
        let id = start(&mut conn);
        let plan = claim(&file, &mut conn, "a");
        complete(&mut conn, &plan, ONE);
        let task = claim(&file, &mut conn, "b");
        if complete(&mut conn, &task, output) {
            assert!(completion::human_review(&conn, &task.run.id, "rejected").unwrap());
        }
        assert!(
            claim_next_run(&mut conn, "g").unwrap().is_none(),
            "{output}"
        );
        assert_eq!(workflow::get_wave(&conn, &id).unwrap().play_state, "paused");
    }
}
