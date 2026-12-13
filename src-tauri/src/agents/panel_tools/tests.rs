use super::*;
use crate::agents::cli_switch;
use Tool::*;

fn fixture() -> (tempfile::NamedTempFile, Connection) {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
         VALUES('g','G','.','user',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
         VALUES('a','g','agent','A','','',1),('b','g','agent','B','','',1),('bot','g','chatbot','C','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
         VALUES('a','codex','ready',1),('b','codex','ready',1),('bot','deepseek','ready',1);").unwrap();
    (file, c)
}

const ALL: Permissions = Permissions {
    context_lookup: true,
    git_actions: true,
    cross_group: true,
};
const OFF: Permissions = Permissions {
    context_lookup: false,
    git_actions: false,
    cross_group: false,
};

fn save(c: &Connection, member: &str, input: Permissions) -> Result<Permissions, Error> {
    let tx = c.unchecked_transaction().unwrap();
    let saved = update(&tx, "g", member, input)?;
    tx.commit().unwrap();
    Ok(saved)
}

fn token(c: &Connection, member: &str, tool: Tool) -> Option<String> {
    seal(c, member, tool, "original").unwrap()
}

#[test]
fn unchanged_permissions_preserve_issued_grants_and_reenable_only_rotates_one_tool() {
    let (file, c) = fixture();
    for tool in [GitActions, ContextLookup, CrossGroup] {
        assert_eq!(token(&c, "a", tool).as_deref(), Some("original"));
    }
    let limited = Permissions {
        git_actions: false,
        ..ALL
    };
    assert_eq!(save(&c, "a", limited).unwrap(), limited);
    assert_eq!(token(&c, "a", GitActions), None);
    assert_eq!(token(&c, "b", GitActions).as_deref(), Some("original"));
    assert_eq!(token(&c, "a", CrossGroup).as_deref(), Some("original"));
    save(&c, "a", ALL).unwrap();
    let fresh = token(&c, "a", GitActions).unwrap();
    assert_ne!(fresh, "original");
    assert_ne!(seal(&c, "a", GitActions, "other").unwrap().unwrap(), fresh);
    save(&c, "a", ALL).unwrap();
    save(
        &c,
        "a",
        Permissions {
            context_lookup: false,
            cross_group: false,
            ..ALL
        },
    )
    .unwrap();
    drop(c);
    let c = db::open_db(file.path()).unwrap();
    assert_eq!(token(&c, "a", GitActions).unwrap(), fresh);
    assert_eq!(token(&c, "a", ContextLookup), None);
    assert_eq!(token(&c, "a", CrossGroup), None);
    save(&c, "a", ALL).unwrap();
    assert_eq!(token(&c, "a", GitActions).unwrap(), fresh);
    let context = token(&c, "a", ContextLookup).unwrap();
    assert_ne!(context, "original");
    assert_ne!(token(&c, "a", CrossGroup).unwrap(), context);
    save(&c, "a", limited).unwrap();
    save(&c, "a", ALL).unwrap();
    assert_ne!(token(&c, "a", GitActions).unwrap(), fresh);
    assert_eq!(token(&c, "a", ContextLookup).unwrap(), context);
}

#[test]
fn bots_never_receive_a_panel_git_grant() {
    let (_file, c) = fixture();
    assert!(token(&c, "bot", GitActions).is_none());
    let defaults = Permissions {
        git_actions: false,
        ..ALL
    };
    let tx = c.unchecked_transaction().unwrap();
    assert_eq!(get(&tx, "g", "bot").unwrap(), defaults);
    drop(tx);
    assert_eq!(save(&c, "bot", ALL), Err(Error::Invalid));
    save(&c, "bot", OFF).unwrap();
    save(&c, "bot", defaults).unwrap();
    assert_ne!(token(&c, "bot", CrossGroup).unwrap(), "original");
    assert!(token(&c, "bot", GitActions).is_none());
}

#[test]
fn switching_cli_keeps_restrictions_and_physical_removal_clears_them() {
    let (_file, c) = fixture();
    save(&c, "a", OFF).unwrap();
    save(&c, "b", OFF).unwrap();
    let tx = c.unchecked_transaction().unwrap();
    cli_switch::apply(
        &tx,
        "g",
        "a",
        cli_switch::Input {
            expected_adapter: "codex".into(),
            adapter: "opencode".into(),
        },
    )
    .unwrap();
    assert_eq!(get(&tx, "g", "a").unwrap(), OFF);
    tx.commit().unwrap();
    db::hard_delete_member(&c, "g", "a").unwrap();
    assert!(db::get_setting_str(&c, "worker.tools.a").unwrap().is_none());
    assert_eq!(token(&c, "b", CrossGroup), None);
}

#[test]
fn malformed_storage_denies_access_and_recovery_does_not_revive_previous_grants() {
    let (_file, c) = fixture();
    for bad in [
        "broken",
        "{}",
        "[]",
        r#"{"contextLookup":true,"gitActions":true,"crossGroup":true}"#,
    ] {
        db::set_setting_str(&c, "worker.tools.a", bad).unwrap();
        for tool in [ContextLookup, GitActions, CrossGroup] {
            assert_eq!(token(&c, "a", tool), None);
        }
        save(&c, "a", ALL).unwrap();
        assert_ne!(token(&c, "a", ContextLookup).unwrap(), "original");
    }
}

#[test]
fn ignored_updates_and_cleanup_cannot_commit() {
    let (_file, c) = fixture();
    save(&c, "a", OFF).unwrap();
    c.execute_batch(
        "CREATE TRIGGER block_tools BEFORE INSERT ON app_settings WHEN NEW.key='worker.tools.a'
        BEGIN SELECT RAISE(IGNORE); END;
        CREATE TRIGGER block_cleanup BEFORE DELETE ON app_settings WHEN OLD.key='worker.tools.a'
        BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert_eq!(save(&c, "a", ALL), Err(Error::Storage));
    assert_eq!(token(&c, "a", ContextLookup), None);
    assert!(db::hard_delete_member(&c, "g", "a").is_err());
    assert!(db::get_member(&c, "a").unwrap().is_active);
    assert_eq!(token(&c, "a", GitActions), None);
}
