use super::*;
use crate::agents::cli_switch;
use serde_json::json;

fn fixture() -> (tempfile::NamedTempFile, Connection) {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
         VALUES('g','G','.','user',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
         VALUES('a','g','agent','A','','',1),('b','g','agent','B','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at,cli_session_id)
         VALUES('a','codex','ready',1,'existing'),('b','codex','ready',1,'peer');",
    )
    .unwrap();
    (file, c)
}

fn save(c: &Connection, adapter: &str, value: Option<&str>) -> Result<View, Error> {
    let tx = c.unchecked_transaction().unwrap();
    let saved = update(
        &tx,
        "g",
        "a",
        Input {
            expected_adapter: adapter.into(),
            effort: value.map(str::to_owned),
        },
    )?;
    tx.commit().unwrap();
    Ok(saved)
}

#[test]
fn effort_is_per_member_survives_restart_and_resets_only_on_real_switch() {
    let (file, c) = fixture();
    assert_eq!(load(&c, "a", "codex").unwrap(), None);
    for level in ["low", "medium", "high"] {
        assert_eq!(
            save(&c, "codex", Some(level)).unwrap().effort.as_deref(),
            Some(level)
        );
    }
    drop(c);
    let c = db::open_db(file.path()).unwrap();
    assert_eq!(load(&c, "a", "codex").unwrap().as_deref(), Some("high"));
    assert_eq!(load(&c, "b", "codex").unwrap(), None);
    assert!(load(&c, "a", "claude-code").is_err());
    assert_eq!(
        db::get_cli_session_id(&c, "a").unwrap().as_deref(),
        Some("existing")
    );
    for target in ["codex", "claude-code"] {
        let tx = c.unchecked_transaction().unwrap();
        cli_switch::apply(
            &tx,
            "g",
            "a",
            cli_switch::Input {
                expected_adapter: "codex".into(),
                adapter: target.into(),
            },
        )
        .unwrap();
        tx.commit().unwrap();
        assert_eq!(
            load(&c, "a", target).unwrap().as_deref(),
            (target == "codex").then_some("high")
        );
    }
    save(&c, "claude-code", Some("medium")).unwrap();
    save(&c, "claude-code", None).unwrap();
    assert_eq!(load(&c, "a", "claude-code").unwrap(), None);
}

#[test]
fn reject_unknown_levels_corruption_and_mismatched_storage_but_allow_reset() {
    let (_file, c) = fixture();
    for level in ["", "LOW", " high", "xhigh", "low\n"] {
        assert_eq!(save(&c, "codex", Some(level)), Err(Error::Invalid));
    }
    for raw in [
        "bad",
        r#"{"adapter":"codex","effort":"xhigh"}"#,
        r#"{"adapter":"opencode","effort":"high"}"#,
    ] {
        db::set_setting_str(&c, "worker.effort.a", raw).unwrap();
        assert!(load(&c, "a", "codex").is_err());
        save(&c, "codex", None).unwrap();
        assert!(db::get_setting_str(&c, "worker.effort.a")
            .unwrap()
            .is_none());
    }
    c.execute(
        "UPDATE agent_profiles SET adapter='cursor' WHERE member_id='a'",
        [],
    )
    .unwrap();
    assert_eq!(save(&c, "cursor", Some("low")), Err(Error::Invalid));
    save(&c, "cursor", None).unwrap();
}

#[test]
fn opencode_requires_a_model_without_an_existing_variant() {
    let (_file, c) = fixture();
    c.execute(
        "UPDATE agent_profiles SET adapter='opencode' WHERE member_id='a'",
        [],
    )
    .unwrap();
    for bad in [
        "", "model", "p/", "/m", "p/m#high", "-p/x", "p/ bad", "p//x", "p/m\n",
    ] {
        c.execute(
            "UPDATE agent_profiles SET model=?1 WHERE member_id='a'",
            [bad],
        )
        .unwrap();
        assert_eq!(save(&c, "opencode", Some("low")), Err(Error::Invalid));
    }
    c.execute(
        "UPDATE agent_profiles SET model='provider/vendor/model' WHERE member_id='a'",
        [],
    )
    .unwrap();
    save(&c, "opencode", Some("low")).unwrap();
    let change = || {
        serde_json::from_value(
            json!({"expectedAdapter":"opencode","field":"model","value":"p/model#high"}),
        )
        .unwrap()
    };
    let tx = c.unchecked_transaction().unwrap();
    let err = cli_switch::setting::update(&tx, "g", "a", change(), false).unwrap_err();
    assert!(err.message().contains("清除推理强度"));
    drop(tx);
    // An older client could already have chosen a variant. Removing the
    // explicit effort must remain possible even in that incompatible state.
    c.execute(
        "UPDATE agent_profiles SET model='provider/model#high' WHERE member_id='a'",
        [],
    )
    .unwrap();
    save(&c, "opencode", None).unwrap();
    let tx = c.unchecked_transaction().unwrap();
    cli_switch::setting::update(&tx, "g", "a", change(), false).unwrap();
}

#[test]
fn effort_cleanup_and_silent_failures_are_atomic() {
    let (_file, c) = fixture();
    c.execute_batch(
        "CREATE TRIGGER reject_save BEFORE INSERT ON app_settings
        WHEN NEW.key='worker.effort.a' BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert_eq!(save(&c, "codex", Some("high")), Err(Error::Storage));
    c.execute_batch("DROP TRIGGER reject_save;").unwrap();
    save(&c, "codex", Some("high")).unwrap();
    c.execute_batch(
        "CREATE TRIGGER reject_clear BEFORE DELETE ON app_settings
        WHEN OLD.key='worker.effort.a' BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert_eq!(save(&c, "codex", None), Err(Error::Storage));
    let tx = c.unchecked_transaction().unwrap();
    assert_eq!(
        cli_switch::apply(
            &tx,
            "g",
            "a",
            cli_switch::Input {
                expected_adapter: "codex".into(),
                adapter: "cursor".into()
            }
        )
        .unwrap_err(),
        Error::Storage
    );
    drop(tx);
    assert!(db::hard_delete_member(&c, "g", "a").is_err());
    assert_eq!(
        db::get_cli_session_id(&c, "a").unwrap().as_deref(),
        Some("existing")
    );
    assert_eq!(load(&c, "a", "codex").unwrap().as_deref(), Some("high"));
    c.execute_batch("DROP TRIGGER reject_clear;").unwrap();
    db::hard_delete_member(&c, "g", "a").unwrap();
    assert!(db::get_setting_str(&c, "worker.effort.a")
        .unwrap()
        .is_none());
}
