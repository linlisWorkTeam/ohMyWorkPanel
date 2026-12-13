//! SQLite-only switch tests. Even a full settings restore cannot revive a
//! receipt revoked in the switch transaction.
use super::*;
use crate::agents::cli_switch::{self, Input};
use crate::groups::conversation::session::forget_member;

fn switch(c: &mut Connection, from: &str, to: &str) -> Result<(), cli_switch::Error> {
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    cli_switch::apply(
        &tx,
        "g",
        "a",
        Input {
            expected_adapter: from.into(),
            adapter: to.into(),
        },
    )?;
    tx.commit().unwrap();
    Ok(())
}

fn legacy(group: &str, member: &str, version: Option<&str>) -> String {
    format!(
        "conversation.users.v2.session.{}",
        serde_json::json!([group, member, version])
    )
}

fn backup(c: &Connection) -> Vec<(String, String)> {
    c.prepare("SELECT key,value FROM app_settings WHERE key GLOB 'cli.v3.*' ORDER BY key")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn switching_back_after_restart_never_restores_an_old_snapshot_or_affects_a_peer() {
    let (dir, mut c) = fixture();
    complete(&c, &run(&c, "a", "v1"), "original-one");
    complete(&c, &run(&c, "a", "v2"), "original-two");
    let cached = backup(&c);
    assert_eq!(cached.len(), 3); // Member generation and two version slots.
    complete(&c, &run(&c, "b", "v1"), "peer-one");
    complete(&c, &run(&c, "b", "v2"), "peer-two");
    let legacy_a = legacy("g", "a", Some("v1"));
    let legacy_b = legacy("g", "b", Some("v1"));
    db::set_setting_str(&c, &legacy_a, "old").unwrap();
    db::set_setting_str(&c, &legacy_b, "peer").unwrap();
    let untouched = backup(&c);
    switch(&mut c, "cursor", "cursor").unwrap();
    assert_eq!(backup(&c), untouched);
    assert_eq!(
        db::get_setting_str(&c, &legacy_a).unwrap().as_deref(),
        Some("old")
    );
    switch(&mut c, "cursor", "codex").unwrap();
    assert_eq!(
        db::get_member(&c, "a").unwrap().adapter.as_deref(),
        Some("codex")
    );
    for (k, _) in &cached {
        assert!(db::get_setting_str(&c, k).unwrap().is_none());
    }
    assert!(db::get_setting_str(&c, &legacy_a).unwrap().is_none());
    assert_eq!(
        db::get_setting_str(&c, &legacy_b).unwrap().as_deref(),
        Some("peer")
    );
    switch(&mut c, "codex", "cursor").unwrap();
    for (k, v) in &cached {
        db::set_setting_str(&c, k, v).unwrap();
    }
    drop(c);
    let path = dir.path().join("test.sqlite3");
    db::init_db(&path).unwrap();
    let c = open_db(&path).unwrap();
    for (version, peer) in [("v1", "peer-one"), ("v2", "peer-two")] {
        let a = run(&c, "a", version);
        assert!(simulated(&c, &a).unwrap().id.is_none(), "{version}");
        complete(&c, &a, &format!("fresh-{version}"));
        let b = run(&c, "b", version);
        assert_eq!(simulated(&c, &b).unwrap().id.as_deref(), Some(peer));
        complete(&c, &b, peer);
    }
}

#[test]
fn member_retirement_rejects_restored_slots_even_when_the_source_cache_was_missing_or_corrupt() {
    let (_dir, mut c) = fixture();
    complete(&c, &run(&c, "a", "v1"), "lost");
    complete(&c, &run(&c, "a", "v2"), "damaged");
    let before = backup(&c);
    assert_eq!(
        c.execute(
            "DELETE FROM app_settings WHERE key GLOB 'cli.v3.*' AND instr(value,'lost')>0",
            []
        )
        .unwrap(),
        1
    );
    assert_eq!(
        c.execute(
            "UPDATE app_settings SET value='bad-json'
         WHERE key GLOB 'cli.v3.*' AND instr(value,'damaged')>0",
            []
        )
        .unwrap(),
        1
    );
    let tx = c.transaction().unwrap();
    forget_member(&tx, "g", "a").unwrap();
    tx.commit().unwrap();
    for (k, v) in before {
        db::set_setting_str(&c, &k, &v).unwrap();
    }
    for version in ["v1", "v2"] {
        assert!(
            simulated(&c, &run(&c, "a", version)).unwrap().id.is_none(),
            "{version}"
        );
    }
}

#[test]
fn legacy_retirement_matches_complete_quoted_ids_including_rules_and_unversioned_slots() {
    let (_dir, mut c) = fixture();
    let group = "g*\"?";
    let member = "a[]\\";
    let drop_keys = [
        legacy(group, member, Some("v1")),
        format!("{}.rules", legacy(group, member, Some("v2"))),
        legacy(group, member, None),
    ];
    let keep_keys = [
        legacy(group, &format!("{member}a"), Some("v1")),
        legacy(&format!("{group}a"), member, None),
        legacy(group, "a", Some("v2")),
    ];
    for key in drop_keys.iter().chain(&keep_keys) {
        db::set_setting_str(&c, key, "opaque").unwrap();
    }
    let tx = c.transaction().unwrap();
    forget_member(&tx, group, member).unwrap();
    tx.commit().unwrap();
    for key in drop_keys {
        assert!(db::get_setting_str(&c, &key).unwrap().is_none());
    }
    for key in keep_keys {
        assert_eq!(
            db::get_setting_str(&c, &key).unwrap().as_deref(),
            Some("opaque")
        );
    }
}

#[test]
fn ignored_session_deletion_or_retirement_rolls_back_the_cli_switch() {
    let failures = [
        "BEFORE DELETE ON app_settings WHEN OLD.key GLOB 'cli.v3.*' BEGIN SELECT RAISE(IGNORE); END;",
        "BEFORE DELETE ON app_settings WHEN OLD.key GLOB 'conversation.users.v2.*' BEGIN SELECT RAISE(IGNORE); END;",
        "BEFORE INSERT ON run_events WHEN NEW.kind='cli_session_retired' BEGIN SELECT RAISE(IGNORE); END;",
        "AFTER INSERT ON run_events WHEN NEW.kind='cli_session_retired' BEGIN DELETE FROM run_events WHERE id=NEW.id; END;"
    ];
    for failure in failures {
        let (_dir, mut c) = fixture();
        complete(&c, &run(&c, "a", "v1"), "survives");
        let key = legacy("g", "a", Some("v1"));
        db::set_setting_str(&c, &key, "legacy").unwrap();
        let before = backup(&c);
        c.execute_batch(&format!("CREATE TRIGGER ignore_cleanup {failure}"))
            .unwrap();
        assert!(switch(&mut c, "cursor", "codex").is_err(), "{failure}");
        assert_eq!(
            db::get_member(&c, "a").unwrap().adapter.as_deref(),
            Some("cursor")
        );
        assert_eq!(backup(&c), before);
        assert_eq!(
            db::get_setting_str(&c, &key).unwrap().as_deref(),
            Some("legacy")
        );
        assert_eq!(
            simulated(&c, &run(&c, "a", "v1")).unwrap().id.as_deref(),
            Some("survives")
        );
    }
}
