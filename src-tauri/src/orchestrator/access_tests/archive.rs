use super::*;
use crate::groups::{lifecycle, queue_lifecycle};

fn legacy(f: &Fixture, work: &str) -> RoadmapOrchestration {
    let path = f.file.path();
    let orch = start_roadmap_item(path, "road", &f.events, f.sched.clone()).unwrap();
    f.c.execute("UPDATE task_runs SET status=?1 WHERE group_id='g'", [work])
        .unwrap();
    f.c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    db::init_db(path).unwrap();
    orch
}

#[test]
fn archive_orchestration_controls_cannot_change_a_legacy_run_or_its_receipt() {
    let f = Fixture::new();
    let path = f.file.path();
    let orch = legacy(&f, "queued");
    let before = f.counts();
    let emitted = f.received.len();
    assert!(belongs(&f.c, &list_orchestrations(&f.c, "g").unwrap()[0]).unwrap());
    f.deny_controls("seed-user-root", &orch.id);
    denied(pause_orchestration(path, &orch.id, &f.events));
    denied(cancel_orchestration(path, &orch.id, &f.events));
    f.c.execute(
        "UPDATE roadmap_orchestrations SET status='paused' WHERE id=?1",
        [&orch.id],
    )
    .unwrap();
    denied(resume_orchestration(
        path,
        &orch.id,
        &f.events,
        f.sched.clone(),
    ));
    denied(start_roadmap_item(path, "road", &f.events, f.sched.clone()));
    denied(f.start("one", "road"));
    assert_eq!(get_orchestration(&f.c, &orch.id).unwrap().status, "paused");
    assert_eq!(before, f.counts());
    assert_eq!(emitted, f.received.len());
    // Another project can still dispatch from the same directory.
    f.start("two", "private").unwrap();
}

#[test]
fn archive_orchestration_final_success_cannot_close_the_last_task_after_restart() {
    let f = Fixture::new();
    let orch = legacy(&f, "completed");
    let run = orch.current_run_id.as_deref().unwrap();
    let before = f.counts();
    let emitted = f.received.len();
    on_run_terminal(f.file.path(), run, true, None, &f.events, f.sched.clone());
    assert!(f
        .c
        .query_row(
            "SELECT t.done=0 AND f.status<>'done' AND r.status='in_progress'
         FROM feature_tasks t JOIN features f ON t.feature_id=f.id
         JOIN roadmap_items r ON f.target_roadmap_item_id=r.id WHERE t.id='first'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    assert_eq!(get_orchestration(&f.c, &orch.id).unwrap().status, "running");
    assert_eq!(before, f.counts());
    assert_eq!(emitted, f.received.len());
}

#[test]
fn archive_orchestration_system_failure_closes_worker_but_leaves_history_unchanged() {
    let mut f = Fixture::new();
    let orch = legacy(&f, "running");
    let run = orch.current_run_id.as_deref().unwrap();
    assert!(queue_lifecycle::fail(&mut f.c, run, "worker exit")
        .unwrap()
        .is_some());
    let before = f.counts();
    let emitted = f.received.len();
    on_run_terminal(
        f.file.path(),
        run,
        false,
        Some("worker exit"),
        &f.events,
        f.sched.clone(),
    );
    assert_eq!(db::get_runs(&f.c, "g").unwrap()[0].status, "failed");
    assert_eq!(get_orchestration(&f.c, &orch.id).unwrap().status, "running");
    assert_eq!(before, f.counts());
    assert_eq!(emitted, f.received.len());
}

#[test]
fn archive_orchestration_requires_confirmed_restore_even_if_worker_already_finished() {
    for status in ["running", "completed"] {
        let mut f = Fixture::new();
        let orch = legacy(&f, status);
        let run = orch.current_run_id.as_deref().unwrap();
        assert!(matches!(
            lifecycle::apply(&f.c, None, "g", false, None),
            Err(lifecycle::Error::Changed)
        ));
        let plan =
            serde_json::to_value(lifecycle::preview(&mut f.c, None, "g", false).unwrap()).unwrap();
        assert_eq!(plan["running"], usize::from(status == "running"));
        assert_eq!(plan["waiting"], usize::from(status == "completed"));
        lifecycle::apply(&f.c, None, "g", false, plan["confirmation"].as_str()).unwrap();
        let before = f.counts();
        let emitted = f.received.len();
        on_run_terminal(f.file.path(), run, true, None, &f.events, f.sched.clone());
        assert_eq!(
            get_orchestration(&f.c, &orch.id).unwrap().status,
            "cancelled"
        );
        let expected = if status == "running" {
            "cancelled"
        } else {
            "completed"
        };
        assert_eq!(db::get_runs(&f.c, "g").unwrap()[0].status, expected);
        assert_eq!(before, f.counts());
        assert_eq!(emitted, f.received.len());
    }
}
