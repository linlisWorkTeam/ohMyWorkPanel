mod changes;
mod delegation;
use super::{get_execution_context, try_claim_next};
use crate::db::{self, open_db};
use crate::goals::{
    scheduler_adapter::{advance, round_tests::fixture},
    service, GoalStatus,
};
use crate::groups::{completion, rules};
use rusqlite::{params, Connection};

fn claim(c: &mut Connection) -> String {
    try_claim_next(c, "g", &mut false, Some(true))
        .unwrap()
        .unwrap()
        .0
}

fn finish(c: &mut Connection, id: &str, text: &str) -> bool {
    c.execute(
        "UPDATE messages SET content=?2 WHERE parent_run_id=?1",
        params![id, text],
    )
    .unwrap();
    completion::finish(c, id).unwrap().unwrap().1
}

fn review(c: &Connection) {
    rules::save(
        c,
        Some("u-goal"),
        &rules::RuleConfig {
            group_id: "g".into(),
            announcement: "review rule".into(),
            review_rules: vec![rules::ReviewRule {
                mode: "keyword".into(),
                keyword: Some("实现需求".into()),
                reviewer_member_id: "reviewer".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn goal_requires_the_same_environment_and_review_before_human_acceptance() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    review(&c);
    c.execute(
        "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        VALUES('prior','g','owner','unrelated private text','completed',0)",
        [],
    )
    .unwrap();
    let id = advance(&state, &goal.id, Some("u-goal"))
        .unwrap()
        .in_flight_run_id
        .unwrap();
    assert!(try_claim_next(&mut c, "g", &mut false, Some(false))
        .unwrap()
        .is_none());
    assert_eq!(claim(&mut c), id);
    let context = get_execution_context(&state, &id).unwrap();
    assert!(context.prompt.contains("[GOAL:PAUSE]"));
    assert!(context.prompt.contains("review rule"));
    assert!(!context.prompt.contains("unrelated private text"));
    let reply = crate::message_content::apply_channel_delta("", "thinking", "[GOAL:FAILED]", false);
    let reply = crate::message_content::apply_channel_delta(
        &reply,
        "final",
        "[EVIDENCE] 测试通过\n[GOAL:MET]",
        false,
    );
    assert!(finish(&mut c, &id, &reply));
    let snapshot = || service::get_goal(file.path(), &goal.id).unwrap().unwrap();
    assert!(snapshot().rounds.is_empty());
    let child = claim(&mut c);
    let review = get_execution_context(&state, &child).unwrap();
    assert!(review.prompt.contains("测试通过"));
    assert!(!review.prompt.contains("unrelated private text"));
    assert!(!review.prompt.contains("[GOAL:FAILED]"));
    finish(&mut c, &child, "APPROVED");
    let g = snapshot();
    assert_eq!(g.status, GoalStatus::AwaitingAcceptance);
    assert_eq!(g.acceptance.unwrap().evidence, vec!["测试通过"]);
    assert_eq!(g.rounds.len(), 1);
    assert!(g.in_flight_run_id.is_none());
    assert!(!completion::human_review(&c, &id, "approved").unwrap());
}

#[test]
fn goal_rejects_chat_examples_thoughts_and_missing_evidence() {
    for output in [
        "已全部完成",
        "[GOAL:MET]",
        "[EVIDENCE] \n[GOAL:MET]",
        "> [EVIDENCE] 临时\n[GOAL:MET]",
        "~~~\n[EVIDENCE] 临时\n~~~\n[GOAL:MET]",
        "[GOAL:PAUSE]",
        "[GOAL:FAILED]",
        "[GOAL:MET]\n[GOAL:PROGRESS]",
        "",
    ] {
        let (file, state, goal) = fixture();
        let mut c = open_db(file.path()).unwrap();
        advance(&state, &goal.id, Some("u-goal")).unwrap();
        let id = claim(&mut c);
        let reply = crate::message_content::apply_channel_delta(
            "",
            "thinking",
            "[EVIDENCE] 模型思考\n[GOAL:MET]",
            false,
        );
        let reply = crate::message_content::apply_channel_delta(&reply, "final", output, false);
        assert!(!finish(&mut c, &id, &reply));
        let g = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
        assert_eq!(g.status, GoalStatus::Paused, "{output}");
        assert!(g.pause_reason.is_some());
        assert!(g.acceptance.is_none());
        assert_eq!(g.rounds.len(), 1);
    }
}

#[test]
fn goal_stops_after_error_cancellation_or_conflict_and_cannot_use_generic_retry() {
    for stale in ["failed", "cancelled", "conflict", "revoked"] {
        let (file, state, goal) = fixture();
        let mut c = open_db(file.path()).unwrap();
        let id = advance(&state, &goal.id, Some("u-goal"))
            .unwrap()
            .in_flight_run_id
            .unwrap();
        match stale {
            "failed" => {
                claim(&mut c);
                crate::groups::queue_lifecycle::fail(&mut c, &id, "failure").unwrap();
            }
            "cancelled" => {
                db::cancel_run(&c, &id).unwrap();
            }
            "conflict" => {
                rules::save(
                    &c,
                    Some("u-goal"),
                    &rules::RuleConfig {
                        group_id: "g".into(),
                        conflict_keywords: vec!["实现需求".into()],
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(try_claim_next(&mut c, "g", &mut false, Some(true))
                    .unwrap()
                    .is_none());
            }
            _ => {
                c.execute("UPDATE members SET is_active=0 WHERE id='owner'", [])
                    .unwrap();
                assert!(try_claim_next(&mut c, "g", &mut false, Some(true))
                    .unwrap()
                    .is_none());
            }
        }
        let g = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
        assert_eq!(g.status, GoalStatus::Paused, "{stale}");
        assert!(g.pause_reason.is_some());
        assert!(crate::groups::queue::snapshot(&c, "g")
            .unwrap()
            .pending
            .is_empty());
        assert!(db::retry_run(&c, &id).is_err());
    }
}

#[test]
fn goal_cannot_be_reassigned_or_overwritten_by_stale_review() {
    use crate::groups::{
        queue::{snapshot, QueueAction},
        queue_access,
    };
    for decision in ["approved", "rejected"] {
        let (file, state, goal) = fixture();
        let mut c = open_db(file.path()).unwrap();
        review(&c);
        let id = advance(&state, &goal.id, Some("u-goal"))
            .unwrap()
            .in_flight_run_id
            .unwrap();
        assert_eq!(snapshot(&c, "g").unwrap().goal_run_ids, vec![id.clone()]);
        for action in ["edit", "retry", "append", "resume", "pause"] {
            let change = QueueAction {
                group_id: "g".into(),
                run_id: Some(id.clone()),
                action: action.into(),
                instruction: Some("ignored".into()),
                ..Default::default()
            };
            assert!(queue_access::act(&mut c, Some("u-goal"), &change).is_err());
        }
        assert_eq!(claim(&mut c), id);
        assert!(finish(&mut c, &id, "[EVIDENCE] 结果\n[GOAL:MET]"));
        let reviewer = claim(&mut c);
        let visible = snapshot(&c, "g").unwrap().goal_run_ids;
        assert!(visible.contains(&id) && visible.contains(&reviewer));
        assert!(queue_access::human_review(&mut c, "u-goal", &id, decision).unwrap());
        assert!(completion::finish(&mut c, &reviewer).unwrap().is_none());
        let g = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
        if decision == "approved" {
            assert_eq!(g.status, GoalStatus::AwaitingAcceptance);
            assert_eq!(g.rounds.len(), 1);
        } else {
            assert_eq!(g.status, GoalStatus::Paused);
            assert!(g.rounds.is_empty());
        }
        assert!(snapshot(&c, "g").unwrap().pending.is_empty());
    }
}

#[test]
fn goal_pause_signals_worker_and_retires_pending_review_before_resume() {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    for reviewing in [false, true] {
        let (file, state, goal) = fixture();
        let mut c = open_db(file.path()).unwrap();
        let owner = Some("u-goal");
        if reviewing {
            review(&c);
        }
        advance(&state, &goal.id, owner).unwrap();
        let original = claim(&mut c);
        let worker = if reviewing {
            assert!(finish(&mut c, &original, "[EVIDENCE] stale\n[GOAL:MET]"));
            claim(&mut c)
        } else {
            original.clone()
        };
        let token = Arc::new(AtomicBool::new(false));
        state
            .cancellations
            .lock()
            .unwrap()
            .insert(worker.clone(), token.clone());
        let paused = service::apply(file.path(), &goal.id, owner, service::Action::Pause).unwrap();
        crate::goals::scheduler_adapter::refresh(&state, &paused);
        assert!(token.load(Ordering::SeqCst));
        service::apply(file.path(), &goal.id, owner, service::Action::Start).unwrap();
        let next = advance(&state, &goal.id, owner)
            .unwrap()
            .in_flight_run_id
            .unwrap();
        assert!(completion::finish(&mut c, &worker).unwrap().is_none());
        assert!(!completion::human_review(&c, &original, "approved").unwrap());
        let g = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
        assert_eq!(g.in_flight_run_id.as_deref(), Some(next.as_str()));
        assert!(g.rounds.is_empty());
        assert_eq!(claim(&mut c), next);
    }
}

#[test]
fn replaced_manager_cannot_submit_a_result_after_being_restored() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    advance(&state, &goal.id, Some("u-goal")).unwrap();
    let id = claim(&mut c);
    crate::workflow::approval::manager_changed(&c, "g").unwrap();
    assert!(get_execution_context(&state, &id).is_err());
    assert!(completion::finish(&mut c, &id).unwrap().is_none());
    let g = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
    assert_eq!(g.status, GoalStatus::Paused);
    assert!(g.rounds.is_empty());
    assert!(g.in_flight_run_id.is_none());
}

#[test]
fn adapter_usage_and_prior_progress_belong_only_to_the_bound_goal() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    advance(&state, &goal.id, Some("u-goal")).unwrap();
    let first = claim(&mut c);
    let context = get_execution_context(&state, &first).unwrap();
    crate::groups::delivery::record(
        &c,
        &context.run,
        &crate::adapters::evidence::Evidence {
            tokens: Some(42),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!finish(
        &mut c,
        &first,
        "verified milestone\n[GOAL:PROGRESS]"
    ));
    let g = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
    assert_eq!(g.status, GoalStatus::Active);
    assert!(g.in_flight_run_id.is_none());
    assert_eq!(g.total_tokens(), 42);
    advance(&state, &goal.id, Some("u-goal")).unwrap();
    let second = claim(&mut c);
    let ctx = get_execution_context(&state, &second).unwrap();
    assert!(ctx.prompt.contains("verified milestone"));
    assert!(ctx.prompt.contains("[ROUND] 第 2 轮"));
}

#[test]
fn damaged_goal_records_never_block_other_tasks_or_replay_after_restart() {
    for restart in [false, true] {
        let (file, state, goal) = fixture();
        let mut c = open_db(file.path()).unwrap();
        let id = advance(&state, &goal.id, Some("u-goal"))
            .unwrap()
            .in_flight_run_id
            .unwrap();
        c.execute("UPDATE run_events SET payload='incomplete record' WHERE run_id=?1 AND kind='goal_round'",[&id]).unwrap();
        c.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
               VALUES('next','g','owner','normal','completed',1)",
            [],
        )
        .unwrap();
        let other = db::create_task_run(&c, "g", "next", "admin", None, 0).unwrap();
        db::insert_run_event(&c, &other, "user_dispatch", "{}").unwrap();
        if restart {
            service::recover_on_startup(file.path()).unwrap();
        }
        assert_eq!(claim(&mut c), other);
        let g = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
        assert_eq!(g.status, GoalStatus::Paused);
        assert!(g.in_flight_run_id.is_none());
        assert_eq!(
            c.query_row("SELECT status FROM task_runs WHERE id=?1", [id], |r| r
                .get::<_, String>(
                0
            ))
            .unwrap(),
            "cancelled"
        );
    }
}

#[test]
fn chatbot_manager_cannot_claim_or_publish_legacy_goal_work() {
    for running in [false, true] {
        let (file, state, goal) = fixture();
        let mut c = open_db(file.path()).unwrap();
        let id = advance(&state, &goal.id, Some("u-goal"))
            .unwrap()
            .in_flight_run_id
            .unwrap();
        if running {
            assert_eq!(claim(&mut c), id);
        }
        c.execute("UPDATE members SET kind='chatbot' WHERE id='admin'", [])
            .unwrap();
        if running {
            c.execute(
                "UPDATE messages SET content=?2 WHERE parent_run_id=?1",
                params![id, "[EVIDENCE] invalid manager\n[GOAL:MET]"],
            )
            .unwrap();
            assert!(completion::finish(&mut c, &id).unwrap().is_none());
        } else {
            assert!(try_claim_next(&mut c, "g", &mut false, Some(true))
                .unwrap()
                .is_none());
        }
        let saved = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
        assert_eq!(saved.status, GoalStatus::Paused);
        assert!(
            saved.rounds.is_empty()
                && saved.acceptance.is_none()
                && saved.in_flight_run_id.is_none()
        );
    }
}
