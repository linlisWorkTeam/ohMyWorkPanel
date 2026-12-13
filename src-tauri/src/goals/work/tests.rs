use super::*;
use crate::goals::service::{self, Action};
use crate::goals::GoalStatus;
use rusqlite::params;
use tempfile::NamedTempFile;

fn fixture(approve: bool) -> (NamedTempFile, Connection, Goal) {
    let (file, _, mut g) = crate::goals::scheduler_adapter::round_tests::fixture();
    let c = crate::db::open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES('else','else','/tmp','x',2);
 INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('root','g','owner','目标','completed',1);
 INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
 VALUES ('other','g','chatbot','other','','',2),
 ('disabled','g','agent','disabled','','',3), ('outside','else','agent','outside','','',4);
 UPDATE members SET is_active=0 WHERE id='disabled';").unwrap();
    g.require_approval_each_round = approve;
    store::save_goal_conn(&c, &g).unwrap();
    (file, c, g)
}
fn assignment(action: &str, member: &str) -> String {
    let item = serde_json::json!({"plan":"校验","priority":"high","action":action,"memberId":member,"instruction":"补回归用例"});
    format!("!goal-plan {item}\n[GOAL:DELEGATE]")
}
fn worker(c: &Connection, g: &Goal, member: &str, ok: bool) -> Goal {
    let id = crate::db::id();
    c.execute("INSERT INTO task_runs(id,group_id,agent_member_id,root_message_id,status,created_at) VALUES(?1,'g',?2,'root','queued',1)",params![id,member]).unwrap();
    started(c, g, &id).unwrap();
    let fresh = service::snapshot(c, &g.id).unwrap();
    returned(c, &fresh, &id, ok, "公开结论", 13).unwrap();
    assert!(returned(c, &fresh, &id, true, "迟到结果", 8).is_err());
    service::snapshot(c, &g.id).unwrap()
}

#[test]
fn one_worker_at_a_time_failures_require_an_explicit_retry_or_reassignment() {
    let (_file, c, mut g) = fixture(false);
    for (action, member, ok) in [
        ("assign", "reviewer", false),
        ("retry", "reviewer", false),
        ("reassign", "other", true),
    ] {
        let step = administrator(&c, &g, &assignment(action, member), 5)
            .unwrap()
            .unwrap();
        assert_eq!(step.member_id.as_deref(), Some(member));
        assert_eq!(step.round_index, 0);
        g = worker(&c, &g, member, ok);
        assert_eq!(
            current(&g).unwrap().status,
            if ok { "completed" } else { "failed" }
        );
        assert!(g.rounds.is_empty());
    }
    assert_eq!(priority(&g), "high");
    assert!(administrator(&c, &g, "[EVIDENCE] ci\n[GOAL:MET]", 11)
        .unwrap()
        .is_none());
    let after = service::snapshot(&c, &g.id).unwrap();
    assert_eq!(after.rounds[0].tokens_used, 65);
    assert_eq!(after.status, GoalStatus::AwaitingAcceptance);
    assert_eq!(after.work.unwrap().history.len(), 3);
}

#[test]
fn all_invalid_plans_pause_without_dispatch() {
    for invalid in [
        assignment("assign", "admin"),
        assignment("assign", "outside"),
        assignment("assign", "owner"),
        assignment("assign", "disabled"),
        assignment("assign", "missing"),
        assignment("reassign", "other"),
        assignment("retry", "reviewer"),
        assignment("assign", "reviewer").replace("校验", &"a".repeat(2001)),
        assignment("assign", "reviewer").replace("补回归用例", "token=secret"),
        assignment("assign", "reviewer").replace("high", "urgent"),
        format!("{}\n[GOAL:PROGRESS]", assignment("assign", "reviewer")),
    ] {
        let (_f, c, g) = fixture(false);
        assert!(administrator(&c, &g, &invalid, 1).unwrap().is_none());
        let paused = service::snapshot(&c, &g.id).unwrap();
        assert_eq!(paused.status, GoalStatus::Paused, "{invalid}");
        assert!(paused.work.is_none());
    }
}

#[test]
fn approval_controls_second_assignment_and_a_pause_retires_the_old_offer() {
    let (f, c, g) = fixture(true);
    administrator(&c, &g, &assignment("assign", "reviewer"), 2)
        .unwrap()
        .unwrap();
    let returned = worker(&c, &g, "reviewer", false);
    assert!(
        administrator(&c, &returned, &assignment("retry", "reviewer"), 5)
            .unwrap()
            .is_none()
    );
    let waiting = service::snapshot(&c, &g.id).unwrap();
    assert_eq!(waiting.status, GoalStatus::AwaitingApproval);
    assert_eq!(waiting.rounds.len(), 1);
    assert_eq!(current(&waiting).unwrap().round_index, 1);
    assert!(planned(&c, &waiting).is_err());
    let approved = service::apply(f.path(), &g.id, Some("u-goal"), Action::Approve).unwrap();
    assert_eq!(planned(&c, &approved).unwrap().unwrap().action, "retry");
    service::pause_goal(f.path(), &g.id).unwrap();
    let next = service::apply(f.path(), &g.id, Some("u-goal"), Action::Start).unwrap();
    assert_eq!(current(&next).unwrap().status, "cancelled");
    assert!(planned(&c, &next).unwrap().is_none());
}

#[test]
fn instructions_stay_in_the_store_not_in_the_group_history() {
    let (_file, c, g) = fixture(false);
    let content = assignment("assign", "reviewer");
    administrator(&c, &g, &content, 0).unwrap().unwrap();
    let saved = service::snapshot(&c, &g.id).unwrap();
    assert_eq!(
        current(&saved).unwrap().instruction.as_deref(),
        Some("补回归用例")
    );
    assert!(!driver::administrator_prompt(&c, &saved)
        .unwrap()
        .contains("补回归用例"));
    let public = serde_json::to_value(&saved).unwrap();
    assert!(public["work"]["history"][0].get("instruction").is_none());
    assert!(!summary(&content).contains("补回归用例"));
    assert!(!summary(&content).contains("!goal-plan"));
}

#[test]
fn private_values_cannot_be_injected_into_a_public_plan_or_an_administrator_prompt() {
    for secret in [
        "sk_go_test_fixture",
        "sk_opencode_go_test",
        "Bearer\ntest",
        "Authorization ： Bearer test",
        "API Key：test",
        "密码 ： test",
        "token = fake",
        "ghp_fixture",
    ] {
        assert!(protocol::sensitive(secret), "{secret}");
        assert!(!summary(secret).contains(secret));
    }
    for ordinary in ["run task-42", "badge:green", "not a secret"] {
        assert!(!protocol::sensitive(ordinary), "{ordinary}");
    }
}

#[test]
fn an_approved_plan_must_still_have_the_same_admin_and_active_worker() {
    for mutation in [
        "UPDATE members SET is_active=0 WHERE id='reviewer'",
        "UPDATE groups SET admin_member_id='other' WHERE id='g'",
        "INSERT INTO app_settings(key,value) VALUES('version.manager.g','new-owner')",
    ] {
        let (f, c, g) = fixture(true);
        administrator(&c, &g, &assignment("assign", "reviewer"), 0)
            .unwrap()
            .unwrap();
        let after = worker(&c, &g, "reviewer", true);
        administrator(&c, &after, &assignment("assign", "reviewer"), 0).unwrap();
        let active = service::apply(f.path(), &g.id, Some("u-goal"), Action::Approve).unwrap();
        c.execute_batch(mutation).unwrap();
        assert!(planned(&c, &active).is_err());
    }
}

#[test]
fn a_planned_task_is_cancelled_on_cold_start_and_resume_only_authorizes_new_planning() {
    let (f, c, g) = fixture(false);
    administrator(&c, &g, &assignment("assign", "reviewer"), 2)
        .unwrap()
        .unwrap();
    service::recover_on_startup(f.path()).unwrap();
    let active = service::apply(f.path(), &g.id, Some("u-goal"), Action::Start).unwrap();
    assert_eq!(current(&active).unwrap().status, "cancelled");
    assert!(planned(&c, &active).unwrap().is_none());
    assert!(driver::administrator_prompt(&c, &active)
        .unwrap()
        .contains("cancelled"));
}

#[test]
fn plan_only_and_adjustment_are_kept_without_dispatching() {
    let (_f, c, g) = fixture(false);
    let text = "!goal-plan {\"plan\":\"first\",\"priority\":\"low\"}\n[GOAL:PROGRESS]";
    assert!(administrator(&c, &g, text, 1).unwrap().is_none());
    let after = service::snapshot(&c, &g.id).unwrap();
    assert_eq!(priority(&after), "low");
    assert_eq!(current(&after).unwrap().action, "plan");
    assert_eq!(after.rounds.len(), 1);
    assert!(!after.rounds[0].summary.contains("!goal-plan"));
    let updated = "!goal-plan {\"plan\":\"second\"}\n[GOAL:PROGRESS]";
    administrator(&c, &after, updated, 1).unwrap();
    let latest = service::snapshot(&c, &g.id).unwrap();
    assert_eq!(priority(&latest), "normal");
    assert_eq!(latest.work.unwrap().history.len(), 2);
}

#[test]
fn malformed_plans_and_extra_markers_cannot_be_reinterpreted_as_actions() {
    let proposal = assignment("assign", "reviewer");
    for value in [
        format!("> {proposal}"),
        format!("    {proposal}"),
        format!("~~~\n{proposal}\n~~~"),
        format!("!delegate @other\n{proposal}"),
        format!("[GOAL:MET]\n{proposal}"),
        format!("[EVIDENCE] unauthorized\n{proposal}"),
        format!("{proposal}\nmore"),
        format!("!goal-plan {{}}\n{proposal}"),
        proposal.replace("校验", ""),
        proposal.replace("校验", "校验\",\"plan\":\"duplicate"),
        proposal.replace("校验", "校验\",\"extra\":\"field"),
        proposal.replace("\"assign\"", "null"),
    ] {
        assert!(!matches!(protocol::read(&value), Ok(Some(_))), "{value}");
    }
    assert_eq!(worker_summary("[EVIDENCE] ok\n[GOAL:MET]"), "ok");
    assert!(!worker_summary(&proposal).contains("补回归用例"));
    assert!(!summary(&proposal).contains("reviewer"));
}
