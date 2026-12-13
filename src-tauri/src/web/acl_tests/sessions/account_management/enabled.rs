use super::*;
use crate::db;

const ENABLED: &str = "/api/admin/accounts/u-scoped/enabled";
const STATUS: &str = "web_account_status:u-scoped";

pub(super) async fn set_enabled(state: &Arc<AppState>, admin: &str, enabled: bool, status: u16) {
    request(state, admin, ENABLED, json!({"enabled":enabled}), status).await;
}

#[tokio::test]
async fn enabled_route_requires_an_active_admin_and_another_existing_user() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    for enabled in [false, true] {
        set_enabled(&state, &member, enabled, 403).await;
        for (target, status) in [("u-admin", 400), ("missing", 404)] {
            request(
                &state,
                &admin,
                &format!("{ADMIN}/{target}/enabled"),
                json!({"enabled":enabled}),
                status,
            )
            .await;
        }
    }
    // Repeating enable is harmless, even after a fresh login.
    set_enabled(&state, &admin, true, 200).await;
    request(&state, &member, "/api/auth/verify", json!(null), 200).await;
    conn.execute("UPDATE users SET is_admin=0 WHERE id='u-admin'", [])
        .unwrap();
    set_enabled(&state, &admin, false, 403).await;
    assert!(db::get_setting_str(&conn, STATUS).unwrap().is_none());
}

#[tokio::test]
async fn enabled_state_persists_and_password_reset_never_restores_access() {
    let (file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    request(&state, &member, "/api/presence/heartbeat", json!({}), 200).await;
    set_enabled(&state, &admin, false, 200).await;
    assert!(!state.presence.is_online("u-scoped"));
    let data = request(&state, &admin, ADMIN, json!(null), 200).await;
    assert!(data.as_array().unwrap().contains(&json!({"id":"u-scoped","username":"scoped_u","isAdmin":false,"online":false,"isSelf":false,"disabled":true})));
    assert!(stored(&conn, "u-scoped").is_none());
    assert_eq!(
        db::get_setting_str(&conn, STATUS).unwrap().as_deref(),
        Some("disabled")
    );
    assert!(db::get_member(&conn, "sm").unwrap().is_active);
    assert!(db::get_groups_for_user(&conn, "u-scoped")
        .unwrap()
        .is_empty());
    assert!(db::require_group_access(&conn, "u-scoped", "g").is_err());
    request(&state, &member, "/api/groups", json!(null), 401).await;
    request(&state, &admin, RESET, json!({"newPassword":NEW}), 200).await;
    drop(conn);
    db::init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    assert!(matches!(
        sign_in(&state, "scoped_u", NEW).await,
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    // Simulate a stale settings row restored externally before re-enabling.
    conn.execute(
        "INSERT INTO app_settings(key,value) VALUES('web_session_sha256:u-scoped',?1)",
        [digest(&member)],
    )
    .unwrap();
    request(&state, &member, "/api/groups", json!(null), 401).await;
    set_enabled(&state, &admin, true, 200).await;
    request(&state, &member, "/api/groups", json!(null), 401).await;
    assert!(stored(&conn, "u-scoped").is_none());
    assert!(db::get_setting_str(&conn, STATUS).unwrap().is_none());
    assert!(db::user_can_access_group(&conn, "u-scoped", "g").unwrap());
    assert!(sign_in(&state, "scoped_u", NEW).await.is_ok());
}

#[tokio::test]
async fn disabled_accounts_cannot_claim_an_invitation_or_be_linked() {
    let (_file, state, conn) = fixture().await;
    conn.execute_batch(
        "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
         VALUES('slot','g','user','Invite','','',1);
         INSERT INTO app_settings(key,value) VALUES('web_account_status:u-alone','disabled');"
    ).unwrap();
    let admin = sign_in(&state, "admin_u", OLD).await.unwrap().0.token;
    request(
        &state,
        &admin,
        "/api/groups/g/members",
        json!({
            "groupId":"g","displayName":"Other","roleDescription":"",
            "kind":"user","existingAuthUserId":"u-alone"
        }),
        403,
    )
    .await;
    let code = invites::create_group_invite(&conn, "g", "slot", Some("u-admin"))
        .unwrap()
        .token;
    assert!(!db::list_joinable_users(&conn, "g")
        .unwrap()
        .iter()
        .any(|u| u.id == "u-alone"));
    assert!(db::resolve_user_member_auth_id(&conn, "g", Some("u-alone"), None, None).is_err());
    assert!(invites::accept_invite(&conn, &code, "u-alone").is_err());
    assert!(invites::preview_invite(&conn, &code).unwrap().valid);
    conn.execute(
        "DELETE FROM app_settings WHERE key='web_account_status:u-alone'",
        [],
    )
    .unwrap();
    assert!(invites::accept_invite(&conn, &code, "u-alone").is_ok());
}

#[tokio::test]
async fn disabled_admin_cannot_finish_an_earlier_login_or_use_existing_permissions() {
    let (_file, state, mut conn) = fixture().await;
    let (admin, _member) = tokens(&state).await;
    let hash: String = conn
        .query_row(
            "SELECT password_hash FROM users WHERE id='u-admin'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    conn.execute(
        "INSERT INTO app_settings(key,value) VALUES('web_account_status:u-admin','disabled')",
        [],
    )
    .unwrap();
    assert!(!db::is_admin_user(&conn, "u-admin").unwrap());
    assert!(!db::user_can_access_group(&conn, "u-admin", "g").unwrap());
    assert!(auth::finish_login(&mut conn, "u-admin", "admin_u", &hash)
        .unwrap()
        .is_none());
    assert!(auth::WebSession::authenticate(&conn, &admin).is_err());
}

#[tokio::test]
async fn disabling_and_reenabling_cancel_waiters_atomically_and_wake_after_commit() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    state
        .sched
        .scheduling_groups
        .lock()
        .unwrap()
        .insert("g".into());
    conn.execute_batch(
        "UPDATE groups SET group_kind='chat' WHERE id='g';
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
         VALUES('agent','g','agent','Bot','','',1);
         INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
         VALUES('mine','g','sm','test','completed',1);
         INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at)
         VALUES('waiting','g','mine','agent',0,'queued',1);
         CREATE TRIGGER fail_revoke BEFORE DELETE ON app_settings
         WHEN OLD.key='web_session_sha256:u-scoped' BEGIN SELECT RAISE(ABORT,'rollback'); END;",
    )
    .unwrap();
    let status = || {
        conn.query_row("SELECT status FROM task_runs WHERE id='waiting'", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap()
    };
    let mut events = state.tx.subscribe();
    set_enabled(&state, &admin, false, 500).await;
    assert_eq!(status(), "queued");
    assert!(db::get_setting_str(&conn, STATUS).unwrap().is_none());
    assert!(auth::WebSession::authenticate(&conn, &member).is_ok());
    assert!(events.try_recv().is_err());
    conn.execute_batch("DROP TRIGGER fail_revoke").unwrap();
    set_enabled(&state, &admin, false, 200).await;
    assert_eq!(status(), "cancelled");
    let wake: serde_json::Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(wake["kind"], "refresh");
    assert_eq!(wake["groupId"], "g");
    conn.execute(
        "UPDATE task_runs SET status='queued',completed_at=NULL WHERE id='waiting'",
        [],
    )
    .unwrap();
    set_enabled(&state, &admin, true, 200).await;
    assert_eq!(status(), "cancelled");
}

#[tokio::test]
async fn enabling_preserves_a_membership_revocation_and_requires_a_new_session() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let admin = Arc::new(auth::WebSession::authenticate(&conn, &admin).unwrap());
    let prior = Arc::new(auth::WebSession::authenticate(&conn, &member).unwrap());
    let (updates, _) = watch::channel(());
    let mut rx = start(&state, &prior, &updates);
    connected(&mut rx, true).await;
    let change = |enabled: bool| {
        crate::web::account_management::set_enabled(
            State(state.clone()),
            axum::Extension(admin.clone()),
            axum::Extension(updates.clone()),
            Path("u-scoped".into()),
            Json(serde_json::from_value(json!({"enabled":enabled})).unwrap()),
        )
    };
    let Json(()) = change(false).await.unwrap();
    closed(&mut rx).await;
    conn.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
        .unwrap();
    let Json(()) = change(true).await.unwrap();
    assert!(matches!(
        prior.check(&conn),
        Err(auth::SessionError::Invalid)
    ));
    let fresh = sign_in(&state, "scoped_u", OLD).await.unwrap().0.token;
    request(&state, &fresh, "/api/groups/g", json!(null), 403).await;
    assert!(!db::get_member(&conn, "sm").unwrap().is_active);
}
