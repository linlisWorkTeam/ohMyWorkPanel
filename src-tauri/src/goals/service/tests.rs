mod lifecycle;
use super::*;
use crate::db::init_db;
use crate::goals::{GoalStatus, StopReason};
use tempfile::NamedTempFile;

fn db() -> NamedTempFile {
    let file = NamedTempFile::new().unwrap();
    init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    conn.execute(
        "INSERT INTO groups (id, name, workspace_path, owner_member_id, created_at)
             VALUES ('grp-1', '测试群', '/tmp', 'm1', 1)",
        [],
    )
    .unwrap();
    file
}

fn db_with_owner() -> NamedTempFile {
    let file = NamedTempFile::new().unwrap();
    init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    conn.execute(
            "INSERT INTO users (id, username, password_hash, created_at) VALUES ('u-owner','goal-owner','x',1)",
            [],
        )
        .unwrap();
    conn.execute(
            "INSERT INTO users (id, username, password_hash, created_at) VALUES ('u-other','goal-other','x',1)",
            [],
        )
        .unwrap();
    conn.execute(
            "INSERT INTO users (id, username, password_hash, created_at, is_admin) VALUES ('u-root','goal-root','x',1,1)",
            [],
        )
        .unwrap();
    conn.execute(
        "INSERT INTO groups (id, name, workspace_path, owner_member_id, created_at)
             VALUES ('grp-1', '测试群', '/tmp', 'm-owner', 1)",
        [],
    )
    .unwrap();
    conn.execute(
            "INSERT INTO members (id, group_id, kind, display_name, avatar_color, role_description, is_active, created_at, auth_user_id)
             VALUES ('m-owner', 'grp-1', 'user', 'Owner', 'c', 'owner', 1, 1, 'u-owner')",
            [],
        )
        .unwrap();
    file
}

fn budget() -> GoalBudget {
    GoalBudget::default()
}
#[test]
fn no_default_cap_and_no_immediate_completion() {
    let file = db();
    let g = create_goal(file.path(), "grp-1", "测试", budget(), false).unwrap();
    start_goal(file.path(), &g.id).unwrap();
    let (updated, _) = record_round(file.path(), &g.id, RoundVerdict::GoalMet, 0).unwrap();
    assert_eq!(updated.status, GoalStatus::Paused);
    assert_eq!(updated.budget.max_rounds, 0);
}

#[test]
fn at_most_one_active_or_waiting_goal() {
    let file = db();
    let a = create_goal(file.path(), "grp-1", "a", budget(), true).unwrap();
    let b = create_goal(file.path(), "grp-1", "b", budget(), false).unwrap();
    start_goal(file.path(), &a.id).unwrap();
    assert!(start_goal(file.path(), &b.id).is_err());
    record_round(file.path(), &a.id, RoundVerdict::Progress, 1).unwrap();
    assert!(start_goal(file.path(), &b.id).is_err());
}

fn db_with_agents(admin_member: Option<&str>) -> NamedTempFile {
    let file = NamedTempFile::new().unwrap();
    init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    conn.execute(
            "INSERT INTO groups (id, name, workspace_path, owner_member_id, admin_member_id, created_at)
             VALUES ('grp-1', '测试群', '/tmp', 'm-owner', ?1, 1)",
            rusqlite::params![admin_member],
        )
        .unwrap();
    conn.execute(
            "INSERT INTO members (id, group_id, kind, display_name, avatar_color, role_description, is_active, created_at)
             VALUES ('m-owner', 'grp-1', 'user', 'Owner', 'c', 'owner', 1, 1)",
            [],
        )
        .unwrap();
    conn.execute(
            "INSERT INTO members (id, group_id, kind, display_name, avatar_color, role_description, is_active, created_at)
             VALUES ('m-agent', 'grp-1', 'agent', 'Agent', 'c', '', 1, 2)",
            [],
        )
        .unwrap();
    conn.execute(
            "INSERT INTO members (id, group_id, kind, display_name, avatar_color, role_description, is_active, created_at)
             VALUES ('m-agent2', 'grp-1', 'agent', 'Agent2', 'c', '', 1, 3)",
            [],
        )
        .unwrap();
    file
}

#[test]
fn picks_admin_agent_as_driver() {
    let file = db_with_agents(Some("m-agent2"));
    let actor = pick_goal_actor(file.path(), "grp-1").unwrap();
    assert_eq!(actor.driver_member_id, "m-agent2");
    assert_eq!(actor.sender_member_id, "m-owner");
}

#[test]
fn errors_when_group_has_no_admin_agent() {
    let file = db_with_agents(None);
    let error = pick_goal_actor(file.path(), "grp-1").err().unwrap();
    assert!(error.contains("群管理员"));
}

#[test]
fn errors_when_admin_is_not_an_agent() {
    let file = NamedTempFile::new().unwrap();
    init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    conn.execute(
            "INSERT INTO groups (id, name, workspace_path, owner_member_id, admin_member_id, created_at)
             VALUES ('grp-x', '测试群', '/tmp', 'm-owner', 'm-owner', 1)",
            [],
        )
        .unwrap();
    conn.execute(
            "INSERT INTO members (id, group_id, kind, display_name, avatar_color, role_description, is_active, created_at)
             VALUES ('m-owner', 'grp-x', 'user', 'Owner', 'c', '', 1, 1)",
            [],
        )
        .unwrap();

    let error = pick_goal_actor(file.path(), "grp-x").err().unwrap();

    assert!(error.contains("不是可用的 Agent"));
}

#[test]
fn creates_and_lists_goals_for_a_group() {
    let file = db();
    let goal = create_goal(file.path(), "grp-1", "把首页画出来", budget(), false).unwrap();
    assert_eq!(goal.status, GoalStatus::Draft);

    let listed = list_goals(file.path(), "grp-1").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, goal.id);
    assert!(get_goal(file.path(), &goal.id).unwrap().is_some());
}

#[test]
fn rejects_empty_objective_and_unknown_group() {
    let file = db();
    assert!(create_goal(file.path(), "grp-1", "  ", budget(), false).is_err());
    assert!(create_goal(file.path(), "", "目标", budget(), false).is_err());
    let error = create_goal(file.path(), "missing", "目标", budget(), false)
        .err()
        .unwrap();
    assert!(error.contains("群不存在"));
}

#[test]
fn lifecycle_persists_status_and_rounds() {
    let file = db();
    let goal = create_goal(file.path(), "grp-1", "把首页画出来", budget(), false).unwrap();
    start_goal(file.path(), &goal.id).unwrap();
    let (after, outcome) = record_round(file.path(), &goal.id, RoundVerdict::GoalMet, 42).unwrap();

    assert_eq!(outcome, RoundOutcome::Paused);
    assert_eq!(after.status, GoalStatus::Paused);

    let loaded = get_goal(file.path(), &goal.id).unwrap().unwrap();
    assert_eq!(loaded.rounds.len(), 1);
    assert_eq!(loaded.rounds[0].tokens_used, 42);
    assert!(loaded.pause_reason.unwrap().contains("证据"));
}

#[test]
fn approval_flow_gates_the_next_round() {
    let file = db();
    let goal = create_goal(file.path(), "grp-1", "推进", budget(), true).unwrap();
    start_goal(file.path(), &goal.id).unwrap();

    let (after, outcome) = record_round(file.path(), &goal.id, RoundVerdict::Progress, 1).unwrap();
    assert_eq!(outcome, RoundOutcome::AwaitApproval);
    assert_eq!(after.status, GoalStatus::AwaitingApproval);

    let approved = approve_goal(file.path(), &goal.id).unwrap();
    assert_eq!(approved.status, GoalStatus::Active);
}

#[test]
fn aborting_is_terminal() {
    let file = db();
    let goal = create_goal(file.path(), "grp-1", "推进", budget(), false).unwrap();
    start_goal(file.path(), &goal.id).unwrap();
    let aborted = abort_goal(file.path(), &goal.id).unwrap();
    assert_eq!(aborted.status, GoalStatus::Aborted);
    assert!(record_round(file.path(), &goal.id, RoundVerdict::Progress, 1).is_err());
}

#[test]
fn budget_exhaustion_persists_stop_reason() {
    let file = db();
    let goal = create_goal(
        file.path(),
        "grp-1",
        "推进",
        GoalBudget {
            max_rounds: 1,
            ..GoalBudget::default()
        },
        false,
    )
    .unwrap();
    start_goal(file.path(), &goal.id).unwrap();

    let (after, outcome) = record_round(file.path(), &goal.id, RoundVerdict::Progress, 1).unwrap();

    assert_eq!(outcome, RoundOutcome::Paused);
    assert_eq!(after.status, GoalStatus::Paused);
    let loaded = get_goal(file.path(), &goal.id).unwrap().unwrap();
    assert_eq!(loaded.stop_reason, Some(StopReason::RoundsExhausted));
}

#[test]
fn toggling_auto_advance_persists() {
    let file = db();
    let goal = create_goal(file.path(), "grp-1", "推进", budget(), false).unwrap();

    let enabled = set_auto_advance(file.path(), &goal.id, true).unwrap();
    assert!(enabled.auto_advance);
    assert!(
        get_goal(file.path(), &goal.id)
            .unwrap()
            .unwrap()
            .auto_advance
    );

    let disabled = set_auto_advance(file.path(), &goal.id, false).unwrap();
    assert!(!disabled.auto_advance);
}

#[test]
fn platform_admin_and_group_owner_can_manage() {
    let file = db_with_owner();
    assert!(can_manage(file.path(), "u-root", "grp-1").unwrap());
    assert!(can_manage(file.path(), "u-owner", "grp-1").unwrap());
    assert!(can_manage(file.path(), "seed-user-root", "grp-1").unwrap());
}

#[test]
fn ordinary_member_cannot_manage() {
    let file = db_with_owner();
    assert!(!can_manage(file.path(), "u-other", "grp-1").unwrap());
    let error = require_manage(file.path(), "u-other", "grp-1")
        .err()
        .unwrap();
    assert!(error.contains("只有群主或平台管理员"));
    assert!(!can_manage(file.path(), "", "grp-1").unwrap());
}

#[test]
fn owner_of_another_group_cannot_manage() {
    let file = db_with_owner();
    assert!(!can_manage(file.path(), "u-owner", "grp-other").unwrap());
}
