use super::*;
use crate::{db, operations::release_drain};
use std::time::Duration;

fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("panel.sqlite3");
    let program = dir.path().join("panel.exe");
    fs::write(&program, b"previous desktop").unwrap();
    db::init_db(&db).unwrap();
    let c = db::open_db(&db).unwrap();
    c.execute_batch("
       PRAGMA wal_autocheckpoint=0;
       PRAGMA wal_checkpoint(TRUNCATE);
       INSERT INTO users(id,username,password_hash,created_at) VALUES ('user-1','example','fake-test-hash',1);
       INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES ('g','Group','','u','a',1);
       INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
          ('u','g','user','Owner','','',1), ('a','g','agent','Agent','','',1);
       INSERT INTO agent_profiles(member_id,adapter,cli_session_id,updated_at) VALUES ('a','codex','session-1',1);
       INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES ('m','g','u','hello','completed',1);
       INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at) VALUES ('r','g','m','a',0,'queued',1);
       INSERT INTO run_events(rowid,id,run_id,kind,payload,seq,created_at) VALUES (9001,'event','r','fixture','{}',1,1);
       INSERT INTO goals(id,group_id,objective,status,budget_json,created_at) VALUES ('goal','g','Objective','paused','{}',1);
       INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at) VALUES ('v','g','V','feature','draft',1,1);
       INSERT INTO roadmap_items(id,group_id,title,created_at) VALUES ('road','g','Road',1);
       INSERT INTO waves(id,group_id,version_id,idx,title,status,created_at,updated_at) VALUES ('w','g','v',1,'Wave','draft',1,1);
       INSERT INTO experiences(id,group_id,source_member_id,title,content,created_at,updated_at) VALUES ('mem','g','a','title','memory',1,1);
       INSERT INTO app_settings(key,value) VALUES ('sample-pref','dark');
    ").unwrap();
    release_drain::set_enabled(&c, true).unwrap();
    c.busy_timeout(Duration::ZERO).unwrap();
    (dir, db, program, c)
}

#[test]
fn checkpoint_includes_wal_and_releases_the_write_lock_after_failure() {
    let (_dir, db, exe, c) = fixture();
    fs::write(db.with_extension("key"), [7; 32]).unwrap();
    let checkpoint = Checkpoint::capture(&db, &exe).unwrap();
    let root = checkpoint.directory.path().to_owned();
    let copy = Connection::open_with_flags(
        root.join(DATABASE),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    for (table, condition) in [
        (
            "users",
            "username='example' AND password_hash='fake-test-hash'",
        ),
        ("groups", "name='Group'"),
        ("members", "group_id='g' AND id='a'"),
        (
            "agent_profiles",
            "adapter='codex' AND cli_session_id='session-1'",
        ),
        ("messages", "id='m' AND content='hello'"),
        ("task_runs", "id='r' AND status='queued'"),
        ("run_events", "rowid=9001 AND run_id='r'"),
        ("goals", "id='goal' AND objective='Objective'"),
        ("project_versions", "id='v'"),
        ("roadmap_items", "id='road'"),
        ("waves", "version_id='v' AND id='w'"),
        ("experiences", "content='memory'"),
        ("app_settings", "key='sample-pref' AND value='dark'"),
    ] {
        let sql = format!("SELECT count(*) FROM {table} WHERE {condition}");
        assert_eq!(
            copy.query_row(&sql, [], |r| r.get::<_, i64>(0)).unwrap(),
            1,
            "{table}"
        );
    }
    assert!(c
        .execute(
            "UPDATE app_settings SET value='light' WHERE key='sample-pref'",
            []
        )
        .is_err());
    assert_eq!(fs::read(root.join(KEY)).unwrap(), [7; 32]);
    assert_eq!(fs::read(root.join(PROGRAM)).unwrap(), b"previous desktop");
    drop(copy);
    drop(checkpoint);
    assert!(!root.exists());
    assert_eq!(
        c.execute(
            "UPDATE app_settings SET value='light' WHERE key='sample-pref'",
            []
        )
        .unwrap(),
        1
    );
}

#[test]
fn checkpoint_denies_incomplete_or_modified_backups() {
    let (_dir, db, exe, c) = fixture();
    fs::write(db.with_extension("key"), b"bad").unwrap();
    assert!(Checkpoint::capture(&db, &exe).is_err());
    fs::remove_file(db.with_extension("key")).unwrap();
    let checkpoint = Checkpoint::capture(&db, &exe).unwrap();
    let root = checkpoint.persist();
    assert!(validate(&root).is_ok());
    fs::write(root.join(PROGRAM), b"modified desktop").unwrap();
    assert!(validate(&root).is_err());
    release_drain::set_enabled(&c, false).unwrap();
    assert!(Checkpoint::capture(&db, &exe).is_err());
}

#[test]
fn failed_install_rolls_back_partial_program_and_key() {
    let (_dir, db, exe, c) = fixture();
    let key = db.with_extension("key");
    fs::write(&key, [7; 32]).unwrap();
    let checkpoint = Checkpoint::capture(&db, &exe).unwrap();
    let root = checkpoint.directory.path().to_owned();
    drop(c);
    let install = || {
        fs::write(&exe, b"partial").unwrap();
        fs::write(&key, [8; 32]).unwrap();
        false
    };
    assert_eq!(
        checkpoint.attempt(&db, &exe, install).unwrap(),
        recover::Outcome::RolledBack
    );
    assert_eq!(fs::read(&exe).unwrap(), b"previous desktop");
    assert_eq!(fs::read(key).unwrap(), [7; 32]);
    validate(&root).unwrap();
}

#[test]
fn require_updated_program_and_original_data_even_after_success_exit() {
    for (changed, extra_key) in [(false, false), (true, false), (true, true)] {
        let (_dir, db, exe, c) = fixture();
        let checkpoint = Checkpoint::capture(&db, &exe).unwrap();
        let result = checkpoint
            .attempt(&db, &exe, || {
                assert!(c.execute("DELETE FROM users", []).is_err());
                if changed {
                    fs::write(&exe, b"new desktop").unwrap();
                }
                if extra_key {
                    fs::write(db.with_extension("key"), [4; 32]).unwrap();
                }
                true
            })
            .unwrap();
        assert_eq!(result == recover::Outcome::Installed, changed && !extra_key);
        assert!(!db.with_extension("key").exists());
        if result == recover::Outcome::RolledBack {
            assert_eq!(fs::read(&exe).unwrap(), b"previous desktop");
        }
    }
}

#[test]
fn refuse_damaged_checkpoint_before_install_or_rollback() {
    let (_dir, db, exe, _c) = fixture();
    let checkpoint = Checkpoint::capture(&db, &exe).unwrap();
    let backup = checkpoint.directory.path().join(PROGRAM);
    assert!(checkpoint
        .attempt(&db, &exe, || {
            fs::write(&exe, b"changed").unwrap();
            fs::write(&backup, b"corrupt").unwrap();
            false
        })
        .is_err());
    assert_eq!(fs::read(&exe).unwrap(), b"changed");
    assert!(checkpoint
        .attempt(&db, &exe, || panic!("must not run"))
        .is_err());
    assert!(checkpoint.persist().join(DATABASE).is_file());
}

#[test]
fn restore_existing_database_through_sqlite_and_verify_rows() {
    let (_dir, db, exe, c) = fixture();
    let root = Checkpoint::capture(&db, &exe).unwrap().persist();
    let original = inventory(&root).unwrap();
    c.execute("UPDATE messages SET content='damaged'", [])
        .unwrap();
    assert!(!recover::matches_db(&db, &root, &original).unwrap());
    recover::restore_db(&db, &root, &original).unwrap();
    assert_eq!(
        c.query_row("SELECT content FROM messages", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "hello"
    );
    assert_eq!(
        c.query_row("SELECT rowid FROM run_events", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        9001
    );
}

#[test]
fn handles_missing_program_after_false_success() {
    let (_dir, db, exe, _c) = fixture();
    let key = db.with_extension("key");
    fs::write(&key, [1u8; 32]).unwrap();
    let old = fs::read(&exe).unwrap();
    let checkpoint = Checkpoint::capture(&db, &exe).unwrap();
    let result = checkpoint.attempt(&db, &exe, || {
        fs::write(&key, [2u8; 32]).unwrap();
        fs::remove_file(&exe).unwrap();
        true
    });

    let outcome = result.expect("attempt should succeed");
    assert_eq!(outcome, recover::Outcome::RolledBack);
    assert_eq!(fs::read(&key).unwrap(), [1u8; 32]);
    assert_eq!(fs::read(&exe).unwrap(), old);
}

#[test]
fn update_reopens_the_same_desktop_identity_and_decrypts_its_member_configuration() {
    use crate::{accounts::desktop, agents::desktop_setup::Pending};
    const MEMBER: &str = "seed-member-codex";
    for success in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("panel.sqlite3");
        let exe = dir.path().join("panel.exe");
        fs::write(&exe, b"previous desktop").unwrap();
        desktop::initialize(&path).unwrap();
        let mut c = db::open_db(&path).unwrap();
        desktop::create_admin(&mut c, "local-admin", "synthetic-passphrase").unwrap();
        let pending = Pending::default();
        let offer=pending.preview(&c,r#"{"schemaVersion":1,"codex":{"apiKey":"synthetic-only","model":"fixture-model"}}"#).unwrap();
        let token =
            serde_json::from_value(serde_json::to_value(offer).unwrap()["token"].clone()).unwrap();
        pending.confirm(&mut c, token).unwrap();
        let ready = desktop::finish_with(&c, &["codex".into()]).unwrap();
        db::set_cli_session_id(&c, MEMBER, Some("local-session")).unwrap();
        release_drain::set_enabled(&c, true).unwrap();
        drop(c);

        let checkpoint = Checkpoint::capture(&path, &exe).unwrap();
        let outcome = checkpoint
            .attempt(&path, &exe, || {
                fs::write(&exe, b"replacement").unwrap();
                if !success {
                    fs::write(path.with_extension("key"), [0u8; 32]).unwrap();
                }
                success
            })
            .unwrap();
        assert_eq!(
            outcome,
            if success {
                recover::Outcome::Installed
            } else {
                recover::Outcome::RolledBack
            }
        );
        drop(checkpoint);
        desktop::initialize(&path).unwrap();
        let mut c = db::open_db(&path).unwrap();
        assert_eq!(desktop::startup(&c).unwrap(), ready);
        assert!(desktop::create_admin(&mut c, "replacement", "another-passphrase").is_err());
        let hash:String=c.query_row("SELECT password_hash FROM users WHERE id='seed-user-root' AND username='local-admin' AND is_admin=1",[],|r|r.get(0)).unwrap();
        assert!(crate::auth::verify_password("synthetic-passphrase", &hash).unwrap());
        let encrypted: String = c
            .query_row(
                "SELECT api_key FROM agent_profiles WHERE member_id=?1 AND model='fixture-model'",
                [MEMBER],
                |r| r.get(0),
            )
            .unwrap();
        assert!(encrypted.starts_with("v1:") && !encrypted.contains("synthetic-only"));
        assert!(db::get_agent_api_key(&c, MEMBER).unwrap().as_deref() == Some("synthetic-only"));
        assert_eq!(
            db::get_cli_session_id(&c, MEMBER).unwrap().as_deref(),
            Some("local-session")
        );
    }
}
