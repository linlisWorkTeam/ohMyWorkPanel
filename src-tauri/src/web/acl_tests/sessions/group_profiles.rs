use super::account_management::{request, request_method, tokens};
use super::profile::{image, png_bytes};
use super::*;
use crate::db;
use serde_json::Value;

const LIST: &str = "/api/group-profiles";

fn change(name: &str) -> Value {
    json!({"name":name,"avatar":null})
}

async fn list(state: &Arc<AppState>, token: &str) -> Vec<Value> {
    request(state, token, LIST, Value::Null, 200)
        .await
        .as_array()
        .unwrap()
        .clone()
}

async fn put(state: &Arc<AppState>, token: &str, id: &str, input: Value, expected: u16) -> Value {
    request_method(
        state,
        token,
        "PUT",
        &format!("/api/groups/{id}/profile"),
        input,
        expected,
    )
    .await
}

#[tokio::test]
async fn group_profiles_preserve_history_and_avatar_scope_across_reopen() {
    let (file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    conn.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
            VALUES('chat','new','.','owner',2,'chat'),('other','Other','.','other-owner',3,'project');
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
            VALUES('owner','chat','user','Scoped','','',1,'u-scoped'),
            ('other-owner','other','user','Admin','','',1,'u-admin'),
            ('a','g','agent','A','','',1,NULL);
         INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
            VALUES('m','g','sm','old message','completed',1);"
    ).unwrap();
    db::set_setting_str(
        &conn,
        "web_account_profile:u-scoped",
        r#"{"nickname":"saved","avatar":null}"#,
    )
    .unwrap();
    assert_eq!(
        list(&state, &member).await,
        vec![
            json!({"groupId":"chat","name":"new","avatar":null,"canEdit":true,"canManage":true}),
            json!({"groupId":"g","name":"g","avatar":null,"canEdit":false,"canManage":false}),
        ]
    );
    put(&state, &member, "g", change("wrong"), 403).await;
    put(&state, &member, "other", change("wrong"), 403).await;
    let mut events = state.tx.subscribe();
    let name = "😀".repeat(64);
    let avatar = image(&png_bytes(64, true));
    let saved = put(
        &state,
        &member,
        "chat",
        json!({"name":format!(" {name} "),"avatar":avatar}),
        200,
    )
    .await;
    assert_eq!(
        saved,
        json!({"groupId":"chat","name":name,"avatar":image(&png_bytes(64,false)),"canEdit":true,"canManage":true})
    );
    let event: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "group_updated");
    assert_eq!(event["groupId"], "chat");
    assert!(!event.to_string().contains("base64"));
    put(&state, &admin, "g", change(&name), 200).await;
    assert_eq!(
        put(&state, &admin, "chat", change(&name), 200).await,
        json!({"groupId":"chat","name":name,"avatar":null,"canEdit":true,"canManage":true})
    );
    assert!(db::get_setting_str(&conn, "group_avatar:chat")
        .unwrap()
        .is_none());
    let new = put(
        &state,
        &admin,
        "g",
        json!({"name":name,"avatar":avatar}),
        200,
    )
    .await;
    drop(conn);
    db::init_db(file.path()).unwrap();
    let conn = open_db(file.path()).unwrap();
    assert!(list(&state, &admin).await.contains(&new));
    let current = list(&state, &member).await;
    assert!(current
        .iter()
        .any(|p| p["groupId"] == "g" && p["canEdit"] == false && p["avatar"] == saved["avatar"]));
    assert!(current
        .iter()
        .any(|p| p["groupId"] == "chat" && p["avatar"].is_null()));
    let group = db::get_group(&conn, "g").unwrap();
    assert_eq!(group.workspace_path, ".");
    assert_eq!(group.owner_member_id, "am");
    assert_eq!(db::get_member(&conn, "a").unwrap().display_name, "A");
    assert_eq!(
        conn.query_row("SELECT content FROM messages WHERE id='m'", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "old message"
    );
    assert_eq!(
        db::get_setting_str(&conn, "web_account_profile:u-scoped")
            .unwrap()
            .unwrap(),
        r#"{"nickname":"saved","avatar":null}"#
    );
}

#[tokio::test]
async fn group_profiles_require_live_access_and_protect_archived_and_guide_groups() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    conn.execute_batch("UPDATE groups SET owner_member_id='sm' WHERE id='g'")
        .unwrap();
    assert_eq!(list(&state, &member).await[0]["canEdit"], true);
    put(&state, &member, "g", change("mine"), 200).await;
    conn.execute_batch("UPDATE members SET roster_hidden=1 WHERE id='sm'")
        .unwrap();
    assert!(list(&state, &member).await.is_empty());
    put(&state, &member, "g", change("hidden"), 403).await;
    conn.execute_batch("UPDATE members SET roster_hidden=0,is_active=0 WHERE id='sm'")
        .unwrap();
    assert!(list(&state, &member).await.is_empty());
    put(&state, &member, "g", change("inactive"), 403).await;
    conn.execute_batch(
        "UPDATE members SET is_active=1 WHERE id='sm'; UPDATE groups SET archived=1 WHERE id='g'",
    )
    .unwrap();
    assert_eq!(list(&state, &member).await[0]["canEdit"], false);
    assert_eq!(list(&state, &member).await[0]["canManage"], true);
    put(&state, &member, "g", change("archived"), 403).await;
    put(&state, &admin, "g", change("archived"), 403).await;
    let id = crate::groups::guide::GROUP;
    assert!(list(&state, &admin)
        .await
        .iter()
        .any(|p| p["groupId"] == id && p["canEdit"] == false && p["canManage"] == false));
    put(&state, &admin, id, change("system"), 403).await;
    db::set_setting_str(&conn, "desktop_setup_step", "environment").unwrap();
    assert!(list(&state, &admin)
        .await
        .iter()
        .all(|p| p["groupId"] != id));
    let old = Arc::new(auth::WebSession::authenticate(&conn, &admin).unwrap());
    let _ = tokens(&state).await;
    let late_read = crate::web::group_profiles::list(
        State(state.clone()),
        axum::Extension(old.clone()),
        axum::extract::RawQuery(None),
    )
    .await;
    assert!(matches!(late_read, Err((StatusCode::UNAUTHORIZED, _))));
    let late_write = crate::web::group_profiles::update(
        State(state.clone()),
        axum::Extension(old),
        Path("g".into()),
        axum::extract::RawQuery(None),
        Json(change("stale")),
    )
    .await;
    assert!(matches!(late_write, Err((StatusCode::UNAUTHORIZED, _))));
    request(&state, &member, LIST, Value::Null, 401).await;
    put(&state, &admin, "g", change("late"), 401).await;
}

#[tokio::test]
async fn group_profiles_reject_bad_fields_and_roll_back_ignored_writes() {
    let (_file, state, conn) = fixture().await;
    let (admin, _member) = tokens(&state).await;
    let mut events = state.tx.subscribe();
    for invalid in [
        change("   "),
        change("a\tb"),
        change("end\n"),
        change(&"😀".repeat(65)),
        json!({"name":"missing"}),
        json!({"avatar":null}),
        json!({"name":"x","avatar":null,"groupId":"other"}),
        json!({"name":"x","avatar":"https://example.invalid/"}),
        json!({"name":"x","avatar":image(&png_bytes(65,false))}),
        json!({"name":"x","avatar":image(&[1,2,3])}),
    ] {
        put(&state, &admin, "g", invalid, 400).await;
    }
    conn.execute_batch("CREATE TRIGGER ignore_name BEFORE UPDATE OF name ON groups WHEN NEW.id='g' BEGIN SELECT RAISE(IGNORE); END;").unwrap();
    let replace = json!({"name":"x","avatar":image(&png_bytes(64,false))});
    put(&state, &admin, "g", replace.clone(), 500).await;
    assert!(db::get_setting_str(&conn, "group_avatar:g")
        .unwrap()
        .is_none());
    conn.execute_batch("DROP TRIGGER ignore_name; CREATE TRIGGER ignore_avatar BEFORE INSERT ON app_settings WHEN NEW.key='group_avatar:g' BEGIN SELECT RAISE(IGNORE); END;").unwrap();
    put(&state, &admin, "g", replace.clone(), 500).await;
    assert_eq!(db::get_group(&conn, "g").unwrap().name, "g");
    assert!(events.try_recv().is_err());
    conn.execute_batch("DROP TRIGGER ignore_avatar; CREATE TRIGGER ignore_clear BEFORE DELETE ON app_settings WHEN OLD.key='group_avatar:g' BEGIN SELECT RAISE(IGNORE); END;").unwrap();
    put(&state, &admin, "g", replace, 200).await;
    put(&state, &admin, "g", change("clear"), 500).await;
    assert_eq!(db::get_group(&conn, "g").unwrap().name, "x");
    assert!(db::get_setting_str(&conn, "group_avatar:g")
        .unwrap()
        .is_some());
    events.try_recv().unwrap();
    assert!(events.try_recv().is_err());
}

#[tokio::test]
async fn scene_configuration_requires_the_current_creator_even_for_admin() {
    let (file, state, c) = fixture().await;
    let (admin, member) = tokens(&state).await;
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
         VALUES('room','same','','creator',2,'chat');
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
         VALUES('creator','room','user','Owner','','',1,'u-scoped'),
               ('bot','room','chatbot','Bot','','',1,NULL);").unwrap();
    let path = "/api/groups/room/scene";
    let room = json!({"theme":"ocean","layout":"circle","revision":"",
        "actors":[{"memberId":"bot","tone":"blue","accessory":"ears"}]});
    request_method(&state, &admin, "PUT", path, room.clone(), 403).await;
    let mut invalid = room.clone();
    invalid["theme"] = json!("https://invalid.local/pixel");
    request_method(&state, &member, "PUT", path, invalid, 400).await;
    let mut extra = room.clone();
    extra["owner"] = json!("u-admin");
    request_method(&state, &member, "PUT", path, extra, 400).await;
    let saved = request_method(&state, &member, "PUT", path, room.clone(), 200).await;
    assert_ne!(saved["revision"], "");
    request_method(&state, &member, "PUT", path, room, 409).await;
    let view = request(&state, &admin, "/api/groups/room", Value::Null, 200).await;
    assert_eq!(view["scene"], saved);
    let reopened = db::open_db(file.path()).unwrap();
    assert_eq!(
        serde_json::to_value(db::group_state(&reopened, "room").unwrap().scene).unwrap(),
        saved
    );
    c.execute("UPDATE groups SET archived=1 WHERE id='room'", [])
        .unwrap();
    request_method(&state, &member, "PUT", path, saved.clone(), 403).await;
    c.execute_batch(
        "UPDATE groups SET archived=0 WHERE id='room';
      UPDATE members SET is_active=0 WHERE id='creator'",
    )
    .unwrap();
    request_method(&state, &member, "PUT", path, saved, 403).await;
}

#[tokio::test]
async fn scene_history_is_group_scoped_even_after_the_viewer_leaves() {
    let (_file, state, c) = fixture().await;
    let (admin, member) = tokens(&state).await;
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
         VALUES('room','same','','creator',2,'chat');
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
         VALUES('creator','room','user','Owner','','',1,'u-scoped'),
               ('bot','room','chatbot','Bot','','',1,NULL);").unwrap();
    let path = "/api/groups/room/scene/history?memberId=bot";
    let data = request(&state, &member, path, Value::Null, 200).await;
    assert_eq!(data["totalRuns"], 0);
    assert!(data["knownTokens"].is_null());
    request(
        &state,
        &admin,
        &format!("{path}&beforeRunId=unrelated"),
        Value::Null,
        400,
    )
    .await;
    request(
        &state,
        &member,
        "/api/groups/room/scene/history?memberId=creator",
        Value::Null,
        403,
    )
    .await;
    c.execute("UPDATE members SET is_active=0 WHERE id='creator'", [])
        .unwrap();
    request(&state, &member, path, Value::Null, 403).await;
    request(&state, &admin, path, Value::Null, 200).await;
}
