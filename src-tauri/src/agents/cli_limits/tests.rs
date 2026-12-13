use super::*;
use crate::agents::cli_switch;

const LEGACY: &str = r#"conversation.users.v2.session.["g","a","v"]"#;

fn fixture() -> (tempfile::NamedTempFile, Connection) {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
         VALUES('g','G','.','u',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
         VALUES('a','g','agent','A','','Developer',1),('b','g','agent','B','','Reviewer',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at,cli_session_id,workspace_path)
         VALUES('a','codex','ready',1,'existing','dir'),('b','codex','ready',1,'peer','dir');").unwrap();
    db::set_setting_str(&c, LEGACY, "legacy").unwrap();
    (file, c)
}

fn save(c: &Connection, adapter: &str, expected: bool, desired: bool) -> Result<View, Error> {
    let tx = c.unchecked_transaction().unwrap();
    let saved = update(
        &tx,
        "g",
        "a",
        Input {
            expected_adapter: adapter.into(),
            expected_restricted: expected,
            restricted: desired,
        },
    )?;
    tx.commit().unwrap();
    Ok(saved)
}

fn switch(c: &Connection, from: &str, to: &str) -> Result<(), Error> {
    let tx = c.unchecked_transaction().unwrap();
    cli_switch::apply(
        &tx,
        "g",
        "a",
        cli_switch::Input {
            expected_adapter: from.into(),
            adapter: to.into(),
        },
    )?;
    tx.commit().unwrap();
    Ok(())
}

#[test]
fn only_real_changes_retire_sessions_of_the_selected_member() {
    let (file, c) = fixture();
    assert!(!restricted(&c, "a").unwrap());
    save(&c, "codex", false, false).unwrap();
    assert_eq!(
        db::get_cli_session_id(&c, "a").unwrap().as_deref(),
        Some("existing")
    );
    assert!(save(&c, "codex", false, true).unwrap().restricted);
    assert!(db::get_setting_str(&c, LEGACY).unwrap().is_none());
    assert!(db::get_cli_session_id(&c, "a").unwrap().is_none());
    db::set_cli_session_id(&c, "a", Some("restricted-session")).unwrap();
    db::set_setting_str(&c, LEGACY, "legacy").unwrap();
    drop(c);
    let c = db::open_db(file.path()).unwrap();
    assert!(restricted(&c, "a").unwrap());
    assert!(!restricted(&c, "b").unwrap());
    save(&c, "codex", true, true).unwrap();
    assert_eq!(
        db::get_cli_session_id(&c, "a").unwrap().as_deref(),
        Some("restricted-session")
    );
    assert!(!save(&c, "codex", true, false).unwrap().restricted);
    assert!(db::get_setting_str(&c, LEGACY).unwrap().is_none());
    assert!(db::get_cli_session_id(&c, "a").unwrap().is_none());
    let a = db::get_member(&c, "a").unwrap();
    assert_eq!(a.role_description, "Developer");
    assert_eq!(a.workspace_path.as_deref(), Some("dir"));
    assert_eq!(
        db::get_cli_session_id(&c, "b").unwrap().as_deref(),
        Some("peer")
    );
}

#[test]
fn switching_between_supported_tools_preserves_restrictions_and_incompatible_switch_requires_release(
) {
    let (_file, c) = fixture();
    save(&c, "codex", false, true).unwrap();
    switch(&c, "codex", "claude-code").unwrap();
    switch(&c, "claude-code", "cursor").unwrap();
    assert!(restricted(&c, "a").unwrap());
    for other in ["dsh", "opencode"] {
        assert!(switch(&c, "cursor", other)
            .unwrap_err()
            .message()
            .contains("解除 CLI 限制"));
    }
    assert_eq!(
        db::get_member(&c, "a").unwrap().adapter.as_deref(),
        Some("cursor")
    );
    save(&c, "cursor", true, false).unwrap();
    switch(&c, "cursor", "opencode").unwrap();
    assert_eq!(save(&c, "opencode", false, true), Err(Error::Invalid));
    assert!(!restricted(&c, "a").unwrap());
    db::set_setting_str(&c, "worker.limits.a", "restricted").unwrap();
    save(&c, "opencode", true, false).unwrap();
    assert!(!restricted(&c, "a").unwrap());
}

#[test]
fn damaged_restrictions_never_downgrade_a_member() {
    let (_file, c) = fixture();
    for invalid in ["", "false", "true", "damaged"] {
        db::set_setting_str(&c, "worker.limits.a", invalid).unwrap();
        assert!(restricted(&c, "a").is_err());
        assert!(switch(&c, "codex", "opencode").is_err());
        assert!(save(&c, "codex", false, false).is_err());
    }
    assert_eq!(
        db::get_cli_session_id(&c, "a").unwrap().as_deref(),
        Some("existing")
    );
}

#[test]
fn ignored_writes_cannot_keep_a_session_or_drop_a_member_restriction() {
    let (_file, c) = fixture();
    for trigger in [
        "BEFORE INSERT ON app_settings WHEN NEW.key='worker.limits.a'",
        "BEFORE DELETE ON app_settings WHEN OLD.key GLOB 'conversation.users.v2.*'",
        "BEFORE UPDATE OF cli_session_id ON agent_profiles WHEN OLD.member_id='a'",
    ] {
        c.execute_batch(&format!(
            "CREATE TRIGGER reject {trigger} BEGIN SELECT RAISE(IGNORE); END;"
        ))
        .unwrap();
        assert_eq!(save(&c, "codex", false, true), Err(Error::Storage));
        assert_eq!(
            db::get_cli_session_id(&c, "a").unwrap().as_deref(),
            Some("existing")
        );
        assert!(db::get_setting_str(&c, LEGACY).unwrap().is_some());
        assert!(!restricted(&c, "a").unwrap());
        c.execute_batch("DROP TRIGGER reject;").unwrap();
    }
    save(&c, "codex", false, true).unwrap();
    db::set_setting_str(&c, "worker.limits.b", "restricted").unwrap();
    c.execute_batch(
        "CREATE TRIGGER reject_clear BEFORE DELETE ON app_settings
        WHEN OLD.key='worker.limits.a' BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert_eq!(save(&c, "codex", true, false), Err(Error::Storage));
    assert!(db::hard_delete_member(&c, "g", "a").is_err());
    assert!(db::get_member(&c, "a").unwrap().is_active);
    assert!(restricted(&c, "a").unwrap());
    c.execute_batch("DROP TRIGGER reject_clear;").unwrap();
    db::hard_delete_member(&c, "g", "a").unwrap();
    assert!(!restricted(&c, "a").unwrap());
    assert!(restricted(&c, "b").unwrap());
}
