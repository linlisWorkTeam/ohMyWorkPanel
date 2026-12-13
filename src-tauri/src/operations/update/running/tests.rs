use super::*;
use crate::db::{init_db, open_db};
use std::cell::Cell;

fn fixture() -> (tempfile::NamedTempFile, Connection, Workers) {
    let file = tempfile::NamedTempFile::new().unwrap();
    init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    conn.execute_batch("
 INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES ('g','g','','u','a',1);
 INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
 ('u','g','user','User','','',1), ('a','g','agent','A','','',1);
 INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES
 ('m','g','u',NULL,'request','completed',1), ('out','g','a','run','partial','streaming',1);
 INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,output_message_id,created_at,started_at)
 VALUES('run','g','m','a',0,'running','out',1,100),('wait','g','m','a',0,'queued',NULL,2,NULL);
 ").unwrap();
    (
        file,
        conn,
        Mutex::new(HashMap::from([(
            "run".to_string(),
            Arc::new(AtomicBool::new(false)),
        )])),
    )
}

fn unchanged(c: &Connection, w: &Workers) {
    let s = drain::status(c).unwrap();
    assert!(!s.enabled);
    assert_eq!((s.running, s.queued), (1, 1));
    assert!(!w.lock().unwrap()["run"].load(Ordering::SeqCst));
}

#[test]
fn refusing_or_changing_the_snapshot_cannot_stop_a_worker() {
    let (file, mut c, w) = fixture();
    let result = stop_before_exit(
        &mut c,
        &w,
        |n| {
            assert_eq!(n, 1);
            false
        },
        || panic!(),
        || panic!(),
        Duration::ZERO,
    );
    assert_eq!(result, Ok(false));
    unchanged(&c, &w);
    let other = open_db(file.path()).unwrap();
    let result = stop_before_exit(
        &mut c,
        &w,
        |_| {
            other
                .execute(
                    "UPDATE task_runs SET output_message_id=NULL WHERE id='run'",
                    [],
                )
                .unwrap();
            true
        },
        || panic!(),
        || panic!(),
        Duration::ZERO,
    );
    assert!(result.is_err());
    unchanged(&c, &w);
}

#[test]
fn approval_keeps_waiting_tasks_and_waits_for_worker_exit() {
    let (file, mut c, w) = fixture();
    let other = open_db(file.path()).unwrap();
    let token = w.lock().unwrap()["run"].clone();
    let resumed = Cell::new(false);
    let waited = Cell::new(false);
    let result = stop_before_exit(
        &mut c,
        &w,
        |_| true,
        || {
            assert!(token.load(Ordering::SeqCst));
            let s = drain::status(&other).unwrap();
            assert!(s.enabled);
            assert_eq!((s.running, s.queued), (0, 1));
            let status: String = other
                .query_row("SELECT status FROM messages WHERE id='out'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(status, "cancelled");
            waited.set(true);
            w.lock().unwrap().clear();
        },
        || {
            resumed.set(true);
            Err("installer failed".into())
        },
        Duration::from_secs(1),
    );
    assert_eq!(result, Err("installer failed".to_string()));
    assert!(resumed.get() && waited.get());
    assert!(!drain::is_enabled(&c).unwrap());
}

#[test]
fn rollback_or_existing_drain_never_signals_the_worker() {
    let (_file, mut c, w) = fixture();
    c.execute_batch("CREATE TRIGGER refuse_update_cancel BEFORE UPDATE OF status ON messages WHEN NEW.status='cancelled' BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    let attempt = |c: &mut Connection| {
        stop_before_exit(c, &w, |_| true, || panic!(), || panic!(), Duration::ZERO)
    };
    assert!(attempt(&mut c).is_err());
    unchanged(&c, &w);
    c.execute_batch("DROP TRIGGER refuse_update_cancel;")
        .unwrap();
    drain::set_enabled(&c, true).unwrap();
    assert!(attempt(&mut c).is_err());
    assert!(drain::is_enabled(&c).unwrap());
    assert!(!w.lock().unwrap()["run"].load(Ordering::SeqCst));
}

#[test]
fn lingering_process_blocks_install_and_no_running_tasks_need_no_approval() {
    let (_file, mut c, w) = fixture();
    let timeout = stop_before_exit(
        &mut c,
        &w,
        |_| true,
        || panic!(),
        || panic!(),
        Duration::ZERO,
    );
    assert!(timeout.is_err());
    assert!(!drain::is_enabled(&c).unwrap());
    assert!(w.lock().unwrap()["run"].load(Ordering::SeqCst));
    w.lock().unwrap().clear();
    assert_eq!(
        stop_before_exit(
            &mut c,
            &w,
            |_| panic!(),
            || panic!(),
            || Ok(()),
            Duration::ZERO
        ),
        Ok(true)
    );
    assert!(drain::is_enabled(&c).unwrap());
}

#[test]
fn normal_exit_waits_for_workers_then_restart_keeps_only_waiting_work() {
    let (file, mut c, w) = fixture();
    let token = w.lock().unwrap()["run"].clone();
    let stopped = stop_before_exit(
        &mut c,
        &w,
        |count| count == 1,
        || {
            assert!(token.load(Ordering::SeqCst));
            w.lock().unwrap().clear();
        },
        || Ok(()),
        Duration::from_secs(1),
    );
    assert_eq!(stopped, Ok(true));
    assert!(drain::is_enabled(&c).unwrap());
    drop(c);
    init_db(file.path()).unwrap();
    let c = open_db(file.path()).unwrap();
    let status = drain::status(&c).unwrap();
    assert!(!status.enabled);
    assert_eq!((status.running, status.queued), (0, 1));
    let run: String = c
        .query_row("SELECT status FROM task_runs WHERE id='run'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(run, "cancelled");
}
