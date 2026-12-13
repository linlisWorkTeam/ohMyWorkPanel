use super::*;
use crate::db;
use tempfile::NamedTempFile;

mod archive;

struct Fixture {
    file: NamedTempFile,
    c: Connection,
    events: broadcast::Sender<String>,
    received: broadcast::Receiver<String>,
    sched: SchedulerState,
}

impl Fixture {
    fn new() -> Self {
        let file = NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let c = open_db(file.path()).unwrap();
        c.execute_batch(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES
               ('one','one','!',1,0),('two','two','!',1,0);
             INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,group_kind,created_at)
             VALUES ('g','Team','shared','owner','agent','project',1),
                    ('p','Private','shared','other','secret','project',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
             VALUES ('owner','g','user','Owner','','',1,'one'), ('guest','g','user','Guest','','',1,'two'),
                    ('agent','g','agent','Agent','','',1,NULL),('other','p','user','Other','','',1,'two'),
                    ('secret','p','agent','Private Agent','','',1,NULL);
             INSERT INTO roadmap_items(id,group_id,title,created_at)
             VALUES ('road','g','Launch',1),('private','p','PRIVATE ROADMAP',1);
             INSERT INTO features(id,group_id,title,assignee_member_id,target_roadmap_item_id,created_at,updated_at)
             VALUES ('feature','g','Change','agent','road',1,1),('foreign','p','PRIVATE FEATURE','secret','private',1,1);
             INSERT INTO feature_tasks(id,feature_id,title,created_at)
             VALUES ('first','feature','Work',1),('foreign-task','foreign','PRIVATE TASK',1);"
        ).unwrap();
        let (events, received) = broadcast::channel(32);
        let sched = SchedulerState {
            db_path: file.path().into(),
            event_sender: crate::event_sender::EventSender::Web(events.clone()),
            cancellations: Default::default(),
            scheduling_groups: Default::default(),
            live_sessions: Default::default(),
        };
        // Let the real scheduler observe an occupied group. No model runs here.
        sched
            .scheduling_groups
            .lock()
            .unwrap()
            .extend(["g".into(), "p".into()]);
        Self {
            file,
            c,
            events,
            received,
            sched,
        }
    }
    fn start(&self, who: &str, item: &str) -> AppResult<RoadmapOrchestration> {
        start_roadmap_item_web(
            self.file.path(),
            item,
            &self.events,
            self.sched.clone(),
            who,
        )
    }
    fn counts(&self) -> (i64, i64, i64, i64, i64) {
        self.c
            .query_row(
                "SELECT (SELECT count(*) FROM messages),(SELECT count(*) FROM mentions),
            (SELECT count(*) FROM task_runs),(SELECT count(*) FROM run_events),
            (SELECT count(*) FROM roadmap_orchestrations)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap()
    }
    fn deny_controls(&self, who: &str, id: &str) {
        let old = self.counts();
        let events = self.received.len();
        let state = get_orchestration(&self.c, id).unwrap();
        denied(pause_orchestration_web(
            self.file.path(),
            id,
            &self.events,
            who,
        ));
        denied(resume_orchestration_web(
            self.file.path(),
            id,
            &self.events,
            self.sched.clone(),
            who,
        ));
        denied(cancel_orchestration_web(
            self.file.path(),
            id,
            &self.events,
            who,
        ));
        let after = get_orchestration(&self.c, id).unwrap();
        assert_eq!(after.status, state.status);
        assert_eq!(after.current_run_id, state.current_run_id);
        assert_eq!(self.counts(), old);
        assert_eq!(self.received.len(), events);
    }
}
fn denied(result: AppResult<RoadmapOrchestration>) {
    let msg = result.unwrap_err();
    assert!(msg.contains("无权") && !msg.contains("PRIVATE"));
}

#[test]
fn only_current_manager_controls_the_stored_project_even_in_shared_directory() {
    let f = Fixture::new();
    let initial = f.counts();
    denied(f.start("two", "road"));
    denied(f.start("one", "private"));
    assert_eq!(initial, f.counts());
    assert!(f.received.is_empty());
    let orch = f.start("one", "road").unwrap();
    assert!(belongs(&f.c, &orch).unwrap());
    assert_eq!(f.received.len(), 1);
    f.deny_controls("two", &orch.id);
    let path = f.file.path();
    pause_orchestration_web(path, &orch.id, &f.events, "one").unwrap();
    f.c.execute("UPDATE members SET is_active=0 WHERE id='owner'", [])
        .unwrap();
    denied(f.start("one", "road"));
    f.deny_controls("one", &orch.id);
    f.c.execute("UPDATE members SET is_active=1 WHERE id='owner'", [])
        .unwrap();
    f.c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    f.deny_controls("seed-user-root", &orch.id);
    f.c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    let restored =
        resume_orchestration_web(path, &orch.id, &f.events, f.sched.clone(), "seed-user-root")
            .unwrap();
    assert_eq!(orch.current_run_id, restored.current_run_id);
    cancel_orchestration_web(path, &orch.id, &f.events, "seed-user-root").unwrap();
}

#[test]
fn rollback_keeps_no_partial_roadmap_or_dispatch_after_failed_enqueue() {
    let f = Fixture::new();
    f.c.execute_batch("CREATE TRIGGER abort_run BEFORE INSERT ON task_runs BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    let initial = f.counts();
    assert!(start_roadmap_item(f.file.path(), "road", &f.events, f.sched.clone()).is_err());
    assert_eq!(f.counts(), initial);
    assert!(f.received.is_empty());
    assert!(f
        .c
        .query_row(
            "SELECT status='backlog' FROM roadmap_items WHERE id='road'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}

#[test]
fn paused_live_work_is_not_queued_twice_even_through_start() {
    let f = Fixture::new();
    let path = f.file.path();
    let orch = start_roadmap_item(path, "road", &f.events, f.sched.clone()).unwrap();
    let initial = f.counts();
    for status in ["queued", "running"] {
        f.c.execute(
            "UPDATE task_runs SET status=?1 WHERE group_id='g'",
            [status],
        )
        .unwrap();
        pause_orchestration(path, &orch.id, &f.events).unwrap();
        let restored = start_roadmap_item(path, "road", &f.events, f.sched.clone()).unwrap();
        assert_eq!(orch.current_run_id, restored.current_run_id);
        assert_eq!(f.counts(), initial);
    }
}

#[test]
fn paused_task_completed_before_resume_is_counted_once() {
    let f = Fixture::new();
    let orch = f.start("one", "road").unwrap();
    let run = orch.current_run_id.as_deref().unwrap();
    pause_orchestration_web(f.file.path(), &orch.id, &f.events, "one").unwrap();
    f.c.execute("UPDATE task_runs SET status='completed' WHERE id=?1", [run])
        .unwrap();
    on_run_terminal(f.file.path(), run, true, None, &f.events, f.sched.clone());
    let before = f.counts();
    let restored = f.start("one", "road").unwrap();
    assert_eq!(restored.status, "completed");
    assert_eq!(restored.current_run_id, None);
    assert_eq!(before, f.counts());
}

#[test]
fn automatic_chaining_after_restart_rechecks_the_original_web_manager() {
    let f = Fixture::new();
    f.c.execute("INSERT INTO feature_tasks(id,feature_id,title,created_at) VALUES('second','feature','Next',2)",[]).unwrap();
    let orch = f.start("one", "road").unwrap();
    let initial = f.counts();
    let run = orch.current_run_id.as_deref().unwrap();
    let path = f.file.path();
    db::init_db(path).unwrap();
    f.c.execute("UPDATE groups SET owner_member_id='guest' WHERE id='g'", [])
        .unwrap();
    f.c.execute("UPDATE task_runs SET status='completed' WHERE id=?1", [run])
        .unwrap();
    on_run_terminal(path, run, true, None, &f.events, f.sched.clone());
    assert_eq!(initial, f.counts());
    assert_eq!(f.received.len(), 1);
    assert!(f
        .c
        .query_row(
            "SELECT done=0 FROM feature_tasks WHERE id='first'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());

    // A manager taking responsibility explicitly may continue. A delayed
    // completion of the previous task cannot advance the new one.
    pause_orchestration_web(path, &orch.id, &f.events, "two").unwrap();
    let next = resume_orchestration_web(path, &orch.id, &f.events, f.sched.clone(), "two").unwrap();
    assert_eq!(next.cursor_task_id.as_deref(), Some("second"));
    let next_run = next.current_run_id.unwrap();
    let before = f.counts();
    on_run_terminal(path, run, true, None, &f.events, f.sched.clone());
    assert_eq!(before, f.counts());
    f.c.execute(
        "UPDATE task_runs SET status='failed' WHERE id=?1",
        [&next_run],
    )
    .unwrap();
    on_run_terminal(path, &next_run, false, None, &f.events, f.sched.clone());
    assert_eq!(get_orchestration(&f.c, &orch.id).unwrap().status, "failed");
    let retry = f.start("two", "road").unwrap().current_run_id.unwrap();
    assert_ne!(retry, next_run);
    f.c.execute(
        "UPDATE task_runs SET status='completed' WHERE id=?1",
        [&retry],
    )
    .unwrap();
    on_run_terminal(path, &retry, true, None, &f.events, f.sched.clone());
    assert_eq!(
        get_orchestration(&f.c, &orch.id).unwrap().status,
        "completed"
    );
    assert_eq!(
        f.c.query_row("SELECT sum(done) FROM feature_tasks", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        f.c.query_row(
            "SELECT count(*) FROM messages WHERE content LIKE '%PRIVATE%'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn a_foreign_or_hidden_assignee_fails_before_creating_any_rows() {
    let f = Fixture::new();
    let initial = f.counts();
    f.c.execute(
        "UPDATE features SET assignee_member_id='secret' WHERE id='feature'",
        [],
    )
    .unwrap();
    denied(f.start("one", "road"));
    f.c.execute(
        "UPDATE features SET assignee_member_id='agent' WHERE id='feature'",
        [],
    )
    .unwrap();
    f.c.execute("UPDATE members SET roster_hidden=1 WHERE id='agent'", [])
        .unwrap();
    denied(f.start("seed-user-root", "road"));
    assert_eq!(f.counts(), initial);
    assert!(f.received.is_empty());
}

#[test]
fn legacy_cross_group_links_cannot_be_read_or_controlled_or_advance_foreign_task() {
    let f = Fixture::new();
    let path = f.file.path();
    let orch = start_roadmap_item(path, "road", &f.events, f.sched.clone()).unwrap();
    let run = orch.current_run_id.unwrap();
    f.c.execute(
        "UPDATE task_runs SET status='completed' WHERE id=?1",
        [&run],
    )
    .unwrap();
    let original = f.counts();
    for change in [
        "UPDATE roadmap_orchestrations SET cursor_task_id='foreign-task'",
        "UPDATE roadmap_orchestrations SET cursor_feature_id='foreign'",
        "UPDATE roadmap_orchestrations SET roadmap_item_id='private'",
        "UPDATE roadmap_orchestrations SET group_id='p'",
        "UPDATE features SET assignee_member_id='secret' WHERE id='feature'",
        "UPDATE members SET roster_hidden=1 WHERE id='agent'",
        "UPDATE task_runs SET group_id='p'",
        "UPDATE messages SET group_id='p' WHERE group_id='g'",
    ] {
        f.c.execute_batch("SAVEPOINT fault").unwrap();
        f.c.execute(change, []).unwrap();
        let bad = get_orchestration(&f.c, &orch.id).unwrap();
        assert!(!belongs(&f.c, &bad).unwrap(), "{change}");
        f.c.execute_batch("ROLLBACK TO fault; RELEASE fault")
            .unwrap();
    }
    f.c.execute(
        "UPDATE roadmap_orchestrations SET cursor_task_id='foreign-task',error_message='PRIVATE'",
        [],
    )
    .unwrap();
    f.deny_controls("seed-user-root", &orch.id);
    denied(f.start("one", "road"));
    on_run_terminal(path, &run, true, None, &f.events, f.sched.clone());
    assert_eq!(f.counts(), original);
    assert_eq!(f.received.len(), 1);
    assert_eq!(
        f.c.query_row("SELECT sum(done) FROM feature_tasks", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn restart_without_dispatch_marker_pauses_running_orchestration_until_a_manager_resumes() {
    let f = Fixture::new();
    let orch = f.start("one", "road").unwrap();
    let first = orch.current_run_id.as_deref().unwrap();
    f.c.execute(
        "UPDATE task_runs SET status='running',started_at=2 WHERE id=?1",
        [first],
    )
    .unwrap();
    let path = f.file.path();
    let before = f.counts().2;
    for _ in 0..2 {
        db::init_db(path).unwrap();
        let current = get_orchestration(&f.c, &orch.id).unwrap();
        assert_eq!(current.status, "paused");
        assert_eq!(current.current_run_id.as_deref(), Some(first));
        assert_eq!(f.counts().2, before);
    }
    denied(resume_orchestration_web(
        path,
        &orch.id,
        &f.events,
        f.sched.clone(),
        "two",
    ));
    let next = resume_orchestration_web(path, &orch.id, &f.events, f.sched.clone(), "one").unwrap();
    assert_eq!(next.status, "running");
    assert_ne!(next.current_run_id.as_deref(), Some(first));
    assert_eq!(f.counts().2, before + 1);
}
