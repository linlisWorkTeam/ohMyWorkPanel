use super::advance;
use crate::db::{init_db, open_db};
use crate::goals::{service, Goal, GoalBudget};
use crate::scheduler::SchedulerState;
use tempfile::NamedTempFile;

pub(crate) fn fixture() -> (NamedTempFile, SchedulerState, Goal) {
    let file = NamedTempFile::new().unwrap();
    init_db(file.path()).unwrap();
    let c = open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO users(id,username,password_hash,created_at) VALUES('u-goal','goal-owner','test',1);
    INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
    VALUES('g','group','/tmp','owner','admin',1,'project');
    INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,auth_user_id) VALUES
    ('owner','g','user','Owner','c','owner',1,1,'u-goal'),
    ('admin','g','agent','Admin','c','',1,2,NULL),
    ('reviewer','g','agent','Reviewer','c','',1,3,NULL);").unwrap();
    let goal =
        service::create_goal(file.path(), "g", "实现需求", GoalBudget::default(), false).unwrap();
    let goal = service::apply(
        file.path(),
        &goal.id,
        Some("u-goal"),
        service::Action::Start,
    )
    .unwrap();
    let state = SchedulerState {
        db_path: file.path().to_owned(),
        event_sender: crate::event_sender::EventSender::Web(tokio::sync::broadcast::channel(8).0),
        scheduling_groups: Default::default(),
        live_sessions: Default::default(),
        cancellations: Default::default(),
    };
    state.scheduling_groups.lock().unwrap().insert("g".into());
    (file, state, goal)
}

#[test]
fn advance_returns_after_enqueue_and_never_duplicates_a_round() {
    let (file, state, goal) = fixture();
    let queued = advance(&state, &goal.id, Some("u-goal")).unwrap();
    let id = queued.in_flight_run_id.unwrap();
    assert!(queued.rounds.is_empty());
    assert!(advance(&state, &goal.id, Some("u-goal")).is_err());
    let c = open_db(file.path()).unwrap();
    assert_eq!(
        c.query_row(
            "SELECT id FROM task_runs WHERE group_id='g' AND status='queued'",
            [],
            |row| row.get::<_, String>(0)
        )
        .unwrap(),
        id
    );
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM task_runs WHERE group_id='g'",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn active_goal_does_not_let_another_manager_send_from_the_owners_account() {
    let (file, state, goal) = fixture();
    let c = open_db(file.path()).unwrap();
    c.execute("INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('other','other-admin','test',1,1)",[]).unwrap();
    assert!(advance(&state, &goal.id, Some("other")).is_err());
    assert!(advance(&state, &goal.id, None).is_err());
    assert!(super::in_flight(&c, &goal.id).unwrap().is_none());
    assert!(advance(&state, &goal.id, Some("u-goal")).is_ok());
}

#[test]
fn manual_and_automatic_rounds_share_the_same_database_reservation() {
    let (file, state, goal) = fixture();
    service::apply(
        file.path(),
        &goal.id,
        Some("u-goal"),
        service::Action::Auto(true),
    )
    .unwrap();
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let auto = scope.spawn(|| {
            barrier.wait();
            super::automatic(&state, &goal.id)
        });
        barrier.wait();
        let _queued = advance(&state, &goal.id, Some("u-goal"));
        auto.join().unwrap().unwrap();
    });
    let c = open_db(file.path()).unwrap();
    let queued = super::in_flight(&c, &goal.id).unwrap().unwrap();
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM task_runs WHERE group_id='g'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    service::recover_on_startup(file.path()).unwrap();
    assert!(super::in_flight(&c, &goal.id).unwrap().is_none());
    assert_eq!(
        c.query_row("SELECT status FROM task_runs WHERE id=?1", [queued], |r| {
            r.get::<_, String>(0)
        })
        .unwrap(),
        "cancelled"
    );
    super::automatic(&state, &goal.id).unwrap();
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM task_runs WHERE group_id='g'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn enqueue_rolls_back_visible_message_and_run_if_its_ticket_cannot_be_saved() {
    let (file, state, goal) = fixture();
    let c = open_db(file.path()).unwrap();
    c.execute_batch("CREATE TRIGGER fail_goal BEFORE INSERT ON run_events WHEN NEW.kind='goal_round' BEGIN SELECT RAISE(ABORT,'no'); END").unwrap();
    assert!(advance(&state, &goal.id, Some("u-goal")).is_err());
    assert!(super::in_flight(&c, &goal.id).unwrap().is_none());
    for table in ["messages", "task_runs"] {
        assert_eq!(
            c.query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE group_id='g'"),
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }
}

#[test]
fn independent_goals_stay_unbound_while_bound_rounds_cannot_outlive_a_release() {
    use crate::goals::{CreateGoalInput, GoalStatus};
    use crate::workflow::versions;
    let (file, state, goal) = fixture();
    let c = open_db(file.path()).unwrap();
    versions::ensure_initial(&c, "g").unwrap();
    let version = versions::current(&c, "g").unwrap().unwrap();
    let id = advance(&state, &goal.id, Some("u-goal"))
        .unwrap()
        .in_flight_run_id
        .unwrap();
    assert!(crate::groups::conversation::version(&c, "g", &id)
        .unwrap()
        .is_none());
    service::apply(
        file.path(),
        &goal.id,
        Some("u-goal"),
        service::Action::Abort,
    )
    .unwrap();
    let bound = service::create_as_manager(
        file.path(),
        CreateGoalInput {
            group_id: "g".into(),
            objective: "实施版本".into(),
            version_id: Some(version.clone()),
            budget: None,
            auto_advance: false,
            require_approval_each_round: false,
        },
        "u-goal",
    )
    .unwrap();
    service::apply(
        file.path(),
        &bound.id,
        Some("u-goal"),
        service::Action::Start,
    )
    .unwrap();
    let id = advance(&state, &bound.id, Some("u-goal"))
        .unwrap()
        .in_flight_run_id
        .unwrap();
    assert_eq!(
        crate::groups::conversation::version(&c, "g", &id)
            .unwrap()
            .as_ref(),
        Some(&version)
    );
    assert!(crate::groups::version_binding::ensure_settled(&c, &version).is_err());
    c.execute(
        "UPDATE project_versions SET status='released' WHERE id=?1",
        [&version],
    )
    .unwrap();
    let tx = c.unchecked_transaction().unwrap();
    assert!(!super::ready(&tx, &id).unwrap());
    tx.commit().unwrap();
    let g = service::get_goal(file.path(), &bound.id).unwrap().unwrap();
    assert_eq!(g.status, GoalStatus::Paused);
    assert!(g.in_flight_run_id.is_none());
}
