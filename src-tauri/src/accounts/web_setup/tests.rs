use super::*;

const VALID: &str = "synthetic first password";
const NEXT: &str = "synthetic second password";

fn root_hash(path: &Path) -> String {
    db::open_db(path)
        .unwrap()
        .query_row(
            "SELECT password_hash FROM users WHERE id='seed-user-root' AND is_admin=1",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn fresh_web_database_stays_pending_and_rotates_the_setup_code() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("panel.sqlite3");
    initialize(&path, None, None).unwrap();
    let file = dir.path().join("web-setup-code");
    assert!(
        file.is_file(),
        "BR-212: fresh Web installation has no setup code"
    );
    let first = std::fs::read_to_string(&file).unwrap();
    assert_eq!(first.trim().len(), 43);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    initialize(&path, None, None).unwrap();
    let second = fs::read_to_string(&file).unwrap();
    assert!(first != second);
    let conn = db::open_db(&path).unwrap();
    assert!(required(&conn).unwrap());
    assert!(pending(&conn).unwrap().unwrap() != second.trim());
    assert_eq!(claim(&path, &first, VALID), Err(ClaimError::InvalidCode));
    assert_eq!(
        claim(&path, &second, "short"),
        Err(ClaimError::WeakPassword)
    );
    fs::write(&file, "substituted").unwrap();
    assert_eq!(
        claim(&path, "substituted", VALID),
        Err(ClaimError::InvalidCode)
    );
    assert!(required(&conn).unwrap());
    claim(&path, &second, VALID).unwrap();
    assert!(!required(&conn).unwrap());
    assert!(!file.exists());
    initialize(&path, None, None).unwrap();
    assert!(!file.exists());
    assert_eq!(claim(&path, &second, NEXT), Err(ClaimError::AlreadySet));
    assert!(auth::verify_password(VALID, &root_hash(&path)).unwrap());
}

#[test]
fn password_sources_bootstrap_once_and_do_not_recover_existing_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("web-admin.json");
    let file = dir.path().join("bootstrap");
    fs::write(&file, format!("{VALID}\r\n")).unwrap();
    for mode in ["direct", "file", "config"] {
        let path = dir.path().join(format!("{mode}.sqlite3"));
        if mode == "config" {
            fs::write(&config, serde_json::json!({"password":VALID}).to_string()).unwrap();
        }
        initialize(
            &path,
            (mode == "direct").then(|| VALID.into()),
            (mode == "file").then(|| file.clone().into_os_string()),
        )
        .unwrap();
        assert!(!dir.path().join(CODE_FILE).exists());
        if mode == "config" {
            fs::remove_file(&config).unwrap();
        }
        let hash = root_hash(&path);
        assert!(auth::verify_password(VALID, &hash).unwrap());
        initialize(&path, Some(NEXT.into()), None).unwrap();
        assert!(hash == root_hash(&path));
        assert_eq!(claim(&path, "unused", NEXT), Err(ClaimError::AlreadySet));
    }
}

#[test]
fn malformed_or_conflicting_sources_fail_without_opening_setup_or_echoing_input() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("panel.sqlite3");
    let cfg = dir.path().join("web-admin.json");
    let reject = |direct: Option<OsString>, file: Option<OsString>| {
        let error = initialize(&path, direct, file).unwrap_err();
        assert!(error.contains("管理员") && !error.contains(VALID));
        assert!(!path.exists() && !dir.path().join(CODE_FILE).exists());
    };
    reject(Some("".into()), None);
    reject(Some(" ".repeat(16).into()), None);
    reject(Some(VALID.into()), Some("also-configured".into()));
    reject(None, Some("missing-file".into()));
    for raw in [
        "",
        "{}",
        "not json",
        r#"{"password":""}"#,
        r#"{"password":true}"#,
        r#"{"password":"synthetic first password","second":1}"#,
    ] {
        fs::write(&cfg, raw).unwrap();
        reject(None, None);
    }
    fs::write(&cfg, serde_json::json!({"password": VALID}).to_string()).unwrap();
    reject(Some(VALID.into()), None);
    reject(None, Some(cfg.clone().into_os_string()));
}

#[test]
fn pending_bootstrap_can_be_finished_by_deployment_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("panel.sqlite3");
    initialize(&path, None, None).unwrap();
    let file = dir.path().join(CODE_FILE);
    let old = fs::read_to_string(&file).unwrap();
    initialize(&path, Some(VALID.into()), None).unwrap();
    assert!(!file.exists());
    assert!(auth::verify_password(VALID, &root_hash(&path)).unwrap());
    assert_eq!(claim(&path, &old, NEXT), Err(ClaimError::AlreadySet));
}

#[test]
fn legacy_locked_desktop_and_demoted_accounts_are_not_claimable() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("legacy.sqlite3");
    db::init_db(&old).unwrap();
    initialize(&old, None, None).unwrap();
    assert_eq!(claim(&old, "unused", NEXT), Err(ClaimError::AlreadySet));
    assert!(root_hash(&old) == auth::LOCKED_PASSWORD);

    let desktop = dir.path().join("desktop.sqlite3");
    crate::accounts::desktop::initialize(&desktop).unwrap();
    assert!(initialize(&desktop, Some(VALID.into()), None).is_err());
    assert!(root_hash(&desktop) == auth::LOCKED_PASSWORD);
    assert!(!dir.path().join(CODE_FILE).exists());

    let path = dir.path().join("demoted.sqlite3");
    initialize(&path, None, None).unwrap();
    let code = fs::read_to_string(dir.path().join(CODE_FILE)).unwrap();
    let conn = db::open_db(&path).unwrap();
    conn.execute("UPDATE users SET is_admin=0", []).unwrap();
    assert_eq!(claim(&path, &code, VALID), Err(ClaimError::AlreadySet));
    initialize(&path, Some(VALID.into()), None).unwrap();
    assert!(!db::is_admin_user(&conn, "seed-user-root").unwrap());
    assert!(!required(&conn).unwrap());
}

#[test]
fn concurrent_claim_has_one_winner_and_rolls_back_if_consumption_fails() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("panel.sqlite3");
    initialize(&path, None, None).unwrap();
    let code = fs::read_to_string(dir.path().join(CODE_FILE)).unwrap();
    let conn = db::open_db(&path).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER reject_cleanup BEFORE DELETE ON app_settings
        WHEN OLD.key='web_setup_pending' BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    )
    .unwrap();
    assert_eq!(claim(&path, &code, VALID), Err(ClaimError::Unavailable));
    assert!(root_hash(&path) == auth::LOCKED_PASSWORD);
    conn.execute_batch("DROP TRIGGER reject_cleanup").unwrap();
    let ready = std::sync::Barrier::new(2);
    let attempt = |password| {
        ready.wait();
        claim(&path, &code, password)
    };
    let (a, b) = std::thread::scope(|s| {
        let first = s.spawn(|| attempt(VALID));
        let second = attempt(NEXT);
        (first.join().unwrap(), second)
    });
    let winner = match (a, b) {
        (Ok(()), Err(ClaimError::AlreadySet)) => VALID,
        (Err(ClaimError::AlreadySet), Ok(())) => NEXT,
        results => panic!("unexpected claims: {results:?}"),
    };
    assert!(auth::verify_password(winner, &root_hash(&path)).unwrap());
    assert!(!required(&conn).unwrap());
}

#[cfg(unix)]
#[test]
fn never_follow_links_when_rotating_the_code() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("panel.sqlite3");
    let target = dir.path().join("private");
    let file = dir.path().join(CODE_FILE);
    fs::write(&target, "keep").unwrap();
    symlink(&target, &file).unwrap();
    assert!(initialize(&path, None, None).is_err());
    fs::remove_file(&file).unwrap();
    fs::hard_link(&target, &file).unwrap();
    assert!(initialize(&path, None, None).is_err());
    assert!(fs::read_to_string(&target).unwrap() == "keep");
    fs::remove_file(&file).unwrap();
    initialize(&path, None, None).unwrap();
    assert!(file.is_file());
}
