use super::*;

fn fixture() -> (tempfile::NamedTempFile, Connection) {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
    VALUES('g','G','.','u',1);
    INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
    ('u','g','user','Owner','','',1),('a','g','agent','A','','orig',2),('b','g','agent','B','','',3);
    INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at,api_key)
    VALUES('a','codex','ready',1,'unchanged'),('b','codex','ready',1,'unchanged');
    INSERT INTO messages VALUES ('m','g','u',NULL,'task','completed',1);").unwrap();
    (file, c)
}

fn change() -> Profile {
    Profile {
        display_name: " A1 ".into(),
        role_description: "Developer".into(),
        system_prompt: "private\nnotes".into(),
        avatar: None,
    }
}

fn save(c: &Connection, input: Profile) -> Result<Profile, Error> {
    let tx = c.unchecked_transaction().unwrap();
    let saved = update(&tx, "g", "a", input)?;
    tx.commit().unwrap();
    Ok(saved)
}

#[test]
fn same_cli_profiles_survive_reopen_without_touching_credentials() {
    let (f, c) = fixture();
    let saved = save(&c, change()).unwrap();
    assert_eq!(saved.display_name, "A1");
    drop(c);
    let c = db::open_db(f.path()).unwrap();
    let tx = c.unchecked_transaction().unwrap();
    assert_eq!(get(&tx, "g", "a").unwrap(), saved);
    assert_eq!(get(&tx, "g", "b").unwrap().display_name, "B");
    assert_eq!(system_prompt(&tx, "a").unwrap(), "private\nnotes");
    assert_eq!(system_prompt(&tx, "b").unwrap(), "");
    assert_eq!(
        tx.query_row(
            "SELECT COUNT(*) FROM agent_profiles WHERE adapter='codex' AND api_key='unchanged'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    assert!(!serde_json::to_string(&db::get_member(&tx, "a").unwrap())
        .unwrap()
        .contains("private"));
    assert_eq!(list(&tx, "g").unwrap().len(), 2);
}

#[test]
fn reject_invalid_and_duplicate_names_bad_png_and_oversize_fields() {
    let (_f, c) = fixture();
    for name in ["", " \nname", "  ", " B ", "Owner", &"你".repeat(65)] {
        assert_eq!(
            save(
                &c,
                Profile {
                    display_name: name.into(),
                    ..change()
                }
            ),
            Err(Error::Invalid)
        );
    }
    for input in [
        Profile {
            avatar: Some("bad".into()),
            ..change()
        },
        Profile {
            role_description: "你".repeat(4001),
            ..change()
        },
        Profile {
            system_prompt: "你".repeat(8001),
            ..change()
        },
    ] {
        assert_eq!(save(&c, input), Err(Error::Invalid));
    }
    save(
        &c,
        Profile {
            display_name: "你".repeat(64),
            role_description: "你".repeat(4000),
            system_prompt: "你".repeat(8000),
            avatar: None,
        },
    )
    .unwrap();
}

#[test]
fn mutability_rechecked_under_write_lock() {
    let (_f, c) = fixture();
    for sql in [
        "UPDATE groups SET archived=1",
        "UPDATE groups SET is_system=1",
        "UPDATE members SET roster_hidden=1 WHERE id='a'",
        "UPDATE members SET is_active=0 WHERE id='a'",
        "UPDATE agent_profiles SET system_locked=1 WHERE member_id='a'",
        "INSERT INTO app_settings VALUES ('member.retiring.a','remove')",
    ] {
        let tx = c.unchecked_transaction().unwrap();
        tx.execute(sql, []).unwrap();
        assert_eq!(update(&tx, "g", "a", change()), Err(Error::Denied));
    }
    let tx = c.unchecked_transaction().unwrap();
    let run = db::create_task_run(&tx, "g", "m", "a", None, 0).unwrap();
    tx.execute("UPDATE task_runs SET status='running' WHERE id=?1", [run])
        .unwrap();
    assert_eq!(update(&tx, "g", "a", change()), Err(Error::Busy));
    assert_eq!(update(&tx, "g", "u", change()), Err(Error::Denied));
}

#[test]
fn ignored_prompt_write_rolls_back_name_and_role() {
    let (_f, c) = fixture();
    c.execute_batch(
        "CREATE TRIGGER skip_prompt BEFORE INSERT ON app_settings
  WHEN NEW.key='worker.prompt.a' BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert_eq!(save(&c, change()), Err(Error::Storage));
    let original = db::get_member(&c, "a").unwrap();
    assert_eq!(original.display_name, "A");
    assert_eq!(original.role_description, "orig");
}

#[test]
fn purging_unused_worker_clears_only_its_own_private_settings() {
    let (_f, c) = fixture();
    for member in ["a", "b"] {
        for key in ["worker.prompt.", "worker.avatar."] {
            db::set_setting_str(&c, &format!("{key}{member}"), "only this member").unwrap();
        }
    }
    db::hard_delete_member(&c, "g", "a").unwrap();
    for key in ["worker.prompt.", "worker.avatar."] {
        assert!(db::get_setting_str(&c, &format!("{key}a"))
            .unwrap()
            .is_none());
        assert!(db::get_setting_str(&c, &format!("{key}b"))
            .unwrap()
            .is_some());
    }
}

#[test]
fn historical_duplicate_does_not_block_unrelated_edits() {
    let (_f, c) = fixture();
    c.execute("UPDATE members SET display_name='A' WHERE id='b'", [])
        .unwrap();
    let saved = save(
        &c,
        Profile {
            display_name: "A".into(),
            ..change()
        },
    )
    .unwrap();
    assert_eq!(saved.role_description, "Developer");
    assert_eq!(saved.system_prompt, "private\nnotes");
    assert_eq!(
        save(
            &c,
            Profile {
                display_name: "Owner".into(),
                ..change()
            }
        ),
        Err(Error::Invalid)
    );
}

#[test]
fn ignored_avatar_cleanup_keeps_original_member_and_prompt() {
    let (_f, c) = fixture();
    db::set_setting_str(&c, "worker.prompt.a", "private").unwrap();
    db::set_setting_str(&c, "worker.avatar.a", "avatar").unwrap();
    c.execute_batch(
        "CREATE TRIGGER ignore_clear BEFORE DELETE ON app_settings
        WHEN OLD.key='worker.avatar.a' BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert!(db::hard_delete_member(&c, "g", "a").is_err());
    assert_eq!(db::get_member(&c, "a").unwrap().display_name, "A");
    assert_eq!(system_prompt(&c, "a").unwrap(), "private");
}
