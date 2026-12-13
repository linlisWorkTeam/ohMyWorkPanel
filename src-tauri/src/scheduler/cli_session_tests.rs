//! Exercise real SQLite version, workspace and member changes without calling a CLI.
use crate::db::{self, open_db};
use crate::groups::{conversation::session::simulated, version_binding};
use crate::models::TaskRun;
use rusqlite::{params, Connection};
use tempfile::TempDir;

mod effort;
mod switching;
mod worker_prompts;

fn fixture() -> (TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.sqlite3");
    db::init_db(&path).unwrap();
    let c = open_db(&path).unwrap();
    c.execute("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES('g','Group',?1,'u',1)",[dir.path().to_str().unwrap()]).unwrap();
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
    ('u','g','user','User','','',1),('a','g','agent','Agent','','original role',1),('b','g','agent','B','','',1);
    INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES('a','cursor','ready',1),('b','cursor','ready',1);
    INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at) VALUES
      ('v1','g','One','feature','planning',1,1),('v2','g','Two','feature','planning',2,2);
    INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('m','g','u','hello','completed',1);").unwrap();
    (dir, c)
}

fn run(c: &Connection, agent: &str, version: &str) -> TaskRun {
    let id = db::create_task_run(c, "g", "m", agent, None, 0).unwrap();
    db::insert_run_event(c, &id, "user_dispatch", "{}").unwrap();
    // Simulate switching the selected version without altering historical run bindings.
    c.execute(
        "DELETE FROM app_settings WHERE key IN ('version.readonly.v1','version.readonly.v2')",
        [],
    )
    .unwrap();
    db::set_setting_str(
        c,
        if version == "v1" {
            "version.readonly.v2"
        } else {
            "version.readonly.v1"
        },
        "g",
    )
    .unwrap();
    version_binding::bind(c, &id, version).unwrap();
    let output = db::id();
    c.execute("INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES(?1,'g',?2,?3,'hello','streaming',2)",params![output,agent,id]).unwrap();
    c.execute(
        "UPDATE task_runs SET status='running',output_message_id=?2 WHERE id=?1",
        params![id, output],
    )
    .unwrap();
    c.query_row(
        &format!("{} WHERE id=?1", db::RUN_SELECT),
        [&id],
        db::run_from_row,
    )
    .unwrap()
}

fn complete(c: &Connection, r: &TaskRun, id: &str) {
    simulated(c, r).unwrap().save(c, r, Some(id)).unwrap();
    c.execute(
        "UPDATE task_runs SET status='completed' WHERE id=?1",
        [&r.id],
    )
    .unwrap();
    c.execute(
        "UPDATE messages SET status='completed' WHERE parent_run_id=?1",
        [&r.id],
    )
    .unwrap();
}

#[test]
fn returning_to_a_version_preserves_its_session_after_restart_and_model_or_role_change() {
    let (dir, c) = fixture();
    complete(&c, &run(&c, "a", "v1"), "one");
    let second = run(&c, "a", "v2");
    assert!(simulated(&c, &second).unwrap().id.is_none());
    complete(&c, &second, "two");
    drop(c);
    let c = open_db(&dir.path().join("test.sqlite3")).unwrap();
    db::set_member_model(&c, "a", Some("replacement")).unwrap();
    c.execute(
        "UPDATE members SET role_description='new role' WHERE id='a'",
        [],
    )
    .unwrap();
    for (agent, version, expected) in [
        ("a", "v1", Some("one")),
        ("a", "v2", Some("two")),
        ("b", "v1", None),
    ] {
        let r = run(&c, agent, version);
        assert_eq!(simulated(&c, &r).unwrap().id.as_deref(), expected);
    }
}

#[test]
fn switching_workspace_or_executable_away_and_back_cannot_restore_an_old_cli() {
    for switch in ["group", "member", "executable"] {
        let (dir, c) = fixture();
        let first = dir.path().to_str().unwrap();
        db::set_member_workspace(&c, "a", first).unwrap();
        complete(&c, &run(&c, "a", "v1"), "one");
        let other = tempfile::tempdir().unwrap();
        let second = other.path().to_str().unwrap();
        for path in [second, first] {
            match switch {
                "group" => {
                    db::update_group_workspace(&c, "g", path).unwrap();
                }
                "member" => db::set_member_workspace(&c, "a", path).unwrap(),
                _ => db::set_member_executable(&c, "a", (path != first).then_some(path)).unwrap(),
            }
        }
        let r = run(&c, "a", "v1");
        assert!(simulated(&c, &r).unwrap().id.is_none(), "{switch}");
    }
}

#[test]
fn copying_old_profile_keys_and_id_cannot_select_a_session() {
    let (_dir, c) = fixture();
    let key = "conversation.users.v2.session.[\"g\",\"a\",\"v1\"]";
    let run = run(&c, "a", "v1");
    db::set_cli_session_id(&c, "a", Some("foreign")).unwrap();
    db::set_setting_str(&c, key, "foreign").unwrap();
    db::set_setting_str(&c, &format!("{key}.rules"), "").unwrap();
    assert!(simulated(&c, &run).unwrap().id.is_none());
}

fn status(c: &Connection, r: &TaskRun) -> Option<String> {
    db::get_runs(c, "g")
        .unwrap()
        .into_iter()
        .find(|v| v.id == r.id)
        .unwrap()
        .cli_session
}

#[test]
fn restored_run_without_a_receipt_makes_only_its_own_version_unavailable() {
    let (_dir, c) = fixture();
    let first = run(&c, "a", "v1");
    complete(&c, &first, "cursor-private");
    assert_eq!(status(&c, &first).as_deref(), Some("new"));
    complete(&c, &run(&c, "a", "v2"), "other-private");
    let r = run(&c, "a", "v1");
    let attempt = simulated(&c, &r).unwrap();
    assert_eq!(attempt.id.as_deref(), Some("cursor-private"));
    attempt.save(&c, &r, None).unwrap();
    assert_eq!(status(&c, &r).as_deref(), Some("unavailable"));
    assert!(simulated(&c, &run(&c, "a", "v1")).unwrap().id.is_none());
    assert_eq!(
        simulated(&c, &run(&c, "a", "v2")).unwrap().id.as_deref(),
        Some("other-private")
    );
    for raw in ["cursor-private", "other-private"] {
        assert!(!serde_json::to_string(&db::group_state(&c, "g").unwrap())
            .unwrap()
            .contains(raw));
        let count: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM run_events WHERE instr(payload,?1)>0",
                [raw],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }
}

#[test]
fn a_late_answer_cannot_switch_back_after_directory_change_or_removal() {
    for action in ["workspace", "removal", "cancel"] {
        let (dir, c) = fixture();
        complete(&c, &run(&c, "a", "v1"), "saved");
        complete(&c, &run(&c, "b", "v1"), "other-member");
        let r = run(&c, "a", "v1");
        let pending = simulated(&c, &r).unwrap();
        assert_eq!(pending.id.as_deref(), Some("saved"));
        let another = open_db(&dir.path().join("test.sqlite3")).unwrap();
        match action {
            "workspace" => {
                db::set_member_workspace(&another, "a", "somewhere").unwrap();
                db::set_member_workspace(&another, "a", "").unwrap();
            }
            "removal" => {
                db::hard_delete_member(&another, "g", "a").unwrap();
                assert!(crate::groups::retirement::pending(&another, "a").unwrap());
                // Wait for the last worker to stop before simulating a
                // restored roster. Its old completion must still be ignored.
                db::cancel_run_in_tx(&another, &r.id).unwrap();
                assert!(!crate::groups::retirement::pending(&another, "a").unwrap());
                another
                    .execute(
                        "UPDATE members SET is_active=1,roster_hidden=0 WHERE id='a'",
                        [],
                    )
                    .unwrap();
            }
            _ => {
                db::cancel_run_in_tx(&another, &r.id).unwrap();
            }
        }
        pending.save(&c, &r, Some("saved")).unwrap();
        assert!(status(&c, &r).is_none());
        if action != "cancel" {
            assert!(simulated(&c, &run(&c, "a", "v1")).unwrap().id.is_none());
        }
        assert_eq!(
            simulated(&c, &run(&c, "b", "v1")).unwrap().id.as_deref(),
            Some("other-member")
        );
    }
}

#[test]
fn a_valid_receipt_cannot_be_moved_replayed_or_replaced_by_an_arbitrary_setting() {
    let (_dir, c) = fixture();
    complete(&c, &run(&c, "a", "v1"), "original");
    let r = run(&c, "a", "v1");
    let mut pending = simulated(&c, &r).unwrap();
    assert_eq!(pending.id.as_deref(), Some("original"));
    assert!(pending.invalidate(&c, &r).unwrap());
    assert!(!pending.invalidate(&c, &r).unwrap());
    pending.save(&c, &r, Some("recovered")).unwrap();
    c.execute(
        "UPDATE task_runs SET status='completed' WHERE id=?1",
        [&r.id],
    )
    .unwrap();
    assert_eq!(status(&c, &r).as_deref(), Some("rebuilt"));
    let resumed = run(&c, "a", "v1");
    complete(&c, &resumed, "recovered");
    assert_eq!(status(&c, &resumed).as_deref(), Some("resumed"));
    let collision = run(&c, "b", "v1");
    complete(&c, &collision, "recovered");
    assert_eq!(status(&c, &collision).as_deref(), Some("unavailable"));
    let n=c.execute("UPDATE app_settings SET value=replace(value,'recovered','alien') WHERE key GLOB 'cli.v3.*' AND instr(value,'recovered')>0",[]).unwrap();
    assert_eq!(n, 1);
    assert!(simulated(&c, &run(&c, "a", "v1")).unwrap().id.is_none());
}

#[test]
fn outgoing_handoff_cannot_poison_a_previous_session_while_isolated_input_keeps_it() {
    let (_dir, c) = fixture();
    complete(&c, &run(&c, "a", "v1"), "saved");
    let incoming = run(&c, "a", "v1");
    db::insert_run_event(&c, &incoming.id, "handoff_received", "{}").unwrap();
    assert!(simulated(&c, &incoming).is_none());
    let outgoing = run(&c, "a", "v1");
    let attempt = simulated(&c, &outgoing).unwrap();
    assert_eq!(attempt.id.as_deref(), Some("saved"));
    c.execute(
        "UPDATE messages SET content='!handoff {}' WHERE parent_run_id=?1",
        [&outgoing.id],
    )
    .unwrap();
    attempt.save(&c, &outgoing, Some("saved")).unwrap();
    assert_eq!(status(&c, &outgoing).as_deref(), Some("isolated"));
    assert!(simulated(&c, &run(&c, "a", "v1")).unwrap().id.is_none());
}

#[test]
fn session_retry_requires_an_explicit_missing_error_before_any_effect() {
    use std::sync::atomic::{AtomicBool, AtomicU64};
    let retry =
        |message: &str, session: Option<&str>, cancelled: bool, deltas: u64, evidence: bool| {
            super::may_rebuild(
                message,
                session,
                &AtomicBool::new(cancelled),
                &AtomicU64::new(deltas),
                &AtomicBool::new(evidence),
            )
        };
    let missing = crate::adapters::INVALID_SESSION;
    let id = Some("current");
    assert!(retry(missing, id, false, 0, false));
    for text in [
        "invalid model",
        "session permission denied",
        "chat not found",
        "resume failed",
        "network error",
    ] {
        assert!(!retry(text, id, false, 0, false))
    }
    assert!(!retry(missing, None, false, 0, false));
    assert!(!retry(missing, id, true, 0, false));
    assert!(!retry(missing, id, false, 1, false));
    assert!(!retry(missing, id, false, 0, true));
}

#[test]
fn expired_settings_cannot_revive_an_explicitly_rejected_session() {
    let (_dir, c) = fixture();
    complete(&c, &run(&c, "a", "v1"), "rejected");
    let (key,value):(String,String)=c.query_row(
        "SELECT key,value FROM app_settings WHERE key GLOB 'cli.v3.*' AND instr(value,'rejected')>0",
        [],|row|Ok((row.get(0)?,row.get(1)?))
    ).unwrap();
    let current = run(&c, "a", "v1");
    let mut attempt = simulated(&c, &current).unwrap();
    assert!(attempt.invalidate(&c, &current).unwrap());
    db::set_setting_str(&c, &key, &value).unwrap();
    assert!(simulated(&c, &run(&c, "a", "v1")).unwrap().id.is_none());
}

#[test]
fn manifest_and_directory_identity_are_distinct_even_for_a_shared_cli() {
    use crate::adapters::manifest::{AdapterManifest, SpawnSpec};
    use crate::groups::conversation::session::installation;
    use serde_json::json;
    use std::path::Path;
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let exe = dir.path().join("tool");
    std::fs::write(&exe, "fixture").unwrap();
    let manifest = |argument: &str| {
        let data = json!({"id":"demo","executables":["demo"],"args":[argument,"{prompt}"],
            "stream":"jsonl","resumeFlag":"--session"});
        SpawnSpec::Manifest(serde_json::from_value::<AdapterManifest>(data).unwrap())
    };
    let a = manifest("run");
    let b = manifest("chat");
    let original = installation(dir.path(), &exe, &a).unwrap();
    assert_ne!(installation(other.path(), &exe, &a).unwrap(), original);
    assert_ne!(installation(dir.path(), &exe, &b).unwrap(), original);
    assert!(installation(Path::new("."), &exe, &a).is_none());
    assert!(installation(dir.path(), Path::new("demo"), &a).is_none());
}

#[test]
fn failed_workspace_invalidation_rolls_back_the_path_update() {
    let (dir, c) = fixture();
    complete(&c, &run(&c, "a", "v1"), "working");
    c.execute_batch(
        "CREATE TRIGGER deny_retirement BEFORE DELETE ON app_settings
    WHEN OLD.key GLOB 'cli.v3.*' BEGIN SELECT RAISE(ABORT,'test'); END;",
    )
    .unwrap();
    let other = tempfile::tempdir().unwrap();
    let error = db::update_group_workspace(&c, "g", other.path().to_str().unwrap()).unwrap_err();
    assert!(error.contains("test"), "{error}");
    assert_eq!(
        db::get_group(&c, "g").unwrap().workspace_path,
        dir.path().to_str().unwrap()
    );
    assert_eq!(
        simulated(&c, &run(&c, "a", "v1")).unwrap().id.as_deref(),
        Some("working")
    );
}

#[test]
fn a_switch_retires_all_sessions_and_rebases_members_without_touching_either_directory() {
    let (dir, c) = fixture();
    let dst = tempfile::tempdir().unwrap();
    let before = dir.path().to_str().unwrap();
    let after = dst.path().to_str().unwrap();
    db::set_member_workspace(&c, "a", before).unwrap();
    let a = run(&c, "a", "v1");
    complete(&c, &a, "session-a");
    let b = run(&c, "b", "v2");
    complete(&c, &b, "session-b");
    let legacy = r#"conversation.users.v2.session.["g","a","v1"]"#;
    let peer = r#"conversation.users.v2.session.["gg","a","v1"]"#;
    for key in [legacy, peer] {
        db::set_setting_str(&c, key, "preserved?").unwrap();
    }
    db::set_cli_session_id(&c, "b", Some("old")).unwrap();
    db::update_group_workspace(&c, "g", dir.path().join(".").to_str().unwrap()).unwrap();
    let slots = |db: &Connection| {
        db.query_row(
            "SELECT COUNT(*) FROM app_settings s WHERE s.key IN
             (SELECT json_extract(payload,'$.slot') FROM run_events WHERE kind='cli_session_bound')",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
    };
    assert_eq!(slots(&c), 2);
    db::update_group_workspace(&c, "g", after).unwrap();
    drop(c);
    let c = open_db(&dir.path().join("test.sqlite3")).unwrap();
    assert_eq!(
        std::path::Path::new(&db::get_member(&c, "a").unwrap().workspace_path.unwrap())
            .canonicalize()
            .unwrap(),
        dst.path().canonicalize().unwrap()
    );
    assert_eq!(db::get_runs(&c, "g").unwrap().len(), 2);
    assert!(db::get_cli_session_id(&c, "b").unwrap().is_none());
    assert_eq!(slots(&c), 0);
    for (agent, version) in [("a", "v1"), ("b", "v2")] {
        let task = run(&c, agent, version);
        assert!(simulated(&c, &task).unwrap().id.is_none());
        complete(&c, &task, "new");
    }
    let count = |k: &str| {
        c.query_row("SELECT COUNT(*) FROM app_settings WHERE key=?1", [k], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    assert_eq!((count(legacy), count(peer)), (0, 1));
    assert_eq!(dst.path().read_dir().unwrap().count(), 0);
}

#[test]
fn a_running_task_pins_its_workspace_until_completion() {
    let (dir, c) = fixture();
    let dst = tempfile::tempdir().unwrap();
    let a = run(&c, "a", "v1");
    let change = || db::update_group_workspace(&c, "g", dst.path().to_str().unwrap());
    assert!(change().is_err());
    assert_eq!(
        db::get_group(&c, "g").unwrap().workspace_path,
        dir.path().to_str().unwrap()
    );
    complete(&c, &a, "done");
    change().unwrap();
}

#[test]
fn manager_handoff_is_bound_to_the_first_direct_dispatch_of_a_single_term() {
    use crate::groups::admin::{self, transfer};
    let (_dir, mut c) = fixture();
    c.execute_batch("UPDATE groups SET group_kind='project',admin_member_id='a' WHERE id='g';")
        .unwrap();
    admin::set(&c, "g", Some("b")).unwrap();
    db::set_setting_str(&c, "version.readonly.v2", "g").unwrap();
    let dispatch = |db: &mut Connection, member: &str| {
        let id = db::create_task_run(db, "g", "m", member, None, 0).unwrap();
        db::insert_run_event(db, &id, "user_dispatch", "{}").unwrap();
        version_binding::bind(db, &id, "v1").unwrap();
        assert_eq!(super::claim_next_run(db, "g").unwrap().unwrap().0, id);
        db::get_runs(db, "g")
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
    };
    let finish = |db: &Connection, run: &TaskRun| {
        assert_eq!(
            db.execute(
                "UPDATE task_runs SET status='completed' WHERE status='running' AND id=?1",
                [&run.id]
            )
            .unwrap(),
            1
        );
        assert_eq!(
            db.execute(
                "UPDATE messages SET status='completed' WHERE parent_run_id=?1",
                [&run.id]
            )
            .unwrap(),
            1
        );
    };
    let a = dispatch(&mut c, "a");
    assert!(transfer::input(&c, &a).unwrap().is_none());
    finish(&c, &a);
    let b = dispatch(&mut c, "b");
    let text = transfer::input(&c, &b).unwrap().unwrap();
    for field in [
        "progress",
        "pending",
        "versions",
        "goals",
        "decisions",
        "memory",
    ] {
        assert!(text.contains(field), "{field}");
    }
    finish(&c, &b);
    let second = dispatch(&mut c, "b");
    assert!(transfer::input(&c, &second).unwrap().is_none());
    finish(&c, &second);
    admin::set(&c, "g", Some("a")).unwrap();
    let again = dispatch(&mut c, "a");
    assert!(transfer::input(&c, &again).unwrap().is_some());
    admin::set(&c, "g", Some("b")).unwrap();
    admin::set(&c, "g", Some("a")).unwrap();
    assert!(transfer::input(&c, &again).unwrap().is_none());
}
