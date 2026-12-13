use super::*;
use crate::db;

const CLOSE: &str = "/api/account/close";
const DELETE: &str = "/api/admin/accounts/u-scoped/delete";

fn own() -> serde_json::Value {
    json!({"currentPassword":OLD})
}
fn target() -> serde_json::Value {
    json!({"username":"scoped_u"})
}

#[tokio::test]
async fn confirmation_and_last_usable_admin_are_required() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    request(&state, &member, DELETE, target(), 403).await;
    request(
        &state,
        &admin,
        "/api/admin/accounts/u-admin/delete",
        json!({"username":"admin_u"}),
        400,
    )
    .await;
    request(&state, &admin, DELETE, json!({"username":"another"}), 400).await;
    request(
        &state,
        &member,
        CLOSE,
        json!({"currentPassword":"incorrect"}),
        400,
    )
    .await;
    // The locked built-in root and disabled administrators cannot take over.
    request(&state, &admin, CLOSE, own(), 409).await;
    conn.execute("UPDATE users SET is_admin=1 WHERE id='u-scoped'", [])
        .unwrap();
    enabled::set_enabled(&state, &admin, false, 200).await;
    request(&state, &admin, CLOSE, own(), 409).await;
    enabled::set_enabled(&state, &admin, true, 200).await;
    let next = sign_in(&state, "scoped_u", OLD).await.unwrap().0.token;
    request(&state, &admin, CLOSE, own(), 200).await;
    request(&state, &admin, "/api/auth/verify", json!(null), 401).await;
    request(&state, &next, CLOSE, own(), 409).await;
    let group = db::get_group(&conn, "g").unwrap();
    assert_eq!(group.owner_member_id, "am");
    let member = db::get_member(&conn, "am").unwrap();
    assert_eq!(member.display_name, "Admin（已删除）");
    assert!(!member.is_active);
}

#[tokio::test]
async fn delete_disabled_account_is_final_and_preserves_attribution() {
    let (file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    conn.execute(
        "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
                  VALUES('author','g','sm','original','completed',1)",
        [],
    )
    .unwrap();
    enabled::set_enabled(&state, &admin, false, 200).await;
    request(&state, &admin, DELETE, target(), 200).await;
    drop(conn);
    db::init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    assert_eq!(
        db::get_setting_str(&conn, "web_account_status:u-scoped")
            .unwrap()
            .as_deref(),
        Some("deleted")
    );
    assert!(matches!(
        sign_in(&state, "scoped_u", OLD).await,
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    request(&state, &member, "/api/auth/verify", json!(null), 401).await;
    request(&state, &admin, DELETE, target(), 404).await;
    request(&state, &admin, RESET, json!({"newPassword":NEW}), 404).await;
    enabled::set_enabled(&state, &admin, true, 404).await;
    enabled::set_enabled(&state, &admin, false, 404).await;
    let accounts = request(&state, &admin, ADMIN, json!(null), 200).await;
    assert!(!accounts
        .as_array()
        .unwrap()
        .iter()
        .any(|a| a["id"] == "u-scoped"));
    let data = request(&state, &admin, "/api/groups/g", json!(null), 200).await;
    let author = data["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "sm")
        .unwrap();
    assert_eq!(author["displayName"], "Scoped（已删除）");
    assert_eq!(author["isActive"], false);
    let original: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM members m JOIN messages t ON t.sender_member_id=m.id
          WHERE m.id='sm' AND m.display_name='Scoped' AND m.auth_user_id='u-scoped'
            AND t.id='author' AND t.content='original')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(original);
    assert!(db::hard_delete_member(&conn, "g", "sm").is_err());
    assert!(db::resolve_user_member_auth_id(&conn, "g", Some("u-scoped"), None, None).is_err());
    assert!(
        db::resolve_user_member_auth_id(&conn, "g", None, Some("scoped_u"), Some(NEW)).is_err()
    );
    assert!(!db::list_joinable_users(&conn, "g")
        .unwrap()
        .iter()
        .any(|u| u.id == "u-scoped"));
}

#[tokio::test]
async fn self_close_keeps_running_work_and_rolls_back_on_revocation_failure() {
    let (_file, state, conn) = fixture().await;
    let (_admin, member) = tokens(&state).await;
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
         VALUES('waiting','g','mine','agent',0,'queued',1),('working','g','mine','agent',0,'running',1);
         CREATE TRIGGER fail_revoke BEFORE DELETE ON app_settings
         WHEN OLD.key='web_session_sha256:u-scoped' BEGIN SELECT RAISE(ABORT,'rollback'); END;"
    ).unwrap();
    let status = |id: &str| {
        conn.query_row("SELECT status FROM task_runs WHERE id=?1", [id], |r| {
            r.get::<_, String>(0)
        })
        .unwrap()
    };
    let mut events = state.tx.subscribe();
    request(&state, &member, CLOSE, own(), 500).await;
    assert_eq!(status("waiting"), "queued");
    assert!(db::get_setting_str(&conn, "web_account_status:u-scoped")
        .unwrap()
        .is_none());
    assert!(db::get_member(&conn, "sm").unwrap().is_active);
    assert!(events.try_recv().is_err());
    conn.execute_batch("DROP TRIGGER fail_revoke").unwrap();
    request(&state, &member, CLOSE, own(), 200).await;
    assert_eq!(status("waiting"), "cancelled");
    assert_eq!(status("working"), "running");
    assert!(stored(&conn, "u-scoped").is_none());
    request(&state, &member, "/api/groups", json!(null), 401).await;
}

#[tokio::test]
async fn root_tombstone_survives_configured_bootstrap_and_preserves_seed_owner() {
    let (file, state, conn) = fixture().await;
    let (admin, _member) = tokens(&state).await;
    db::init_db_with_admin_password(file.path(), Some(OLD)).unwrap();
    let root = sign_in(&state, "root", OLD).await.unwrap().0.token;
    request(
        &state,
        &admin,
        "/api/admin/accounts/seed-user-root/delete",
        json!({"username":"root"}),
        200,
    )
    .await;
    drop(conn);
    db::init_db_with_admin_password(file.path(), Some(NEW)).unwrap();
    let conn = open_db(file.path()).unwrap();
    assert!(!db::is_admin_user(&conn, "seed-user-root").unwrap());
    assert!(matches!(
        sign_in(&state, "root", NEW).await,
        Err((StatusCode::UNAUTHORIZED, _))
    ));
    request(&state, &root, "/api/groups", json!(null), 401).await;
    let owner = db::get_member(&conn, "seed-member-owner-root").unwrap();
    assert_eq!(owner.display_name, "root（已删除）");
    assert!(!owner.is_active);
}

#[tokio::test]
async fn deletion_closes_idle_tabs_and_never_reassigns_a_reserved_name() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let caller = Arc::new(auth::WebSession::authenticate(&conn, &admin).unwrap());
    let prior = Arc::new(auth::WebSession::authenticate(&conn, &member).unwrap());
    let (updates, _) = watch::channel(());
    let mut rx = start(&state, &prior, &updates);
    connected(&mut rx, true).await;
    let Json(()) = crate::web::account_management::delete(
        State(state.clone()),
        axum::Extension(caller),
        axum::Extension(updates),
        Path("u-scoped".into()),
        Json(serde_json::from_value(target()).unwrap()),
    )
    .await
    .unwrap();
    closed(&mut rx).await;
    assert!(!state.presence.is_online("u-scoped"));
    conn.execute(
        "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
         VALUES('slot','g','user','Next','','',1)",[]
    ).unwrap();
    let invite = invites::create_group_invite(&conn, "g", "slot", Some("u-admin")).unwrap();
    assert!(matches!(
        invites::register(&conn, &invite.token, "scoped_u", NEW),
        Err(invites::Failure::Conflict)
    ));
    assert!(invites::preview_invite(&conn, &invite.token).unwrap().valid);
}
