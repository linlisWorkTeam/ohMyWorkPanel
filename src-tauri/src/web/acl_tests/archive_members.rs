use super::*;
use crate::db;
use serde_json::Value;

async fn archived() -> (NamedTempFile, Arc<AppState>, rusqlite::Connection) {
    let (file, state) = test_state().await;
    state
        .sched
        .scheduling_groups
        .lock()
        .unwrap()
        .insert("g".into());
    let conn = open_db(file.path()).unwrap();
    conn.execute_batch(
        "UPDATE groups SET archived=1,workspace_path='',admin_member_id='lead' WHERE id='g';
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
           VALUES('lead','g','agent','Lead','','',1),('next','g','agent','Next','','',1),
                 ('bot','g','chatbot','Chat','','',1),('slot','g','user','Guest','','',1);
         INSERT INTO agent_profiles(member_id,adapter,updated_at) VALUES('lead','codex',1),('next','claude-code',1);"
    ).unwrap();
    (file, state, conn)
}

async fn add(
    state: &Arc<AppState>,
    mut input: Value,
) -> Result<Json<MemberWithInvite>, (StatusCode, String)> {
    input["groupId"] = json!("g");
    input["displayName"] = json!("Proposed");
    input["roleDescription"] = json!("");
    add_member_web(
        State(state.clone()),
        claims("u-admin", "admin_u"),
        Path("g".into()),
        Json(serde_json::from_value(input).unwrap()),
    )
    .await
}

#[tokio::test]
async fn archive_members_reject_new_accounts_invites_agents_and_bots_and_allow_after_restore() {
    let (_file, state, conn) = archived().await;
    let mut events = state.tx.subscribe();
    for input in [
        json!({"kind":"user","existingAuthUserId":"u-alone"}),
        json!({"kind":"user","loginUsername":"proposed","loginPassword":"never stored"}),
        json!({"kind":"user","invite":true}),
        json!({"kind":"agent","adapter":"mock"}),
        json!({"kind":"chatbot"}),
    ] {
        assert!(matches!(
            add(&state, input).await,
            Err((StatusCode::FORBIDDEN, _))
        ));
    }
    assert!(events.try_recv().is_err());
    let count: i64 = conn
        .query_row(
            "SELECT (SELECT count(*) FROM users WHERE username='proposed')+
                (SELECT count(*) FROM members WHERE group_id='g' AND display_name='Proposed')+
                (SELECT count(*) FROM group_invites WHERE group_id='g')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    db::set_group_archived(&conn, "g", false).unwrap();
    let Json(added) = add(
        &state,
        json!({"kind":"user","existingAuthUserId":"u-alone"}),
    )
    .await
    .unwrap();
    assert_eq!(added.member.auth_user_id.as_deref(), Some("u-alone"));
}

#[tokio::test]
async fn archive_members_stop_reassignment_agent_removal_and_purge_but_keep_user_revocation() {
    let (_file, state, conn) = archived().await;
    let actor = || claims("u-admin", "admin_u");
    let member = |id: &str| Path(("g".to_string(), id.to_string()));
    let session = admin_session(&state);
    let reassign = || {
        set_admin_web(
            State(state.clone()),
            session.clone(),
            Path("g".into()),
            Json(json!({"memberId":"next"})),
        )
    };
    assert!(matches!(reassign().await, Err((StatusCode::FORBIDDEN, _))));
    for id in ["next", "bot", "slot"] {
        assert!(matches!(
            remove_member_web(State(state.clone()), actor(), member(id)).await,
            Err((StatusCode::FORBIDDEN, _))
        ));
        assert!(db::get_member(&conn, id).unwrap().is_active);
    }
    assert_eq!(
        db::get_group(&conn, "g")
            .unwrap()
            .admin_member_id
            .as_deref(),
        Some("lead")
    );
    let _ = remove_member_web(State(state.clone()), actor(), member("sm"))
        .await
        .unwrap();
    assert!(!db::user_can_access_group(&conn, "u-scoped", "g").unwrap());
    for id in ["next", "sm"] {
        assert!(matches!(
            purge_member_web(State(state.clone()), actor(), member(id)).await,
            Err((StatusCode::FORBIDDEN, _))
        ));
        assert!(db::get_member(&conn, id).is_ok());
    }
    db::set_group_archived(&conn, "g", false).unwrap();
    let _ = reassign().await.unwrap();
    assert_eq!(
        db::get_group(&conn, "g")
            .unwrap()
            .admin_member_id
            .as_deref(),
        Some("next")
    );
}

#[tokio::test]
async fn archive_members_registration_and_acceptance_fail_without_consuming_the_invitation() {
    let (_file, state, conn) = archived().await;
    db::set_group_archived(&conn, "g", false).unwrap();
    let token = db::create_group_invite(&conn, "g", "slot", Some("u-admin"))
        .unwrap()
        .token;
    db::set_group_archived(&conn, "g", true).unwrap();
    let preview = db::preview_invite(&conn, &token).unwrap();
    assert!(!preview.valid && preview.group_name.is_empty() && preview.display_name.is_empty());
    assert_eq!(preview.reason.as_deref(), Some("群已归档，请先恢复群。"));
    let input = serde_json::from_value(
        json!({"username":"proposed","password":"never stored","inviteToken":token}),
    )
    .unwrap();
    assert!(matches!(
        register(State(state.clone()), Json(input)).await,
        Err((StatusCode::FORBIDDEN, _))
    ));
    let accept = || {
        accept_invite_web(
            State(state.clone()),
            claims("u-alone", "alone_u"),
            Path(token.clone()),
        )
    };
    assert!(matches!(accept().await, Err((StatusCode::FORBIDDEN, _))));
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM users WHERE username='proposed'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert!(db::get_member(&conn, "slot")
        .unwrap()
        .auth_user_id
        .is_none());
    db::set_group_archived(&conn, "g", false).unwrap();
    assert!(accept().await.is_ok());
}

#[tokio::test]
async fn archive_members_adapter_failure_after_restore_does_not_publish_a_partial_member() {
    let (_file, state, conn) = archived().await;
    db::set_group_archived(&conn, "g", false).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER break_adapter BEFORE INSERT ON agent_profiles
        BEGIN SELECT RAISE(ABORT,'failure'); END;",
    )
    .unwrap();
    let mut events = state.tx.subscribe();
    let result = add(&state, json!({"kind":"agent","adapter":"mock"})).await;
    assert!(matches!(
        result,
        Err((StatusCode::INTERNAL_SERVER_ERROR, _))
    ));
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM members WHERE group_id='g' AND display_name='Proposed'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    assert!(events.try_recv().is_err());
}
