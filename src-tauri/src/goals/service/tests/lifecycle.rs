use super::*;

fn input() -> CreateGoalInput {
    serde_json::from_str(r#"{"groupId":"grp-1","objective":"实现需求"}"#).unwrap()
}

fn proposal(path: &Path, g: &Goal) -> AcceptanceInput {
    store::write(path, |c| {
        finish_round(
            c,
            g,
            RoundVerdict::GoalMet,
            "验收摘要",
            19,
            vec!["测试通过".into()],
            None,
        )?;
        let saved = snapshot(c, &g.id)?;
        assert_eq!(saved.status, GoalStatus::AwaitingAcceptance);
        let receipt = saved.acceptance.unwrap();
        assert_eq!(receipt.evidence, vec!["测试通过"]);
        assert_eq!(receipt.round_index, g.rounds.len() as u32);
        Ok(AcceptanceInput {
            goal_id: g.id.clone(),
            decision_id: receipt.decision_id,
            decision: "accept".into(),
        })
    })
    .unwrap()
}

#[test]
fn evidence_requires_one_fresh_human_acceptance_after_every_return() {
    let file = db_with_agents(Some("m-agent"));
    let path = file.path();
    let mut request = input();
    request.require_approval_each_round = true;
    let g = create_from_input(path, request).unwrap();
    let second = create_from_input(path, input()).unwrap();
    let run = start_goal(path, &g.id).unwrap();
    let first = proposal(path, &run);
    assert!(approve_goal(path, &g.id).is_err());
    assert!(start_goal(path, &second.id).is_err());
    assert!(apply(path, &g.id, Some("missing"), Action::Decide(first.clone())).is_err());
    assert!(apply(path, &second.id, None, Action::Decide(first.clone())).is_err());
    recover_on_startup(path).unwrap();
    let returned = decide_acceptance(
        path,
        &AcceptanceInput {
            decision: "return".into(),
            ..first.clone()
        },
    )
    .unwrap();
    assert_eq!(returned.status, GoalStatus::Paused);
    assert_eq!(
        returned.acceptance.as_ref().unwrap().decision_id,
        first.decision_id
    );
    let resumed = start_goal(path, &g.id).unwrap();
    assert!(resumed.acceptance.is_none());
    assert_eq!(resumed.rounds[0].evidence, vec!["测试通过"]);
    let next = proposal(path, &resumed);
    assert_ne!(next.decision_id, first.decision_id);
    assert!(decide_acceptance(path, &first).is_err());
    let final_goal = decide_acceptance(path, &next).unwrap();
    assert_eq!(final_goal.status, GoalStatus::Completed);
    assert_eq!(final_goal.stop_reason, Some(StopReason::GoalMet));
    assert_eq!(final_goal.acceptance.as_ref().unwrap().round_index, 1);
    assert_eq!(get_goal(path, &g.id).unwrap().unwrap(), final_goal);
    assert!(decide_acceptance(path, &next).is_err());
    assert!(set_auto_advance(path, &g.id, true).is_err());
    assert!(start_goal(path, &second.id).is_ok());
    let conn = open_db(path).unwrap();
    for receipt in [first, next] {
        assert!(
            db::get_setting_str(&conn, &format!("goal.decision.{}", receipt.decision_id))
                .unwrap()
                .is_some()
        );
    }
}

#[test]
fn concurrent_starts_have_one_winner_and_independent_groups_do_not_conflict() {
    use std::sync::Barrier;
    let file = db();
    let path = file.path();
    let goals = [
        create_from_input(path, input()).unwrap(),
        create_from_input(path, input()).unwrap(),
    ];
    let barrier = Barrier::new(2);
    let started = std::thread::scope(|scope| {
        let tasks = goals
            .iter()
            .map(|g| {
                scope.spawn(|| {
                    barrier.wait();
                    start_goal(path, &g.id)
                })
            })
            .collect::<Vec<_>>();
        tasks
            .into_iter()
            .filter_map(|h| h.join().unwrap().ok())
            .collect::<Vec<_>>()
    });
    assert_eq!(started.len(), 1);
    assert_eq!(
        list_goals(path, "grp-1")
            .unwrap()
            .iter()
            .filter(|g| g.status == GoalStatus::Active)
            .count(),
        1
    );
    let conn = open_db(path).unwrap();
    conn.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES ('grp-2','第二群','/tmp','u2',2)").unwrap();
    let second = create_from_input(
        path,
        CreateGoalInput {
            group_id: "grp-2".into(),
            ..input()
        },
    )
    .unwrap();
    start_goal(path, &second.id).unwrap();
    pause_goal(path, &started[0].id).unwrap();
    start_goal(
        path,
        &goals.iter().find(|g| g.id != started[0].id).unwrap().id,
    )
    .unwrap();
}

#[test]
fn original_activation_is_invalid_after_restart_pause_resume_or_abort() {
    let file = db_with_agents(Some("m-agent"));
    let path = file.path();
    let goal = create_from_input(
        path,
        CreateGoalInput {
            auto_advance: true,
            ..input()
        },
    )
    .unwrap();
    let started = start_goal(path, &goal.id).unwrap();
    let (old, _) = record_round(path, &goal.id, RoundVerdict::Progress, 1).unwrap();
    let late = |g: &Goal| {
        store::write(path, |c| {
            finish_round(
                c,
                g,
                RoundVerdict::GoalMet,
                "late",
                1,
                vec!["late".into()],
                None,
            )
        })
    };
    assert!(late(&started).is_err());
    recover_on_startup(path).unwrap();
    recover_on_startup(path).unwrap();
    let paused = get_goal(path, &goal.id).unwrap().unwrap();
    assert_eq!(paused.status, GoalStatus::Paused);
    assert!(paused.auto_advance && paused.pause_reason.unwrap().contains("重新启动"));
    assert_eq!(paused.rounds, old.rounds);
    let resumed = start_goal(path, &goal.id).unwrap();
    assert!(late(&old).is_err());
    pause_goal(path, &goal.id).unwrap();
    let next = start_goal(path, &goal.id).unwrap();
    assert!(late(&resumed).is_err());
    abort_goal(path, &goal.id).unwrap();
    assert!(late(&next).is_err());
    assert_eq!(get_goal(path, &goal.id).unwrap().unwrap().rounds.len(), 1);
}

#[test]
fn archived_history_interruption_can_retire_a_legacy_round_without_advancing_or_replaying_it() {
    let file = db_with_agents(Some("m-agent"));
    let path = file.path();
    let c = open_db(path).unwrap();
    let id = create_from_input(path, input()).unwrap().id;
    let goal = start_goal(path, &id).unwrap();
    c.execute("UPDATE groups SET archived=1 WHERE id='grp-1'", [])
        .unwrap();
    assert!(pause_goal(path, &id).is_err());
    assert!(abort_goal(path, &id).is_err());
    assert!(store::write(path, |c| finish_round(
        c,
        &goal,
        RoundVerdict::Progress,
        "late",
        1,
        vec![],
        None
    ))
    .is_err());
    store::write(path, |c| pause_invalid(c, &goal, "interrupted")).unwrap();
    recover_on_startup(path).unwrap();
    let stopped = get_goal(path, &id).unwrap().unwrap();
    assert_eq!(stopped.status, GoalStatus::Paused);
    assert!(stopped.rounds.is_empty());
    assert_eq!(stopped.pause_reason.as_deref(), Some("interrupted"));
    assert!(start_goal(path, &id).is_err());
}

#[test]
fn archived_history_preserves_goals_and_allows_decisions_only_after_restore() {
    let file = db_with_agents(Some("m-agent"));
    let path = file.path();
    let c = open_db(path).unwrap();
    let id = create_from_input(path, input()).unwrap().id;
    let live = start_goal(path, &id).unwrap();
    let decision = proposal(path, &live);
    let saved = get_goal(path, &id).unwrap().unwrap();
    c.execute("UPDATE groups SET archived=1 WHERE id='grp-1'", [])
        .unwrap();
    assert!(!can_manage(path, "seed-user-root", "grp-1").unwrap());
    for action in [
        Action::Abort,
        Action::Pause,
        Action::Start,
        Action::Approve,
        Action::Auto(false),
        Action::Decide(decision.clone()),
        Action::Decide(AcceptanceInput {
            decision: "return".into(),
            ..decision.clone()
        }),
    ] {
        assert!(apply(path, &id, None, action).is_err());
    }
    assert!(create_from_input(path, input()).is_err());
    recover_on_startup(path).unwrap();
    assert_eq!(get_goal(path, &id).unwrap(), Some(saved.clone()));
    assert_eq!(list_goals(path, "grp-1").unwrap(), [saved]);
    c.execute("UPDATE groups SET archived=0 WHERE id='grp-1'", [])
        .unwrap();
    assert_eq!(
        decide_acceptance(path, &decision).unwrap().status,
        GoalStatus::Completed
    );
}

#[test]
fn active_project_only_and_legacy_histories_may_be_read_or_terminated() {
    for mutation in ["group_kind='chat'", "is_system=1"] {
        let file = db();
        let path = file.path();
        let g = create_from_input(path, input()).unwrap();
        let c = open_db(path).unwrap();
        c.execute(
            &format!("UPDATE groups SET {mutation} WHERE id='grp-1'"),
            [],
        )
        .unwrap();
        assert!(create_from_input(path, input()).is_err());
        assert!(start_goal(path, &g.id).is_err());
        assert!(set_auto_advance(path, &g.id, true).is_err());
        assert_eq!(list_goals(path, "grp-1").unwrap(), vec![g.clone()]);
        assert_eq!(abort_goal(path, &g.id).unwrap().status, GoalStatus::Aborted);
    }
}

#[test]
fn only_the_current_group_version_can_be_selected_and_released_versions_do_not_resume() {
    let file = db_with_agents(Some("m-agent"));
    let path = file.path();
    let c = open_db(path).unwrap();
    c.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
    VALUES ('grp-2','另一项目','/tmp','u2',1)",
    )
    .unwrap();
    use crate::workflow::versions;
    versions::ensure_initial(&c, "grp-1").unwrap();
    versions::ensure_initial(&c, "grp-2").unwrap();
    let bound = |group| CreateGoalInput {
        version_id: versions::current(&c, group).unwrap(),
        ..input()
    };
    assert!(create_from_input(path, bound("grp-2")).is_err());
    let g = create_from_input(path, bound("grp-1")).unwrap();
    let started = start_goal(path, &g.id).unwrap();
    assert_eq!(started.version_id, versions::current(&c, "grp-1").unwrap());
    assert!(validate_run(&c, &started).is_ok());
    c.execute(
        "UPDATE project_versions SET status='released' WHERE group_id='grp-1'",
        [],
    )
    .unwrap();
    assert!(validate_run(&c, &started).is_err());
    pause_goal(path, &g.id).unwrap();
    assert!(start_goal(path, &g.id).is_err());
    let independent = create_from_input(path, input()).unwrap();
    assert!(independent.version_id.is_none());
    assert!(validate_run(&c, &start_goal(path, &independent.id).unwrap()).is_ok());
}
#[test]
fn management_does_not_grant_sender_impersonation_and_revocation_invalidates_dispatch() {
    let file = db_with_owner();
    let path = file.path();
    let c = open_db(path).unwrap();
    c.execute_batch("UPDATE groups SET admin_member_id='a' WHERE id='grp-1';
 INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
 VALUES ('a','grp-1','agent','Manager','c','',1,2)").unwrap();
    assert!(create_as_manager(path, input(), "u-other").is_err());
    let g = create_as_manager(path, input(), "u-root").unwrap();
    let active = apply(path, &g.id, Some("u-root"), Action::Start).unwrap();
    let reason = validate_run(&c, &active).unwrap_err();
    assert!(reason.contains("活跃用户成员"));
    store::write(path, |c| pause_invalid(c, &active, &reason)).unwrap();
    let paused = get_goal(path, &g.id).unwrap().unwrap();
    assert_eq!(paused.status, GoalStatus::Paused);
    assert_eq!(paused.pause_reason.as_deref(), Some(reason.as_str()));
    let resumed = apply(path, &g.id, Some("u-owner"), Action::Start).unwrap();
    assert_eq!(
        validate_run(&c, &resumed).unwrap().sender_member_id,
        "m-owner"
    );
    c.execute("UPDATE members SET is_active=0 WHERE id='m-owner'", [])
        .unwrap();
    assert!(validate_run(&c, &resumed).is_err());
    assert!(apply(path, &g.id, Some("u-owner"), Action::Pause).is_err());
    assert!(apply(path, &g.id, Some("u-root"), Action::Abort).is_ok());
}

#[test]
fn old_terminal_rows_keep_their_reason_and_pending_approval_survives_restart() {
    let file = db();
    let path = file.path();
    let c = open_db(path).unwrap();
    c.execute_batch("INSERT INTO goals(id,group_id,objective,status,budget_json,require_approval_each_round,created_at,started_at,stop_reason)
 VALUES ('old','grp-1','旧目标','aborted','{}',0,1,2,'tokens_exhausted')").unwrap();
    let g = create_from_input(
        path,
        CreateGoalInput {
            require_approval_each_round: true,
            ..input()
        },
    )
    .unwrap();
    start_goal(path, &g.id).unwrap();
    let (waiting, _) = record_round(path, &g.id, RoundVerdict::Progress, 9).unwrap();
    recover_on_startup(path).unwrap();
    let old = get_goal(path, "old").unwrap().unwrap();
    assert_eq!(old.status, GoalStatus::Aborted);
    assert_eq!(old.stop_reason, Some(StopReason::TokensExhausted));
    assert_eq!(get_goal(path, &g.id).unwrap().unwrap(), waiting);
    assert!(approve_goal(path, &g.id).is_ok())
}

#[test]
fn explicit_reminders_restart_the_interval_and_preserve_total_usage() {
    let file = db();
    let path = file.path();
    let g = create_goal(
        path,
        "grp-1",
        "old",
        GoalBudget {
            max_rounds: 2,
            ..Default::default()
        },
        false,
    )
    .unwrap();
    assert!(!g.auto_advance && g.version_id.is_none());
    for expected in [2, 4] {
        start_goal(path, &g.id).unwrap();
        assert_eq!(
            record_round(path, &g.id, RoundVerdict::Progress, 1)
                .unwrap()
                .1,
            RoundOutcome::Continue
        );
        let (paused, outcome) = record_round(path, &g.id, RoundVerdict::Progress, 1).unwrap();
        assert_eq!(outcome, RoundOutcome::Paused);
        assert_eq!(paused.total_tokens(), expected);
    }
}

#[test]
fn a_hidden_desktop_guide_cannot_be_read_and_a_visible_one_only_preserves_history() {
    let file = db();
    let path = file.path();
    let c = open_db(path).unwrap();
    let group = crate::groups::guide::GROUP;
    c.execute("INSERT OR IGNORE INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES(?1,'guide','/tmp','u2',1)",[group]).unwrap();
    let old = Goal::new("old-guide", group, "legacy", GoalBudget::default(), now());
    store::create_goal(path, &old).unwrap();
    db::set_setting_str(&c, "desktop_guide_access", "empty").unwrap();
    assert!(list_goals(path, group).is_err());
    assert!(get_goal(path, &old.id).is_err());
    db::set_setting_str(&c, "desktop_guide_access", "project").unwrap();
    assert!(create_from_input(
        path,
        CreateGoalInput {
            group_id: group.into(),
            ..input()
        }
    )
    .is_err());
    assert!(start_goal(path, &old.id).is_err());
    assert_eq!(get_goal(path, &old.id).unwrap(), Some(old.clone()));
    assert_eq!(
        abort_goal(path, &old.id).unwrap().status,
        GoalStatus::Aborted
    )
}

#[test]
fn another_manager_cannot_enable_billing_as_the_original_user_and_approval_uses_the_approver() {
    let file = db_with_owner();
    let path = file.path();
    let c = open_db(path).unwrap();
    c.execute_batch("UPDATE groups SET admin_member_id='a' WHERE id='grp-1';
     INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
      VALUES('a','grp-1','agent','Manager','c','',2,NULL),
       ('m-admin','grp-1','user','Admin','c','',3,'u-root')").unwrap();
    let g = create_as_manager(
        path,
        CreateGoalInput {
            require_approval_each_round: true,
            ..input()
        },
        "u-owner",
    )
    .unwrap();
    let start = apply(path, &g.id, Some("u-owner"), Action::Start).unwrap();
    assert_eq!(
        validate_run(&c, &start).unwrap().sender_member_id,
        "m-owner"
    );
    assert!(apply(path, &g.id, Some("u-root"), Action::Auto(true)).is_err());
    assert!(set_auto_advance(path, &g.id, true).is_err());
    apply(path, &g.id, Some("u-owner"), Action::Auto(true)).unwrap();
    apply(path, &g.id, Some("u-root"), Action::Auto(false)).unwrap();
    apply(path, &g.id, Some("u-root"), Action::Pause).unwrap();
    let next = apply(path, &g.id, Some("u-root"), Action::Start).unwrap();
    assert_eq!(validate_run(&c, &next).unwrap().sender_member_id, "m-admin");
    let (waiting, _) = record_round(path, &g.id, RoundVerdict::Progress, 1).unwrap();
    assert_eq!(waiting.status, GoalStatus::AwaitingApproval);
    let approved = apply(path, &g.id, Some("u-owner"), Action::Approve).unwrap();
    assert_eq!(
        validate_run(&c, &approved).unwrap().sender_member_id,
        "m-owner"
    );
    assert_eq!(approved.web_user.as_deref(), Some("u-owner"));
    assert!(validate_run(&c, &next).is_err());
    assert!(apply(path, &g.id, Some("u-root"), Action::Auto(true)).is_err());
}

#[test]
fn chatbot_manager_cannot_drive_a_goal_through_a_legacy_admin_reference() {
    let file = db_with_owner();
    let path = file.path();
    let c = open_db(path).unwrap();
    c.execute_batch("UPDATE groups SET admin_member_id='bot' WHERE id='grp-1';
    INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
    VALUES ('bot','grp-1','chatbot','Bot','c','',1,2)").unwrap();
    assert!(actor(&c, "grp-1", Some("u-owner")).is_err());
    let g = create_as_manager(path, input(), "u-owner").unwrap();
    assert!(apply(path, &g.id, Some("u-owner"), Action::Start).is_err());
    assert_eq!(
        get_goal(path, &g.id).unwrap().unwrap().status,
        GoalStatus::Draft
    );
    c.execute_batch(
        "UPDATE members SET kind='agent' WHERE id='bot';
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
        VALUES('bot','chatbot-custom','ready',1)",
    )
    .unwrap();
    assert!(actor(&c, "grp-1", Some("u-owner")).is_err());
    c.execute(
        "UPDATE agent_profiles SET adapter='codex' WHERE member_id='bot'",
        [],
    )
    .unwrap();
    assert_eq!(
        actor(&c, "grp-1", Some("u-owner"))
            .unwrap()
            .driver_member_id,
        "bot"
    );
}

#[test]
fn goal_inbox_binds_each_decision_and_does_not_replay_on_restart() {
    use crate::operations::notifications::{feed, target};
    let file = db_with_agents(Some("m-agent"));
    let path = file.path();
    let inbox = || {
        let mut c = open_db(path).unwrap();
        let tx = c.transaction().unwrap();
        assert!(feed(&tx, Some("no-access"), None).unwrap().is_empty());
        serde_json::to_value(feed(&tx, None, None).unwrap()).unwrap()
    };
    let g = create_from_input(path, input()).unwrap();
    assert_eq!(inbox(), serde_json::json!([]));
    let first = proposal(path, &start_goal(path, &g.id).unwrap());
    let original = inbox();
    assert_eq!(original[0]["kind"], "goal_acceptance");
    assert_eq!(original[0]["objectId"], g.id);
    assert!(!original.to_string().contains("测试通过"));
    let detail = || {
        let mut c = open_db(path).unwrap();
        let tx = c.transaction().unwrap();
        serde_json::to_value(target(&tx, None, original[0]["id"].as_str().unwrap()).unwrap())
            .unwrap()
    };
    assert_eq!(detail()["decisionId"], first.decision_id);
    assert!(detail()["body"].as_str().unwrap().contains("测试通过"));
    decide_acceptance(
        path,
        &AcceptanceInput {
            decision: "return".into(),
            ..first.clone()
        },
    )
    .unwrap();
    assert!(detail().is_null());
    assert_eq!(inbox(), serde_json::json!([]));
    let second = proposal(path, &start_goal(path, &g.id).unwrap());
    assert_ne!(inbox()[0]["id"], original[0]["id"]);
    assert!(decide_acceptance(path, &first).is_err());
    decide_acceptance(path, &second).unwrap();
    let done = inbox();
    assert_eq!(done[0]["kind"], "goal_completed");
    recover_on_startup(path).unwrap();
    assert_eq!(inbox(), done);
    let other = create_from_input(path, input()).unwrap();
    abort_goal(path, &other.id).unwrap();
    let entries = inbox();
    assert!(entries
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["kind"] == "goal_aborted" && v["objectId"] == other.id));
    open_db(path)
        .unwrap()
        .execute("UPDATE groups SET archived=1 WHERE id='grp-1'", [])
        .unwrap();
    assert_eq!(inbox(), serde_json::json!([]));
}
