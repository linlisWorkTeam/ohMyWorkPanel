use super::{inspect, terminate};
use crate::{
    db,
    goals::{self, Goal, GoalStatus},
    groups::{completion, queue_lifecycle},
};
use rusqlite::{params, Connection};
use tempfile::NamedTempFile;

fn fixture() -> (NamedTempFile, Connection) {
    let f = NamedTempFile::new().unwrap();
    db::init_db(f.path()).unwrap();
    let c = db::open_db(f.path()).unwrap();
    c.execute_batch(
       "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
          VALUES('g','G','same','u','a',1),('h','H','same','v','b',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
          VALUES('u','g','user','U','','',1),('v','h','user','V','','',1),
                ('a','g','agent','A','','',1),('b','h','agent','B','','',1);
        INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES
          ('root','g','u',NULL,'keep','completed',1),('peer','h','v',NULL,'keep','completed',1),
          ('stream','g','a','run','partial','streaming',1),('done','g','a','review','result','completed',1);
        INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,status,output_message_id,review_status,created_at)
          VALUES('run','g','root','a','running','stream',NULL,1),
                ('queue','g','root','a','queued',NULL,NULL,1),
                ('review','g','root','a','awaiting_review','done','pending',1),
                ('failed','g','root','a','failed',NULL,NULL,1),
                ('past','g','root','a','completed',NULL,NULL,1),
                ('other','h','peer','b','running',NULL,NULL,1);"
    ).unwrap();
    db::insert_run_event(&c, "run", "user_dispatch", "{}").unwrap();
    db::insert_run_event(&c, "failed", "user_dispatch", "{}").unwrap();
    db::insert_run_event(&c, "failed", "queue_pending", "{}").unwrap();
    (f, c)
}

fn goal(c: &Connection, id: &str, status: GoalStatus) {
    let mut g = Goal::new(id, "g", "test", Default::default(), 1);
    g.status = status;
    g.generation = "first".into();
    goals::store::create_conn(c, &g).unwrap();
}

fn status(c: &Connection, id: &str) -> String {
    c.query_row("SELECT status FROM task_runs WHERE id=?1", [id], |r| {
        r.get(0)
    })
    .unwrap()
}

#[test]
fn cancels_local_live_work_closes_pending_decisions_and_ignores_late_callbacks() {
    let (file, mut c) = fixture();
    let tx = c.transaction().unwrap();
    let work = inspect(&tx, "g").unwrap();
    assert_eq!(work.running, ["run"]);
    assert_eq!(work.queued, ["queue"]);
    assert_eq!(work.waiting, ["failed", "review"]);
    terminate(&tx, "g", &work).unwrap();
    tx.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    tx.commit().unwrap();
    assert!(completion::finish(&mut c, "run").unwrap().is_none());
    assert!(queue_lifecycle::fail(&mut c, "run", "late")
        .unwrap()
        .is_none());
    for id in ["run", "queue", "review"] {
        assert_eq!(status(&c, id), "cancelled");
    }
    assert_eq!(status(&c, "other"), "running");
    assert_eq!(status(&c, "failed"), "failed");
    assert_eq!(status(&c, "past"), "completed");
    assert!(c
        .query_row(
            "SELECT status='cancelled' AND content='partial' FROM messages WHERE id='stream'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    assert!(c
        .query_row(
            "SELECT status='completed' AND content='result' FROM messages WHERE id='done'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    drop(c);
    db::init_db(file.path()).unwrap();
    let mut c = db::open_db(file.path()).unwrap();
    let tx = c.transaction().unwrap();
    let next = inspect(&tx, "g").unwrap();
    assert!(next.waiting.is_empty() && next.running.is_empty() && next.queued.is_empty());
    assert_eq!(status(&tx, "queue"), "cancelled");
    assert_eq!(status(&tx, "run"), "cancelled");
}

#[test]
fn active_goal_generations_and_prior_archive_leftovers_require_a_new_snapshot() {
    let (_f, mut c) = fixture();
    for (id, s) in [
        ("one", GoalStatus::Active),
        ("two", GoalStatus::AwaitingAcceptance),
        ("three", GoalStatus::AwaitingApproval),
        ("four", GoalStatus::Paused),
        ("five", GoalStatus::Draft),
    ] {
        goal(&c, id, s);
    }
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    db::set_setting_str(&c, "goal.inflight.four", "run").unwrap();
    assert!(goals::store::list_active_goals(_f.path())
        .unwrap()
        .is_empty());
    goals::service::recover_on_startup(_f.path()).unwrap();
    let tx = c.transaction().unwrap();
    let stale = inspect(&tx, "g").unwrap();
    assert_eq!(stale.goals, ["one", "three", "two"]);
    let mut g = goals::store::load_goal_conn(&tx, "one").unwrap().unwrap();
    g.generation = "second".into();
    goals::store::save_goal_conn(&tx, &g).unwrap();
    let fresh = inspect(&tx, "g").unwrap();
    assert_ne!(
        serde_json::to_string(&stale).unwrap(),
        serde_json::to_string(&fresh).unwrap()
    );
    assert!(terminate(&tx, "g", &stale).is_err());
    terminate(&tx, "g", &fresh).unwrap();
    assert!(inspect(&tx, "g").unwrap().goals.is_empty());
    for id in ["one", "two", "three"] {
        let ended = goals::store::load_goal_conn(&tx, id).unwrap().unwrap();
        assert_eq!(ended.status, GoalStatus::Aborted);
        assert_ne!(ended.generation, "first");
    }
    assert_eq!(
        goals::store::load_goal_conn(&tx, "four")
            .unwrap()
            .unwrap()
            .status,
        GoalStatus::Paused
    );
    assert!(db::get_setting_str(&tx, "goal.inflight.four")
        .unwrap()
        .is_none());
    assert_eq!(
        goals::store::load_goal_conn(&tx, "five")
            .unwrap()
            .unwrap()
            .status,
        GoalStatus::Draft
    );
    assert_eq!(status(&tx, "run"), "cancelled");
}

#[test]
fn cancellation_failure_never_partially_retires_a_goal_or_its_group() {
    let (_f, mut c) = fixture();
    goal(&c, "one", GoalStatus::Active);
    c.execute_batch(
        "CREATE TRIGGER fail_event BEFORE INSERT ON run_events WHEN NEW.kind='cancelled'
                      BEGIN SELECT RAISE(ABORT,'test failure'); END;",
    )
    .unwrap();
    let tx = c.transaction().unwrap();
    let work = inspect(&tx, "g").unwrap();
    assert!(terminate(&tx, "g", &work).is_err());
    tx.rollback().unwrap();
    assert_eq!(
        goals::store::load_goal_conn(&c, "one")
            .unwrap()
            .unwrap()
            .status,
        GoalStatus::Active
    );
    assert_eq!(status(&c, "run"), "running");
    assert_eq!(status(&c, "review"), "awaiting_review");
    assert_eq!(status(&c, "queue"), "queued");
}

#[test]
fn pending_git_release_blocks_the_whole_transition_but_only_in_its_group() {
    let (_f, mut c) = fixture();
    c.execute_batch(
        "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
                     VALUES('v','g','v1','draft','planning',1,1);",
    )
    .unwrap();
    let tx = c.transaction().unwrap();
    for value in [r#"{"status":"pending"}"#, "corrupt"] {
        db::set_setting_str(&tx, "version.git-release.operation.v", value).unwrap();
        let work = inspect(&tx, "g").unwrap();
        assert!(work
            .blocked_reason
            .as_deref()
            .is_some_and(|s| s.contains("Git")));
        assert_eq!(work.running, ["run"]);
        assert!(terminate(&tx, "g", &work).is_err());
        assert!(inspect(&tx, "h").unwrap().blocked_reason.is_none());
        assert_eq!(status(&tx, "run"), "running");
    }
}

#[test]
fn stale_assignment_or_missing_group_never_retires_work_in_another_group() {
    let (_f, mut c) = fixture();
    let tx = c.transaction().unwrap();
    let before = inspect(&tx, "g").unwrap();
    db::insert_run_event(
        &tx,
        "queue",
        "queue_instruction",
        r#"{"instruction":"change"}"#,
    )
    .unwrap();
    assert_ne!(before, inspect(&tx, "g").unwrap());
    assert!(terminate(&tx, "g", &before).is_err());
    assert!(terminate(&tx, "h", &before).is_err());
    assert_eq!(status(&tx, "other"), "running");
    tx.execute(
        "UPDATE task_runs SET output_message_id=?1 WHERE id='run'",
        params!["peer"],
    )
    .unwrap();
    let next = inspect(&tx, "g").unwrap();
    terminate(&tx, "g", &next).unwrap();
    assert_eq!(status(&tx, "other"), "running");
    assert!(tx
        .query_row(
            "SELECT status='completed' FROM messages WHERE id='peer'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}

#[test]
fn switching_workspaces_checks_unresolved_git_operations_in_its_own_group() {
    let (_f, c) = fixture();
    c.execute_batch(
        "UPDATE task_runs SET status='completed' WHERE status='running';
         INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
                     VALUES('v','g','v1','draft','planning',1,1);",
    )
    .unwrap();
    super::before_workspace_switch(&c, "g").unwrap();
    for value in [r#"{"status":"pending"}"#, "corrupt"] {
        db::set_setting_str(&c, "version.git-release.operation.v", value).unwrap();
        assert!(super::before_workspace_switch(&c, "g").is_err());
        super::before_workspace_switch(&c, "h").unwrap();
        assert_eq!(status(&c, "queue"), "queued");
    }
}
