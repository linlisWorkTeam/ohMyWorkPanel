use super::*;
use crate::goals::{scheduler_adapter::round_tests::fixture, service::Action};
use crate::groups::dispatch;
const USER: Option<&str> = Some("u-goal");
fn message(c: &mut Connection) -> TaskRun {
    let result =
        dispatch::send(c, "g", "owner", "只验收 Windows 并先暂停".into(), &[], USER).unwrap();
    let id = &result.result.run_ids[0];
    if !c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='goal_change_grant')",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .unwrap()
    {
        capture(c, id, USER).unwrap()
    }
    load(c, id)
}
fn load(c: &Connection, id: &str) -> TaskRun {
    c.query_row(
        &format!("{} WHERE id=?1", db::RUN_SELECT),
        [id],
        db::run_from_row,
    )
    .unwrap()
}
fn request(c: &Connection, r: &TaskRun, g: &Goal, action: &str) -> String {
    let prompt = prompt(c, r, true).unwrap().unwrap();
    let data = prompt
        .lines()
        .find_map(|s| s.strip_prefix("[GOAL_CHANGE] "))
        .unwrap();
    let config: serde_json::Value = serde_json::from_str(data).unwrap();
    let req = serde_json::json!({"requestId":config["requestId"],"goalId":g.id,"action":action,"plan":"只检查 Windows"});
    format!("!goal-change {req}")
}
fn publish_text(c: &Connection, r: &TaskRun, text: &str) -> Option<String> {
    let output = db::id();
    c.execute("INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES(?1,'g','admin',?2,?3,'completed',1)",params![output,r.id,text]).unwrap();
    c.execute(
        "UPDATE task_runs SET status='completed',output_message_id=?2 WHERE id=?1",
        params![r.id, output],
    )
    .unwrap();
    publish(c, &load(c, &r.id), text).unwrap()
}
fn selection(g: &Goal, decision: &str) -> Action {
    Action::Change(ChangeInput {
        goal_id: g.id.clone(),
        decision_id: g
            .brief
            .as_ref()
            .unwrap()
            .proposal
            .as_ref()
            .unwrap()
            .decision_id
            .clone(),
        decision: decision.into(),
    })
}
#[test]
fn only_the_sender_can_apply_the_proposed_revision() {
    let (f, _, g) = fixture();
    let path = f.path();
    let mut c = db::open_db(path).unwrap();
    let r = message(&mut c);
    let text = request(&c, &r, &g, "revise").replace(
        '}',
        r#","criteria":"测试通过","constraints":"Windows","objective":"新目标"}"#,
    );
    assert!(publish_text(&c, &r, &text).is_some());
    let proposed = service::get_goal_for(path, &g.id, USER).unwrap().unwrap();
    assert_eq!(proposed.status, GoalStatus::Active);
    assert_eq!(proposed.objective, g.objective);
    assert!(
        proposed
            .brief
            .as_ref()
            .unwrap()
            .proposal
            .as_ref()
            .unwrap()
            .can_apply
    );
    let other = service::get_goal(path, &g.id).unwrap().unwrap();
    assert!(
        !other
            .brief
            .as_ref()
            .unwrap()
            .proposal
            .as_ref()
            .unwrap()
            .can_apply
    );
    assert!(service::apply(path, &g.id, None, selection(&proposed, "apply")).is_err());
    let changed = service::apply(path, &g.id, USER, selection(&proposed, "apply")).unwrap();
    assert_eq!(changed.status, GoalStatus::Paused);
    assert_eq!(changed.objective, "新目标");
    let brief = changed.brief.as_ref().unwrap();
    assert!(brief.proposal.is_none());
    assert_eq!(brief.criteria, "测试通过");
    assert_eq!(brief.constraints, "Windows");
    assert_eq!(brief.history[0].objective, g.objective);
    assert!(service::apply(path, &g.id, USER, selection(&proposed, "apply")).is_err());
}
#[test]
fn proposal_alone_does_not_stop_normal_work_and_cold_start_forgets_confirmations() {
    let (f, _, g) = fixture();
    let path = f.path();
    let mut c = db::open_db(path).unwrap();
    let r = message(&mut c);
    let text = request(&c, &r, &g, "abort");
    assert!(publish_text(&c, &r, &text).is_some());
    assert!(pending(&c, &g).unwrap());
    let offered = service::get_goal_for(path, &g.id, USER).unwrap().unwrap();
    service::recover_on_startup(path).unwrap();
    assert!(service::apply(path, &g.id, USER, selection(&offered, "apply")).is_err());
    assert!(!pending(&c, &service::snapshot(&c, &g.id).unwrap()).unwrap());
}

#[test]
fn normal_chat_cannot_be_used_to_approve_a_round_or_to_turn_on_automatic_billing() {
    for action in ["accept", "approve", "auto", "resume", "pause"] {
        let (f, _, g) = fixture();
        let mut c = db::open_db(f.path()).unwrap();
        let r = message(&mut c);
        let mut text = request(&c, &r, &g, action);
        if action == "pause" {
            text = text.replace('}', r#","autoAdvance":true}"#)
        }
        assert!(publish_text(&c, &r, &text).is_none());
        assert_eq!(service::snapshot(&c, &g.id).unwrap(), g);
    }
}
#[test]
fn explicitly_rejecting_a_suggestion_requires_management_but_not_the_original_sender() {
    let (f, _, g) = fixture();
    let mut c = db::open_db(f.path()).unwrap();
    let r = message(&mut c);
    let text = request(&c, &r, &g, "abort");
    publish_text(&c, &r, &text).unwrap();
    let offered = service::get_goal_for(f.path(), &g.id, USER)
        .unwrap()
        .unwrap();
    assert!(service::apply(
        f.path(),
        &g.id,
        Some("nobody"),
        selection(&offered, "reject")
    )
    .is_err());
    let rejected = service::apply(f.path(), &g.id, None, selection(&offered, "reject")).unwrap();
    assert_eq!(rejected, g);
    assert!(!pending(&c, &g).unwrap());
    assert!(publish(&c, &r, &text).unwrap().is_none());
}
#[test]
fn every_suggestion_expires_on_a_different_dispatch_version_manager_or_author() {
    for mutation in [
        "UPDATE groups SET admin_member_id='reviewer' WHERE id='g'",
        "INSERT INTO app_settings(key,value) VALUES('version.manager.g','different')",
        "UPDATE members SET is_active=0 WHERE id='owner'",
        "UPDATE members SET auth_user_id=NULL WHERE id='owner'",
        "UPDATE groups SET archived=1 WHERE id='g'",
        "UPDATE project_versions SET status='released' WHERE group_id='g'",
        "UPDATE messages SET content='changed' WHERE sender_member_id='owner'",
        "UPDATE goals SET objective='changed' WHERE group_id='g'",
    ] {
        let (f, _, g) = fixture();
        let mut c = db::open_db(f.path()).unwrap();
        let r = message(&mut c);
        let text = request(&c, &r, &g, "abort");
        publish_text(&c, &r, &text).unwrap();
        let old = service::get_goal_for(f.path(), &g.id, USER)
            .unwrap()
            .unwrap();
        c.execute_batch(mutation).unwrap();
        assert!(
            service::apply(f.path(), &g.id, USER, selection(&old, "apply")).is_err(),
            "{mutation}"
        );
        assert!(!pending(&c, &service::snapshot(&c, &g.id).unwrap()).unwrap());
    }
}
#[test]
fn confirmed_changes_retire_stale_acceptance_but_keep_evidence_and_updated_criteria() {
    let (f, _, g) = fixture();
    let path = f.path();
    let mut c = db::open_db(path).unwrap();
    service::finish_round(
        &c,
        &g,
        super::super::RoundVerdict::GoalMet,
        "fact",
        12,
        vec!["fact".into()],
        None,
    )
    .unwrap();
    let acceptance = service::snapshot(&c, &g.id).unwrap().acceptance.unwrap();
    for action in ["revise", "resume", "abort"] {
        let r = message(&mut c);
        let mut text = request(&c, &r, &g, action);
        if action == "revise" {
            text = text.replace(
                '}',
                r#","constraints":"offline","criteria":"reproducible"}"#,
            );
        }
        assert!(publish_text(&c, &r, &format!("已调整\n{text}")).is_some());
        let offer = service::get_goal_for(path, &g.id, USER).unwrap().unwrap();
        let saved = service::apply(path, &g.id, USER, selection(&offer, "apply")).unwrap();
        assert!(saved.acceptance.is_none() && !saved.auto_advance);
        assert_eq!(saved.rounds[0].evidence, vec!["fact"]);
        assert!(service::decide_acceptance(
            path,
            &super::super::AcceptanceInput {
                goal_id: g.id.clone(),
                decision_id: acceptance.decision_id.clone(),
                decision: "accept".into()
            }
        )
        .is_err());
        if action == "resume" {
            assert_eq!(saved.status, GoalStatus::Active);
            let prompt = super::super::driver::administrator_prompt(&c, &saved).unwrap();
            for expected in ["offline", "reproducible", "只检查 Windows"] {
                assert!(prompt.contains(expected));
            }
        }
    }
    let closed = service::snapshot(&c, &g.id).unwrap();
    assert_eq!(closed.status, GoalStatus::Aborted);
    assert_eq!(closed.brief.unwrap().history.len(), 3);
}

#[test]
fn quoted_mixed_and_ambiguous_requests_or_secret_and_identifier_echoes_are_never_actionable() {
    let base = serde_json::json!({"requestId":"abc","goalId":"123","action":"pause","plan":"暂停"});
    let cmd = format!("!goal-change {base}");
    for text in [
        format!("> {cmd}"),
        format!("~~~\n{cmd}\n~~~"),
        format!("    {cmd}"),
        format!(" {cmd}"),
        format!("{cmd}\n{cmd}"),
        format!("{cmd}\n[GOAL:MET]"),
        format!("!delegate @admin\n{cmd}"),
        cmd.replace("暂停", "sk_go_fixture"),
        cmd.replace("暂停", "Bearer token"),
        cmd.replace("暂停", "abc"),
        cmd.replace("暂停", "third group 11111111-3333-4000-afaf-555555555555"),
        cmd.replace('}', r#","criteria":null}"#),
        cmd.replace("暂停", &"窗".repeat(2001)),
    ] {
        assert!(protocol::parse(&text).is_none(), "{text}");
    }
}

#[test]
fn a_pending_offer_cannot_move_to_a_different_candidate_or_be_tampered_with() {
    let (f, _, g) = fixture();
    let path = f.path();
    let mut c = db::open_db(path).unwrap();
    service::pause_goal(path, &g.id).unwrap();
    let second = service::create_goal(path, "g", "another", Default::default(), false).unwrap();
    let second = service::start_goal(path, &second.id).unwrap();
    let r = message(&mut c);
    let text = request(&c, &r, &g, "abort");
    publish_text(&c, &r, &text).unwrap();
    let raw = db::get_setting_str(&c, &key(&g.id)).unwrap().unwrap();
    db::set_setting_str(&c, &key(&second.id), &raw).unwrap();
    assert!(!pending(&c, &second).unwrap());
    db::set_setting_str(&c, &key(&g.id), &raw.replace("abort", "resume")).unwrap();
    assert!(!pending(&c, &service::snapshot(&c, &g.id).unwrap()).unwrap());
}

#[test]
fn changing_a_plan_cannot_replace_explicit_round_approval() {
    for action in ["pause", "revise"] {
        let (f, _, mut g) = fixture();
        let path = f.path();
        let mut c = db::open_db(path).unwrap();
        g.require_approval_each_round = true;
        g.auto_advance = true;
        store::save_goal_conn(&c, &g).unwrap();
        service::finish_round(
            &c,
            &g,
            super::super::RoundVerdict::Progress,
            "first round",
            10,
            vec![],
            None,
        )
        .unwrap();
        assert_eq!(
            service::snapshot(&c, &g.id).unwrap().status,
            GoalStatus::AwaitingApproval
        );
        let r = message(&mut c);
        let text = request(&c, &r, &g, action);
        assert!(publish_text(&c, &r, &text).is_some());
        let offer = service::get_goal_for(path, &g.id, USER).unwrap().unwrap();
        service::apply(path, &g.id, USER, selection(&offer, "apply")).unwrap();
        service::recover_on_startup(path).unwrap();
        assert!(
            service::apply(path, &g.id, USER, Action::Start).is_err(),
            "{action} must not unlock Start"
        );
        let saved = service::snapshot(&c, &g.id).unwrap();
        assert_eq!(saved.status, GoalStatus::AwaitingApproval);
        assert!(saved.require_approval_each_round && saved.auto_advance);
        assert_eq!(saved.rounds.len(), 1);
        assert!(saved.work.is_none());
        let r = message(&mut c);
        let resume = request(&c, &r, &saved, "resume");
        assert!(publish_text(&c, &r, &resume).is_none());
        let active = service::apply(path, &g.id, USER, Action::Approve).unwrap();
        assert_eq!(active.status, GoalStatus::Active);
        assert!(active.pause_reason.is_none());
        let prompt = super::super::driver::administrator_prompt(&c, &active).unwrap();
        assert!(prompt.contains("只检查 Windows"));
    }
}
