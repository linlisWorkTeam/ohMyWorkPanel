use super::*;
use crate::groups::{queue, queue_lifecycle};

const OWNER: Option<&str> = Some("u-goal");

fn plan(member: &str, action: &str, priority: &str) -> String {
    let task = serde_json::json!({"plan":"核对阶段结果","priority":priority,"action":action,"memberId":member,"instruction":"执行检查 · 仅供受托成员"});
    format!("!goal-plan {task}\n[GOAL:DELEGATE]")
}

fn ordinary(c: &Connection) -> String {
    let root = db::id();
    c.execute(
        "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        VALUES(?1,'g','owner','normal','completed',1)",
        [&root],
    )
    .unwrap();
    let id = db::create_task_run(c, "g", &root, "admin", None, 0).unwrap();
    db::insert_run_event(c, &id, "user_dispatch", "{}").unwrap();
    id
}

#[test]
fn guide_routes_two_developers_and_two_verifiers_by_exact_id() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    let workers = ["dev-2", "dev", "verify-2", "verify"];
    for id in workers {
        c.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
             VALUES(?1,'g','agent',?1,'c','',1,4)",
            [id],
        )
        .unwrap();
    }
    advance(&state, &goal.id, OWNER).unwrap();
    let mut last = None;
    for id in workers {
        let admin = claim(&mut c);
        let guide = get_execution_context(&state, &admin).unwrap();
        assert_eq!(guide.agent.id, "admin");
        if let Some(ref evidence) = last {
            assert!(guide.prompt.contains(evidence));
        }
        finish(&mut c, &admin, &plan(id, "assign", "high"));
        let run = claim(&mut c);
        let worker = get_execution_context(&state, &run).unwrap();
        assert_eq!(worker.agent.id, id);
        let evidence = format!("报告 {id} 完成");
        finish(&mut c, &run, &evidence);
        last = Some(evidence);
    }
    let admin = claim(&mut c);
    finish(&mut c, &admin, "[EVIDENCE] 两份验收报告已返回\n[GOAL:MET]");
    let saved = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
    assert_eq!(saved.status, GoalStatus::AwaitingAcceptance);
    assert_eq!(saved.work.unwrap().history.len(), 4);
}

#[cfg(not(target_os = "linux"))]
#[test]
fn web_goal_checks_the_worker_before_creating_a_cli_run() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    c.execute_batch(
        "INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
         VALUES('reviewer','dsh','ready',1);",
    )
    .unwrap();
    advance(&state, &goal.id, OWNER).unwrap();
    let admin = claim(&mut c);
    finish(&mut c, &admin, &plan("reviewer", "assign", "high"));
    let saved = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
    assert_eq!(saved.status, GoalStatus::Paused);
    assert!(saved.pause_reason.unwrap().contains("Linux Runner"));
    assert!(saved.in_flight_run_id.is_none());
    assert!(queue::snapshot(&c, "g").unwrap().waiting.is_empty());
}

#[test]
fn delegated_results_return_to_the_admin_and_never_complete_a_goal() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    let read = || service::get_goal(file.path(), &goal.id).unwrap().unwrap();
    advance(&state, &goal.id, OWNER).unwrap();
    let admin = claim(&mut c);
    let other = ordinary(&c);
    finish(&mut c, &admin, &plan("reviewer", "assign", "high"));
    let step = read().in_flight_run_id.expect("worker queued");
    assert_ne!(step, admin);
    let scene = serde_json::to_value(db::group_state(&c, "g").unwrap()).unwrap();
    assert_eq!(
        scene["delegations"],
        serde_json::json!([{"runId":step,"fromMemberId":"admin","kind":"goal"}])
    );
    let waiting = queue::snapshot(&c, "g").unwrap().waiting;
    assert_eq!(waiting[0].run_id, step);
    assert_eq!(
        serde_json::to_value(&waiting[0]).unwrap()["goalPriority"],
        "high"
    );
    assert_eq!(claim(&mut c), step);
    let worker = get_execution_context(&state, &step).unwrap();
    assert_eq!(worker.agent.id, "reviewer");
    assert!(worker.root_task.contains("执行检查"));
    assert!(!worker.root_task.contains("!goal-plan"));
    assert!(!finish(&mut c, &step, "检查完成"));
    let admin = read().in_flight_run_id.unwrap();
    assert_eq!(claim(&mut c), admin);
    let context = get_execution_context(&state, &admin).unwrap();
    assert_eq!(context.agent.id, "admin");
    assert!(context.prompt.contains("检查完成"));
    assert!(read().rounds.is_empty());
    finish(&mut c, &admin, "[EVIDENCE] 检查通过\n[GOAL:MET]");
    let g = read();
    assert_eq!(g.status, GoalStatus::AwaitingAcceptance);
    assert_eq!(g.rounds.len(), 1);
    assert!(g.in_flight_run_id.is_none());
    assert_eq!(claim(&mut c), other);
}

#[test]
fn low_priority_defers_the_worker_and_user_jump_can_override_it() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    let normal = ordinary(&c);
    advance(&state, &goal.id, OWNER).unwrap();
    assert_eq!(claim(&mut c), normal);
    finish(&mut c, &normal, "normal");
    let admin = claim(&mut c);
    finish(&mut c, &admin, &plan("reviewer", "assign", "low"));
    let step = service::get_goal(file.path(), &goal.id)
        .unwrap()
        .unwrap()
        .in_flight_run_id
        .unwrap();
    let other = ordinary(&c);
    assert_eq!(queue::next(&c, "g").unwrap().unwrap().0, other);
    crate::groups::queue_access::act(
        &mut c,
        OWNER,
        &queue::QueueAction {
            action: "jump".into(),
            group_id: "g".into(),
            run_id: Some(step.clone()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(claim(&mut c), step);
}

#[test]
fn no_goal_control_is_visible_in_partial_events_or_thinking() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    advance(&state, &goal.id, OWNER).unwrap();
    let id = claim(&mut c);
    let run = get_execution_context(&state, &id).unwrap().run;
    let msg = run.output_message_id.as_deref().unwrap();
    let channel = |kind: &str| db::get_message_channel_text(&c, "g", msg, kind).unwrap();
    crate::scheduler::append_delta(&state, &run, "thinking", "private reasoning", false).unwrap();
    crate::scheduler::append_delta(&state, &run, "final", "!goal-pl", false).unwrap();
    assert!(channel("thinking").is_empty());
    assert!(!channel("final").contains("!goal-pl"));
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM run_events WHERE run_id=?1 AND kind='delta' AND payload<>'{}'",
            [&id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    let full = plan("reviewer", "assign", "normal");
    crate::scheduler::append_delta(&state, &run, "final", &full, true).unwrap();
    completion::finish(&mut c, &id).unwrap();
    let out = db::get_message_channel_text(&c, "g", msg, "final").unwrap();
    assert!(out.contains("核对阶段结果"));
    assert!(!out.contains("!goal-plan"));
}

fn delegate(
    c: &mut Connection,
    state: &crate::scheduler::SchedulerState,
    goal: &crate::goals::Goal,
) -> String {
    advance(state, &goal.id, OWNER).unwrap();
    let admin = claim(c);
    finish(c, &admin, &plan("reviewer", "assign", "high"));
    service::get_goal(&state.db_path, &goal.id)
        .unwrap()
        .unwrap()
        .in_flight_run_id
        .unwrap()
}

#[test]
fn failed_execution_requires_explicit_retry_or_reassignment_and_never_leaks_diagnostics() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    c.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
        VALUES('other','g','agent','Other','c','',1,4)",[]).unwrap();
    let read = || service::get_goal(file.path(), &goal.id).unwrap().unwrap();
    let mut worker = delegate(&mut c, &state, &goal);
    for (action, member) in [("retry", "reviewer"), ("reassign", "other")] {
        assert_eq!(claim(&mut c), worker);
        queue_lifecycle::fail(&mut c, &worker, "HTTP 401: fake-secret-must-not-leak").unwrap();
        assert!(queue::snapshot(&c, "g").unwrap().pending.is_empty());
        assert!(db::retry_run(&c, &worker).is_err());
        let current = read();
        let step = crate::goals::work::current(&current).unwrap();
        assert_eq!(step.status, "failed");
        let admin = claim(&mut c);
        let context = get_execution_context(&state, &admin).unwrap();
        assert_eq!(context.agent.id, "admin");
        assert!(context.prompt.contains("权限"));
        assert!(!context.prompt.contains("fake-secret"));
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM run_events WHERE payload LIKE '%fake-secret%'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        finish(&mut c, &admin, &plan(member, action, "high"));
        let next = read().in_flight_run_id.unwrap();
        assert_ne!(worker, next);
        assert_eq!(queue::next(&c, "g").unwrap().unwrap().1, member);
        worker = next;
    }
    assert_eq!(claim(&mut c), worker);
    finish(&mut c, &worker, "[EVIDENCE] 收据\n[GOAL:MET]");
    assert_eq!(read().status, GoalStatus::Active);
    let output = c
        .query_row(
            "SELECT output_message_id FROM task_runs WHERE id=?1",
            [&worker],
            |r| r.get::<_, String>(0),
        )
        .unwrap();
    let public = db::get_message_channel_text(&c, "g", &output, "final").unwrap();
    assert!(public.contains("收据"));
    assert!(!public.contains("终验"));
    let admin = claim(&mut c);
    assert!(get_execution_context(&state, &admin)
        .unwrap()
        .prompt
        .contains("收据"));
    finish(&mut c, &admin, "[GOAL:PAUSE]");
    assert_eq!(read().status, GoalStatus::Paused);
}

#[test]
fn worker_instructions_are_private_but_still_drive_conflict_and_review_rules() {
    for conflict in [true, false] {
        let (file, state, goal) = fixture();
        let mut c = open_db(file.path()).unwrap();
        let worker = delegate(&mut c, &state, &goal);
        let snapshot = queue::snapshot(&c, "g").unwrap();
        assert!(!snapshot.waiting[0].instruction.contains("执行检查"));
        let content=c.query_row("SELECT m.content FROM messages m JOIN task_runs t ON t.root_message_id=m.id WHERE t.id=?1",[&worker],|r|r.get::<_,String>(0)).unwrap();
        assert!(!content.contains("执行检查"));
        let mut rules = rules::RuleConfig {
            group_id: "g".into(),
            ..Default::default()
        };
        if conflict {
            rules.conflict_keywords.push("执行检查".into());
        } else {
            rules.review_rules.push(rules::ReviewRule {
                mode: "keyword".into(),
                keyword: Some("执行检查".into()),
                reviewer_member_id: "admin".into(),
                ..Default::default()
            });
        }
        rules::save(&c, OWNER, &rules).unwrap();
        if !conflict {
            assert_eq!(claim(&mut c), worker);
            assert!(finish(&mut c, &worker, "unapproved output"));
            assert_eq!(
                service::get_goal(file.path(), &goal.id)
                    .unwrap()
                    .unwrap()
                    .in_flight_run_id
                    .as_ref(),
                Some(&worker)
            );
            assert!(completion::human_review(&c, &worker, "rejected").unwrap());
        }
        let admin = claim(&mut c);
        let ctx = get_execution_context(&state, &admin).unwrap();
        assert_eq!(ctx.agent.id, "admin");
        assert!(!ctx.prompt.contains("unapproved output"));
        let g = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
        assert_eq!(crate::goals::work::current(&g).unwrap().status, "failed");
        assert!(queue::snapshot(&c, "g").unwrap().pending.is_empty());
        assert_eq!(
            c.query_row(
                "SELECT COUNT(*) FROM run_events WHERE run_id=?1 AND payload LIKE '%仅供受托成员%'",
                [worker],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }
}

#[test]
fn per_round_approval_cannot_be_bypassed_by_further_delegation_or_replayed_after_restart() {
    use crate::goals::CreateGoalInput;
    use crate::workflow::versions;
    let (file, state, original) = fixture();
    let mut c = open_db(file.path()).unwrap();
    service::apply(file.path(), &original.id, OWNER, service::Action::Abort).unwrap();
    versions::ensure_initial(&c, "g").unwrap();
    let version = versions::current(&c, "g").unwrap().unwrap();
    let g = service::create_as_manager(
        file.path(),
        CreateGoalInput {
            group_id: "g".into(),
            objective: "待审需求".into(),
            version_id: Some(version.clone()),
            budget: None,
            require_approval_each_round: true,
            auto_advance: false,
        },
        "u-goal",
    )
    .unwrap();
    let act = |action| service::apply(file.path(), &g.id, OWNER, action).unwrap();
    act(service::Action::Start);
    let first = delegate(&mut c, &state, &g);
    assert_eq!(claim(&mut c), first);
    finish(&mut c, &first, "结果一");
    let admin = claim(&mut c);
    finish(&mut c, &admin, &plan("reviewer", "assign", "normal"));
    assert_eq!(
        service::get_goal(file.path(), &g.id)
            .unwrap()
            .unwrap()
            .status,
        GoalStatus::AwaitingApproval
    );
    assert!(queue::next(&c, "g").unwrap().is_none());
    assert!(advance(&state, &g.id, OWNER).is_err());
    act(service::Action::Approve);
    let second = advance(&state, &g.id, OWNER)
        .unwrap()
        .in_flight_run_id
        .unwrap();
    assert_eq!(queue::next(&c, "g").unwrap().unwrap().1, "reviewer");
    for run in [&first, &admin, &second] {
        assert_eq!(
            crate::groups::conversation::version(&c, "g", run)
                .unwrap()
                .as_ref(),
            Some(&version)
        );
    }
    service::recover_on_startup(file.path()).unwrap();
    let resumed = act(service::Action::Start);
    assert_eq!(
        crate::goals::work::current(&resumed).unwrap().status,
        "cancelled"
    );
    advance(&state, &g.id, OWNER).unwrap();
    let current = claim(&mut c);
    assert_ne!(current, second);
    assert_eq!(
        get_execution_context(&state, &current).unwrap().agent.id,
        "admin"
    );
}

#[test]
fn removed_worker_never_runs_and_a_changed_manager_never_inherits_an_old_receipt() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    let worker = delegate(&mut c, &state, &goal);
    c.execute("UPDATE members SET is_active=0 WHERE id='reviewer'", [])
        .unwrap();
    let admin = claim(&mut c);
    assert_ne!(admin, worker);
    assert_eq!(
        get_execution_context(&state, &admin).unwrap().agent.id,
        "admin"
    );
    crate::workflow::approval::manager_changed(&c, "g").unwrap();
    assert!(completion::finish(&mut c, &admin).unwrap().is_none());
    let g = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
    assert_eq!(g.status, GoalStatus::Paused);
    assert!(g.in_flight_run_id.is_none());
    assert!(queue::next(&c, "g").unwrap().is_none());
}

#[test]
fn hidden_or_system_locked_members_never_appear_in_the_assignment_roster() {
    for change in [
        "UPDATE members SET roster_hidden=1 WHERE id='reviewer'",
        "INSERT INTO agent_profiles(member_id,adapter,runtime_status,system_locked,updated_at)
         VALUES('reviewer','mock','ready',1,1)",
    ] {
        let (file, state, goal) = fixture();
        let mut c = open_db(file.path()).unwrap();
        c.execute(change, []).unwrap();
        let prompt = crate::goals::driver::administrator_prompt(&c, &goal).unwrap();
        assert!(!prompt.contains("Reviewer"));
        advance(&state, &goal.id, OWNER).unwrap();
        let admin = claim(&mut c);
        finish(&mut c, &admin, &plan("reviewer", "assign", "high"));
        let current = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
        assert_eq!(current.status, GoalStatus::Paused);
        assert!(current.in_flight_run_id.is_none());
        assert!(queue::next(&c, "g").unwrap().is_none());
    }
}

#[test]
fn corrupt_goal_priority_cannot_block_unrelated_work_or_reorder_the_queue() {
    let (file, state, goal) = fixture();
    let mut c = open_db(file.path()).unwrap();
    let worker = delegate(&mut c, &state, &goal);
    c.execute(
        "UPDATE run_events SET payload=json_set(payload,'$.priority',7)
            WHERE kind='goal_round' AND run_id=?1",
        [&worker],
    )
    .unwrap();
    let next = ordinary(&c);
    let visible = queue::snapshot(&c, "g").unwrap();
    assert!(visible
        .waiting
        .iter()
        .find(|item| item.run_id == worker)
        .unwrap()
        .goal_priority
        .is_none());
    assert_eq!(claim(&mut c), next);
    let current = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
    assert!(current.in_flight_run_id.is_none());
    assert_eq!(current.status, GoalStatus::Paused);
}

#[test]
fn offline_after_claim_keeps_goal_result_and_blocks_only_new_assignments() {
    for id in ["admin", "reviewer"] {
        let (file, state, goal) = fixture();
        let mut c = open_db(file.path()).unwrap();
        c.execute_batch("INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES ('admin','mock','ready',1),('reviewer','mock','ready',1);").unwrap();
        advance(&state, &goal.id, OWNER).unwrap();
        let a = claim(&mut c);
        finish(&mut c, &a, &plan("reviewer", "assign", "high"));
        let w = claim(&mut c);
        c.execute(
            "UPDATE agent_profiles SET runtime_status='unavailable' WHERE member_id=?1",
            [id],
        )
        .unwrap();
        finish(&mut c, &w, "已完成检查");
        let saved = service::get_goal(file.path(), &goal.id).unwrap().unwrap();
        let work = saved.work.unwrap();
        let last = work.history.last().unwrap();
        assert_eq!(last.status, "completed");
        assert!(last.summary.as_deref().unwrap().contains("已完成检查"));
        if id == "admin" {
            assert_eq!(saved.status, GoalStatus::Paused);
            assert!(saved.in_flight_run_id.is_none());
            assert_eq!(db::get_runs(&c, "g").unwrap().len(), 2);
        } else {
            assert_eq!(saved.in_flight_run_id.unwrap(), claim(&mut c));
        }
    }
}
