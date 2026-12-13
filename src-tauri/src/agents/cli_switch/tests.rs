use super::*;
use rusqlite::Connection;

fn fixture() -> (tempfile::NamedTempFile, Connection) {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
      VALUES('g','G','.','user','a',1);
      INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
      VALUES('user','g','user','Person','','',1),('a','g','agent','A','','developer',1),('b','g','agent','B','','reviewer',1);
      INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at,cli_session_id,
        workspace_path,api_key,api_url,keep_alive,last_heartbeat_at,warm_status,model)
      SELECT id,'codex','old','ready',1,'old session','shared','old key','old url',1,1,'warm','old model'
      FROM members WHERE group_id='g' AND kind='agent';
      INSERT INTO messages VALUES('m','g','user',NULL,'task','completed',1);
      INSERT INTO app_settings VALUES('worker.prompt.a','private'),('worker.avatar.a','avatar');").unwrap();
    (file, c)
}

fn input(from: &str, to: &str) -> Input {
    Input {
        expected_adapter: from.into(),
        adapter: to.into(),
    }
}

fn change(c: &Connection, from: &str, to: &str) -> Result<Member, Error> {
    let tx = Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate).unwrap();
    let saved = apply(&tx, "g", "a", input(from, to))?;
    tx.commit().unwrap();
    Ok(saved)
}

fn unchanged(c: &Connection, member: &str) -> bool {
    c.query_row(
        "SELECT adapter='codex' AND executable_path='old' AND model='old model'
        AND runtime_status='ready' AND updated_at=1 AND cli_session_id='old session'
        AND workspace_path='shared' AND api_key='old key' AND api_url='old url'
        AND keep_alive=1 AND last_heartbeat_at=1 AND warm_status='warm'
        FROM agent_profiles WHERE member_id=?1",
        [member],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn a_real_switch_resets_only_one_local_tool_and_survives_reopen() {
    let (file, c) = fixture();
    change(&c, "codex", "codex").unwrap();
    assert!(unchanged(&c, "a"));
    let saved = change(&c, "codex", "claude-code").unwrap();
    assert_eq!(saved.adapter.as_deref(), Some("claude-code"));
    assert_eq!(saved.runtime_status.as_deref(), Some("unknown"));
    assert_eq!(saved.warm_status.as_deref(), Some("cold"));
    assert!(!saved.api_key_set);
    assert!(saved.api_url.is_none() && saved.model.is_none() && saved.executable_path.is_none());
    drop(c);
    let c = db::open_db(file.path()).unwrap();
    let reset:bool=c.query_row("SELECT adapter='claude-code' AND api_key IS NULL AND api_url IS NULL
        AND last_heartbeat_at IS NULL AND cli_session_id IS NULL AND workspace_path='shared' AND keep_alive=1
        FROM agent_profiles WHERE member_id='a'",[],|r|r.get(0)).unwrap();
    assert!(reset);
    assert!(unchanged(&c, "b"));
    let tx = c.unchecked_transaction().unwrap();
    let profile = crate::agents::worker_profile::get(&tx, "g", "a").unwrap();
    assert_eq!(profile.display_name, "A");
    assert_eq!(profile.role_description, "developer");
    assert_eq!(profile.system_prompt, "private");
    assert_eq!(profile.avatar.as_deref(), Some("avatar"));
    assert_eq!(
        db::get_group(&tx, "g").unwrap().admin_member_id.as_deref(),
        Some("a")
    );
}

#[test]
fn allow_builtin_targets_and_legacy_openclaw_source_only() {
    let (_file, c) = fixture();
    c.execute(
        "UPDATE agent_profiles SET adapter='openclaw' WHERE member_id='a'",
        [],
    )
    .unwrap();
    let mut current = "openclaw";
    for target in ["codex", "dsh", "cursor", "claude-code", "opencode"] {
        let member = change(&c, current, target).unwrap();
        assert_eq!(member.adapter.as_deref(), Some(target));
        current = target;
    }
    for invalid in [
        "openclaw",
        "mock",
        "connecter-remote",
        "chatbot",
        "path/tool",
        " codex",
        "",
    ] {
        assert_eq!(change(&c, current, invalid).unwrap_err(), Error::Invalid);
    }
    for remote in ["mock", "connecter-remote", "other"] {
        c.execute(
            "UPDATE agent_profiles SET adapter=?1 WHERE member_id='a'",
            [remote],
        )
        .unwrap();
        assert_eq!(change(&c, remote, "codex").unwrap_err(), Error::Denied);
    }
}

#[test]
fn cli_switch_is_guarded_by_live_group_member_and_task_state() {
    let (_file, c) = fixture();
    for sql in [
        "UPDATE groups SET archived=1 WHERE id='g'",
        "UPDATE groups SET is_system=1 WHERE id='g'",
        "UPDATE members SET kind='chatbot' WHERE id='a'",
        "UPDATE members SET kind='user' WHERE id='a'",
        "UPDATE members SET is_active=0 WHERE id='a'",
        "UPDATE members SET roster_hidden=1 WHERE id='a'",
        "UPDATE agent_profiles SET system_locked=1 WHERE member_id='a'",
        "INSERT INTO app_settings VALUES('member.retiring.a','remove')",
    ] {
        let tx = c.unchecked_transaction().unwrap();
        tx.execute(sql, []).unwrap();
        assert_eq!(
            apply(&tx, "g", "a", input("codex", "cursor")).unwrap_err(),
            Error::Denied
        );
    }
    assert_eq!(change(&c, "dsh", "cursor").unwrap_err(), Error::Stale);
    let run = db::create_task_run(&c, "g", "m", "a", None, 0).unwrap();
    for status in ["queued", "running"] {
        c.execute("UPDATE task_runs SET status=?1 WHERE id=?2", [status, &run])
            .unwrap();
        assert_eq!(change(&c, "codex", "cursor").unwrap_err(), Error::Busy);
    }
    assert!(unchanged(&c, "a"));
    c.execute("UPDATE task_runs SET status='failed' WHERE id=?1", [&run])
        .unwrap();
    change(&c, "codex", "cursor").unwrap();
}

#[test]
fn silently_ignored_or_partial_reset_rolls_back() {
    let (_file, c) = fixture();
    c.execute_batch("CREATE TRIGGER stale AFTER UPDATE OF adapter ON agent_profiles
        WHEN NEW.member_id='a' BEGIN UPDATE agent_profiles SET api_key='stale' WHERE member_id='a'; END;").unwrap();
    assert_eq!(change(&c, "codex", "cursor").unwrap_err(), Error::Storage);
    assert!(unchanged(&c, "a"));
    c.execute_batch(
        "DROP TRIGGER stale;
        CREATE TRIGGER skip BEFORE UPDATE OF adapter ON agent_profiles
        WHEN NEW.member_id='a' BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert_eq!(change(&c, "codex", "cursor").unwrap_err(), Error::Storage);
    assert!(unchanged(&c, "a"));
}
