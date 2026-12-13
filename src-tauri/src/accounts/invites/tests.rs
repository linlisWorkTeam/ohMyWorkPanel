use super::{register_hashed, revoke, Failure};
use crate::db::{self, accept_invite, create_group_invite, open_db, preview_invite};
use rusqlite::Connection;
use std::sync::Barrier;
use tempfile::NamedTempFile;

fn fixture() -> (NamedTempFile, Connection) {
    let file = NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = open_db(file.path()).unwrap();
    c.execute_batch(
        "INSERT INTO users(id,username,password_hash,created_at,is_admin)
         VALUES('known','guest','!',1,0);
         INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
         VALUES ('g','Team','.','owner',1),('other','Other','.','owner',1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
         VALUES ('slot','g','user','Guest','','',1,1),('slot2','g','user','Other','','',1,1);",
    ).unwrap();
    (file, c)
}

fn issue(c: &Connection) -> String {
    create_group_invite(c, "g", "slot", Some("seed-user-root"))
        .unwrap()
        .token
}

#[test]
fn link_and_code_share_one_permanent_grant_but_legacy_deadlines_remain() {
    let (file, c) = fixture();
    assert!(!db::get_member(&c, "slot").unwrap().invite_pending);
    let code = issue(&c);
    assert!(db::get_member(&c, "slot").unwrap().invite_pending);
    let preview = preview_invite(&c, &code).unwrap();
    assert!(preview.valid);
    assert_eq!(preview.expires_at, 0);
    c.execute("UPDATE group_invites SET expires_at=1", [])
        .unwrap();
    drop(c);
    db::init_db(file.path()).unwrap();
    let c = open_db(file.path()).unwrap();
    let preview = preview_invite(&c, &code).unwrap();
    assert!(!preview.valid);
    assert!(!db::get_member(&c, "slot").unwrap().invite_pending);
    assert!(preview.group_name.is_empty() && preview.display_name.is_empty());
    assert!(accept_invite(&c, &code, "known").is_err());
    let old = create_group_invite(&c, "g", "slot2", None).unwrap();
    c.execute(
        "UPDATE group_invites SET expires_at=? WHERE member_id='slot2'",
        [db::now() + 86_400_000],
    )
    .unwrap();
    assert!(preview_invite(&c, &old.token).unwrap().valid);
    assert!(db::get_member(&c, "slot2").unwrap().invite_pending);
    accept_invite(&c, &old.token, "known").unwrap();
    assert!(!preview_invite(&c, &old.token).unwrap().valid);
}

#[test]
fn ignored_consume_rolls_back_membership() {
    let (_file, c) = fixture();
    let code = issue(&c);
    c.execute_batch(
        "CREATE TRIGGER ignored BEFORE UPDATE OF consumed_at ON group_invites
                    BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert!(accept_invite(&c, &code, "known").is_err());
    assert!(db::get_member(&c, "slot").unwrap().auth_user_id.is_none());
    assert!(preview_invite(&c, &code).unwrap().valid);
}

#[test]
fn only_admin_can_issue_for_active_unbound_user_in_matching_group() {
    let (_file, c) = fixture();
    assert!(create_group_invite(&c, "g", "slot", Some("known")).is_err());
    assert!(create_group_invite(&c, "other", "slot", None).is_err());
    let code = issue(&c);
    c.execute("UPDATE group_invites SET group_id='other'", [])
        .unwrap();
    assert!(!preview_invite(&c, &code).unwrap().valid);
    assert!(accept_invite(&c, &code, "known").is_err());
    c.execute("UPDATE members SET roster_hidden=1 WHERE id='slot2'", [])
        .unwrap();
    assert!(create_group_invite(&c, "g", "slot2", None).is_err());
}

fn signup(c: &Connection, token: &str, name: &str) -> Result<String, Failure> {
    register_hashed(c, token, name, "!", |_, _| Ok("signed".into())).map(|r| r.user_id)
}

fn new_accounts(c: &Connection) -> i64 {
    c.query_row(
        "SELECT count(*) FROM users WHERE id NOT IN ('seed-user-root','known')",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn registration_checks_setup_and_conflicts_and_rolls_back_account_on_partial_failure() {
    let (_file, c) = fixture();
    let code = issue(&c);
    c.execute(
        "INSERT INTO app_settings(key,value) VALUES('web_setup_pending','pending')",
        [],
    )
    .unwrap();
    assert_eq!(signup(&c, &code, "new"), Err(Failure::Forbidden));
    c.execute("DELETE FROM app_settings WHERE key='web_setup_pending'", [])
        .unwrap();
    assert_eq!(signup(&c, &code, " guest "), Err(Failure::Conflict));
    assert_eq!(signup(&c, &code, "ROOT"), Err(Failure::Conflict));
    assert!(register_hashed(&c, &code, "new", "!", |_, _| Err("signing failed".into())).is_err());
    c.execute_batch(
        "CREATE TRIGGER fail_consumption BEFORE UPDATE OF consumed_at ON group_invites
                     BEGIN SELECT RAISE(ABORT,'fail'); END;",
    )
    .unwrap();
    assert!(signup(&c, &code, "new").is_err());
    assert_eq!(new_accounts(&c), 0);
    assert!(db::get_member(&c, "slot").unwrap().auth_user_id.is_none());
    assert!(preview_invite(&c, &code).unwrap().valid);
    c.execute_batch("DROP TRIGGER fail_consumption").unwrap();
    let user = signup(&c, &code, " new ").unwrap();
    assert_eq!(new_accounts(&c), 1);
    assert!(!db::is_admin_user(&c, &user).unwrap());
    assert!(db::user_can_access_group(&c, &user, "g").unwrap());
    assert!(!db::user_can_access_group(&c, &user, "other").unwrap());
    assert_eq!(signup(&c, &code, "other"), Err(Failure::Forbidden));
    assert_eq!(
        revoke(&c, "seed-user-root", "g", "slot"),
        Err(Failure::Conflict)
    );
    assert!(db::user_can_access_group(&c, &user, "g").unwrap());
}

#[test]
fn revoked_member_stays_hidden_and_reactivation_does_not_revive_code() {
    let (file, c) = fixture();
    let code = issue(&c);
    assert_eq!(revoke(&c, "known", "g", "slot"), Err(Failure::Forbidden));
    assert_eq!(
        revoke(&c, "seed-user-root", "other", "slot"),
        Err(Failure::Conflict)
    );
    assert!(preview_invite(&c, &code).unwrap().valid);
    revoke(&c, "seed-user-root", "g", "slot").unwrap();
    assert_eq!(
        revoke(&c, "seed-user-root", "g", "slot"),
        Err(Failure::Conflict)
    );
    drop(c);
    db::init_db(file.path()).unwrap();
    let c = open_db(file.path()).unwrap();
    assert!(c.query_row("SELECT is_active=0 AND roster_hidden=1 AND auth_user_id IS NULL FROM members WHERE id='slot'",[],|r|r.get::<_,bool>(0)).unwrap());
    c.execute(
        "UPDATE members SET is_active=1,roster_hidden=0 WHERE id='slot'",
        [],
    )
    .unwrap();
    assert!(!preview_invite(&c, &code).unwrap().valid);
    assert_eq!(signup(&c, &code, "other"), Err(Failure::Forbidden));
    assert!(accept_invite(&c, &code, "known").is_err());
    assert_eq!(new_accounts(&c), 0);
}

#[test]
fn already_bound_placeholder_is_never_hidden_or_reassigned() {
    let (_file, c) = fixture();
    let code = issue(&c);
    c.execute(
        "UPDATE members SET auth_user_id='known' WHERE id='slot'",
        [],
    )
    .unwrap();
    assert_eq!(
        revoke(&c, "seed-user-root", "g", "slot"),
        Err(Failure::Conflict)
    );
    assert_eq!(signup(&c, &code, "other"), Err(Failure::Forbidden));
    assert!(db::user_can_access_group(&c, "known", "g").unwrap());
    assert!(c
        .query_row(
            "SELECT expires_at=0 FROM group_invites WHERE token=?1",
            [code],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}

fn race(
    file: &NamedTempFile,
    a: impl FnOnce(&Connection) -> bool + Send,
    b: impl FnOnce(&Connection) -> bool,
) -> (bool, bool) {
    let c1 = open_db(file.path()).unwrap();
    let c2 = open_db(file.path()).unwrap();
    let gate = Barrier::new(2);
    std::thread::scope(|s| {
        let start = &gate;
        let left = s.spawn(move || {
            start.wait();
            a(&c1)
        });
        gate.wait();
        let right = b(&c2);
        (left.join().unwrap(), right)
    })
}

#[test]
fn registration_races_another_signup_an_existing_login_and_revocation() {
    for action in ["signup", "accept", "revoke"] {
        let (file, c) = fixture();
        let code = issue(&c);
        let (registered, other) = race(
            &file,
            |c| signup(c, &code, "first").is_ok(),
            |c| match action {
                "signup" => signup(c, &code, "second").is_ok(),
                "accept" => accept_invite(c, &code, "known").is_ok(),
                _ => revoke(c, "seed-user-root", "g", "slot").is_ok(),
            },
        );
        assert_ne!(registered, other, "race with {action}");
        assert!(!preview_invite(&c, &code).unwrap().valid);
        assert_eq!(
            new_accounts(&c),
            i64::from(registered || action == "signup")
        );
        assert_eq!(
            db::user_can_access_group(&c, "known", "g").unwrap(),
            other && action == "accept"
        );
        let consumed = c
            .query_row(
                "SELECT consumed_at IS NOT NULL FROM group_invites WHERE token=?1",
                [&code],
                |r| r.get::<_, bool>(0),
            )
            .unwrap();
        assert_eq!(consumed, registered || action != "revoke");
    }
}

#[test]
fn two_codes_cannot_create_duplicate_membership_for_the_same_login() {
    let (file, c) = fixture();
    let a = issue(&c);
    let b = create_group_invite(&c, "g", "slot2", None).unwrap().token;
    let (first, second) = race(
        &file,
        |c| accept_invite(c, &a, "known").is_ok(),
        |c| accept_invite(c, &b, "known").is_ok(),
    );
    assert_ne!(first, second);
    assert_eq!(preview_invite(&c, &a).unwrap().valid, !first);
    assert_eq!(preview_invite(&c, &b).unwrap().valid, !second);
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM members WHERE group_id='g' AND auth_user_id='known'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn web_session_registration_is_atomic_with_invite_consumption() {
    use sha2::{Digest, Sha256};
    let (_file, conn) = fixture();
    let code = issue(&conn);
    conn.execute_batch(
        "CREATE TRIGGER ignore_session BEFORE INSERT ON app_settings
         WHEN NEW.key GLOB 'web_session_sha256:*'
         BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert!(matches!(signup(&conn, &code, "new"), Err(Failure::Storage)));
    assert_eq!(new_accounts(&conn), 0);
    assert!(preview_invite(&conn, &code).unwrap().valid);
    conn.execute_batch("DROP TRIGGER ignore_session").unwrap();
    let user = signup(&conn, &code, "new").unwrap();
    let digest = db::get_setting_str(&conn, &format!("web_session_sha256:{user}"))
        .unwrap()
        .unwrap();
    assert!(digest == format!("{:x}", Sha256::digest(b"signed")));
}

#[test]
fn archived_invite_survives_signup_recheck_and_can_still_be_revoked() {
    let (_file, c) = fixture();
    let code = issue(&c);
    let revoked = create_group_invite(&c, "g", "slot2", None).unwrap().token;
    assert!(super::registration_grant(&c, &code).is_ok());
    db::set_group_archived(&c, "g", true).unwrap();
    assert_eq!(signup(&c, &code, "new"), Err(Failure::Forbidden));
    assert_eq!(new_accounts(&c), 0);
    assert!(create_group_invite(&c, "g", "slot", None).is_err());
    assert!(accept_invite(&c, &code, "known").is_err());
    revoke(&c, "seed-user-root", "g", "slot2").unwrap();
    db::set_group_archived(&c, "g", false).unwrap();
    assert!(preview_invite(&c, &code).unwrap().valid);
    assert!(!preview_invite(&c, &revoked).unwrap().valid);
    signup(&c, &code, "new").unwrap();
    assert_eq!(new_accounts(&c), 1);
}
