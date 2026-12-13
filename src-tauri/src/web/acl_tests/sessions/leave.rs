use super::account_management::{request, tokens};
use super::*;
use crate::db;

const LEAVE: &str = "/api/groups/g/leave";
const OTHER: &str = "/api/groups/other/leave";

pub(super) async fn enrolled() -> (
    NamedTempFile,
    Arc<AppState>,
    rusqlite::Connection,
    String,
    String,
) {
    let (file, state, conn) = fixture().await;
    // Keep the scheduler occupied so no adapters can run after commit.
    state
        .sched
        .scheduling_groups
        .lock()
        .unwrap()
        .extend(["g".to_string(), "other".to_string()]);
    conn.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
           VALUES('other','Other','.','owner',2,'chat');
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
           VALUES ('owner','other','user','Owner','','',1,'u-alone'),
                  ('sm2','other','user','Scoped','','',1,'u-scoped'),
                  ('bot','g','agent','Agent','','',1,NULL),
                  ('bot2','other','agent','Agent','','',1,NULL);
         INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
           VALUES('mine','g','sm','Original','completed',1),
                 ('other-message','g','am','Theirs','completed',1),
                 ('elsewhere','other','sm2','Other group','completed',1);
         INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at)
           VALUES('waiting','g','mine','bot',0,'queued',1),
                 ('working','g','mine','bot',0,'running',1),
                 ('peer','g','other-message','bot',0,'queued',1),
                 ('remote','other','elsewhere','bot2',0,'queued',1);"
    ).unwrap();
    for id in ["waiting", "working", "peer"] {
        db::insert_run_event(&conn, id, "user_dispatch", "{}").unwrap();
    }
    let (admin, member) = tokens(&state).await;
    (file, state, conn, admin, member)
}

pub(super) fn status(conn: &rusqlite::Connection, id: &str) -> String {
    conn.query_row("SELECT status FROM task_runs WHERE id=?1", [id], |r| {
        r.get(0)
    })
    .unwrap()
}

#[tokio::test]
async fn leave_preserves_account_history_running_work_and_other_groups() {
    let (file, state, conn, admin, member) = enrolled().await;
    let mut events = state.tx.subscribe();
    request(&state, &member, LEAVE, json!({}), 200).await;
    let event = events.try_recv().unwrap();
    let change: serde_json::Value = serde_json::from_str(&event).unwrap();
    assert_eq!(change["kind"], "member_removed");
    assert_eq!(change["groupId"], "g");
    assert!(!audience::visible(&conn, "u-scoped", &event));
    assert!(audience::visible(&conn, "u-admin", &event));
    assert_eq!(status(&conn, "waiting"), "cancelled");
    assert_eq!(status(&conn, "working"), "running");
    assert_eq!(status(&conn, "peer"), "queued");
    assert_eq!(status(&conn, "remote"), "queued");
    let former = db::get_member(&conn, "sm").unwrap();
    assert!(!former.is_active);
    assert_eq!(former.display_name, "Scoped");
    assert_eq!(former.auth_user_id.as_deref(), Some("u-scoped"));
    let group = request(&state, &admin, "/api/groups/g", json!(null), 200).await;
    assert!(group["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|msg| msg["id"] == "mine"
            && msg["content"] == "Original"
            && msg["senderMemberId"] == "sm"));
    request(&state, &member, "/api/groups/g", json!(null), 403).await;
    request(&state, &member, LEAVE, json!({}), 403).await;
    let groups = request(&state, &member, "/api/groups", json!(null), 200).await;
    assert_eq!(groups.as_array().unwrap().len(), 1);
    assert_eq!(groups[0]["id"], "other");
    request(&state, &member, OTHER, json!({}), 200).await;
    assert_eq!(status(&conn, "remote"), "cancelled");
    drop(conn);
    db::init_db(file.path()).unwrap();
    request(&state, &member, "/api/auth/verify", json!(null), 200).await;
    assert_eq!(
        request(&state, &member, "/api/groups", json!(null), 200).await,
        json!([])
    );
    request(&state, &member, "/api/groups/other", json!(null), 403).await;
}

#[tokio::test]
async fn leave_rejects_identity_parameters_and_unknown_fields_without_side_effects() {
    let (_file, state, conn, _admin, member) = enrolled().await;
    let mut events = state.tx.subscribe();
    for data in [
        json!({"memberId":"am"}),
        json!({"member_id":"sm"}),
        json!({"extra":true}),
        json!([]),
    ] {
        request(&state, &member, LEAVE, data, 400).await;
    }
    request(
        &state,
        &member,
        &format!("{LEAVE}?memberId=am"),
        json!({}),
        400,
    )
    .await;
    assert!(db::get_member(&conn, "sm").unwrap().is_active);
    assert!(db::get_member(&conn, "am").unwrap().is_active);
    assert_eq!(status(&conn, "waiting"), "queued");
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn leave_requires_one_real_visible_membership_and_protects_owner_and_system_groups() {
    let (_file, state, conn, admin, member) = enrolled().await;
    request(&state, &admin, LEAVE, json!({}), 403).await;
    request(&state, &admin, OTHER, json!({}), 403).await;
    request(&state, &member, "/api/groups/missing/leave", json!({}), 403).await;
    conn.execute("UPDATE groups SET owner_member_id='sm' WHERE id='g'", [])
        .unwrap();
    request(&state, &member, LEAVE, json!({}), 403).await;
    conn.execute(
        "UPDATE groups SET owner_member_id='am', is_system=1 WHERE id='g'",
        [],
    )
    .unwrap();
    request(&state, &member, LEAVE, json!({}), 403).await;
    conn.execute_batch(
        "UPDATE groups SET is_system=0 WHERE id='g';
         UPDATE members SET kind='agent' WHERE id='sm';",
    )
    .unwrap();
    request(&state, &member, LEAVE, json!({}), 403).await;
    conn.execute_batch("UPDATE members SET kind='user', roster_hidden=1 WHERE id='sm';")
        .unwrap();
    request(&state, &member, LEAVE, json!({}), 403).await;
    conn.execute_batch(
        "UPDATE members SET roster_hidden=0 WHERE id='sm';
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
           VALUES('duplicate','g','user','Scoped','','',1,'u-scoped');"
    ).unwrap();
    request(&state, &member, LEAVE, json!({}), 403).await;
    assert!(db::get_member(&conn, "sm").unwrap().is_active);
    assert!(db::get_member(&conn, "duplicate").unwrap().is_active);
    assert_eq!(status(&conn, "waiting"), "queued");
}

#[tokio::test]
async fn leaving_as_an_admin_changes_only_the_personal_membership() {
    let (_file, state, conn, admin, _member) = enrolled().await;
    conn.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
           VALUES('admin2','other','user','Admin','','',1,'u-admin')",[]).unwrap();
    request(&state, &admin, OTHER, json!({}), 200).await;
    assert!(!db::get_member(&conn, "admin2").unwrap().is_active);
    assert!(db::get_member(&conn, "sm2").unwrap().is_active);
    assert!(db::is_admin_user(&conn, "u-admin").unwrap());
    request(&state, &admin, "/api/groups/other", json!(null), 200).await;
    request(&state, &admin, OTHER, json!({}), 403).await;
}

#[tokio::test]
async fn leave_rolls_back_queue_changes_if_membership_update_is_ignored() {
    let (_file, state, conn, _admin, member) = enrolled().await;
    let mut events = state.tx.subscribe();
    conn.execute_batch(
        "CREATE TRIGGER block_leave BEFORE UPDATE OF is_active ON members
        WHEN OLD.id='sm' BEGIN SELECT RAISE(IGNORE);END;",
    )
    .unwrap();
    request(&state, &member, LEAVE, json!({}), 500).await;
    assert!(db::get_member(&conn, "sm").unwrap().is_active);
    assert_eq!(status(&conn, "waiting"), "queued");
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn leave_rechecks_session_inside_the_write_transaction() {
    let (_file, state, conn, _admin, member) = enrolled().await;
    // Emulate a login replacement after middleware but before the handler.
    let old = auth::WebSession::authenticate(&conn, &member).unwrap();
    let _ = tokens(&state).await;
    let result = leave_group_web(
        State(state.clone()),
        axum::Extension(Arc::new(old)),
        Path("g".into()),
        axum::extract::RawQuery(None),
        Json(json!({})),
    )
    .await;
    assert!(matches!(result, Err((StatusCode::UNAUTHORIZED, _))));
    assert!(db::get_member(&conn, "sm").unwrap().is_active);
    assert_eq!(status(&conn, "waiting"), "queued");
}

#[tokio::test]
async fn archived_members_can_leave_or_close_an_account_and_admins_can_still_disable_it() {
    for leave in [true, false] {
        let (_file, state, conn) = fixture().await;
        state
            .sched
            .scheduling_groups
            .lock()
            .unwrap()
            .insert("g".into());
        db::set_group_archived(&conn, "g", true).unwrap();
        let (admin, member) = tokens(&state).await;
        if leave {
            request(&state, &member, LEAVE, json!({}), 200).await;
        } else {
            for enabled in [false, true] {
                request(
                    &state,
                    &admin,
                    "/api/admin/accounts/u-scoped/enabled",
                    json!({"enabled":enabled}),
                    200,
                )
                .await;
                assert_eq!(
                    db::user_can_access_group(&conn, "u-scoped", "g").unwrap(),
                    enabled
                );
            }
            let (_, member) = tokens(&state).await;
            request(
                &state,
                &member,
                "/api/account/close",
                json!({"currentPassword":"temporary test password"}),
                200,
            )
            .await;
        }
        assert!(db::group_archived(&conn, "g").unwrap());
        assert!(!db::user_can_access_group(&conn, "u-scoped", "g").unwrap());
        assert!(!db::get_member(&conn, "sm").unwrap().is_active);
    }
}
