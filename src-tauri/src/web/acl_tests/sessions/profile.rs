use super::account_management::{request, request_method, tokens};
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;

const SELF: &str = "/api/account/profile";
const GROUP: &str = "/api/groups/g/account-profiles";
const OTHER: &str = "/api/groups/other/account-profiles";

fn profile(name: &str) -> Value {
    json!({"nickname":name,"avatar":null})
}

async fn put(state: &Arc<AppState>, token: &str, body: Value, status: u16) -> Value {
    request_method(state, token, "PUT", SELF, body, status).await
}

async fn get(state: &Arc<AppState>, token: &str, path: &str) -> Value {
    request(state, token, path, Value::Null, 200).await
}

pub(super) fn png_bytes(size: u32, metadata: bool) -> Vec<u8> {
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, size, size);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    if metadata {
        encoder
            .add_text_chunk("note".into(), "metadata-marker".into())
            .unwrap();
    }
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[20, 60, 80, 255].repeat((size * size) as usize))
        .unwrap();
    writer.finish().unwrap();
    output
}

pub(super) fn image(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(bytes))
}

#[tokio::test]
async fn web_profile_is_personal_and_persistent_after_reopen() {
    let (file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    assert_eq!(get(&state, &member, SELF).await, profile(""));
    let mut events = state.tx.subscribe();
    let nickname = "山".repeat(32);
    let data = profile(&format!("  {nickname}  "));
    assert_eq!(put(&state, &member, data, 200).await, profile(&nickname));
    let event: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "member_updated");
    assert_eq!(event["groupId"], "g");
    assert!(!event.to_string().contains(&nickname));
    drop(conn);
    crate::db::init_db(file.path()).unwrap();
    assert_eq!(get(&state, &member, SELF).await, profile(&nickname));
    assert_eq!(get(&state, &admin, SELF).await, profile(""));
    assert_eq!(
        get(&state, &member, "/api/auth/verify").await["username"],
        "scoped_u"
    );
    assert_eq!(
        crate::db::get_member(&open_db(file.path()).unwrap(), "sm")
            .unwrap()
            .display_name,
        "Scoped"
    );
    assert_eq!(put(&state, &member, profile("   "), 200).await, profile(""));
    assert_eq!(get(&state, &admin, GROUP).await, json!([]));
}

#[tokio::test]
async fn web_profile_rejects_invalid_data_and_never_clobbers_previous_values() {
    let (_file, state, conn) = fixture().await;
    let (_admin, member) = tokens(&state).await;
    put(&state, &member, profile("before"), 200).await;
    let mut events = state.tx.subscribe();
    request_method(
        &state,
        &member,
        "PUT",
        "/api/account/profile?userId=u-admin",
        profile("bad"),
        400,
    )
    .await;
    request(
        &state,
        &member,
        "/api/account/profile?userId=u-admin",
        Value::Null,
        400,
    )
    .await;
    for body in [
        json!({"nickname":"bad","avatar":null,"userId":"u-admin"}),
        json!({"nickname":"bad","avatar":null,"extra":true}),
        json!({"nickname":"missing avatar"}),
        json!({"avatar":null}),
        profile(&"😀".repeat(33)),
        profile("a\nb"),
        profile("trailing\t"),
        json!({"nickname":"bad","avatar":"https://example.invalid/avatar.png"}),
        json!({"nickname":"bad","avatar":"data:image/png;base64,*"}),
        json!({"nickname":"bad","avatar":image(&[1,2,3])}),
        json!({"nickname":"bad","avatar":image(&png_bytes(65,false))}),
        json!({"nickname":"bad","avatar":image(&vec![0;32769])}),
    ] {
        put(&state, &member, body, 400).await;
    }
    conn.execute_batch(
        "CREATE TRIGGER reject_profile BEFORE UPDATE ON app_settings
         WHEN NEW.key='web_account_profile:u-scoped' BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    put(&state, &member, profile("after"), 500).await;
    assert!(events.try_recv().is_err());
    assert_eq!(get(&state, &member, SELF).await, profile("before"));
}

#[tokio::test]
async fn web_profile_rejects_animation_corruption_and_appended_bytes() {
    let (_file, state, _conn) = fixture().await;
    let (_admin, member) = tokens(&state).await;
    let mut animated = Vec::new();
    let mut encoder = png::Encoder::new(&mut animated, 64, 64);
    encoder.set_animated(1, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0; 4096]).unwrap();
    writer.finish().unwrap();

    let original = png_bytes(64, false);
    let safe = put(
        &state,
        &member,
        json!({"nickname":"","avatar":image(&original)}),
        200,
    )
    .await;
    let mut faulty = original.clone();
    faulty[29] ^= 1; // IHDR CRC
    let mut bad_end = original.clone();
    *bad_end.last_mut().unwrap() ^= 1;
    let mut extra = original.clone();
    extra.push(0);
    for bytes in [
        animated,
        faulty,
        bad_end,
        original[..original.len() - 12].to_vec(),
        extra,
    ] {
        put(
            &state,
            &member,
            json!({"nickname":"invalid","avatar":image(&bytes)}),
            400,
        )
        .await;
    }
    assert_eq!(get(&state, &member, SELF).await, safe);
}

#[tokio::test]
async fn web_profile_avatar_is_reencoded_without_metadata() {
    let (_file, state, _conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let input = png_bytes(64, true);
    let data = put(
        &state,
        &member,
        json!({"nickname":"A","avatar":image(&input)}),
        200,
    )
    .await;
    let output = STANDARD
        .decode(
            data["avatar"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap(),
        )
        .unwrap();
    assert!(!String::from_utf8_lossy(&output).contains("metadata-marker"));
    let mut reader = png::Decoder::new(std::io::Cursor::new(&output))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (64, 64));
    assert_eq!(pixels, [20, 60, 80, 255].repeat(4096));
    assert_eq!(
        get(&state, &admin, GROUP).await,
        json!([{"memberId":"sm","nickname":"A","avatar":data["avatar"]}])
    );
}

#[tokio::test]
async fn web_profile_never_crosses_groups_or_membership_lifetimes() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    conn.execute_batch(
        "UPDATE users SET password_hash=(SELECT password_hash FROM users WHERE id='u-scoped') WHERE id='u-alone';
         INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
           VALUES('other','Other','.','other-owner',2,'chat');
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
           VALUES('other-owner','other','user','Owner','','',1,'u-alone'),
                 ('other-sm','other','user','Scoped','','',2,'u-scoped'),
                 ('hidden','g','user','hidden','','',3,'u-alone');
         UPDATE members SET roster_hidden=1 WHERE id='hidden';"
    ).unwrap();
    state
        .sched
        .scheduling_groups
        .lock()
        .unwrap()
        .insert("g".into());
    let peer = sign_in(&state, "alone_u", "temporary test password")
        .await
        .unwrap()
        .0
        .token;
    put(&state, &peer, profile("Private"), 200).await;
    put(&state, &admin, profile("Same"), 200).await;
    let mut events = state.tx.subscribe();
    put(&state, &member, profile("Same"), 200).await;
    let mut groups = Vec::new();
    while let Ok(event) = events.try_recv() {
        let change: Value = serde_json::from_str(&event).unwrap();
        assert_eq!(change["kind"], "member_updated");
        groups.push(change["groupId"].as_str().unwrap().to_owned());
    }
    groups.sort();
    assert_eq!(groups, ["g", "other"]);
    let result = get(&state, &member, GROUP).await;
    assert_eq!(result.as_array().unwrap().len(), 2);
    for id in ["am", "sm"] {
        assert!(result
            .as_array()
            .unwrap()
            .contains(&json!({"memberId":id,"nickname":"Same","avatar":null})));
    }
    request(&state, &peer, GROUP, Value::Null, 403).await;
    request(&state, &member, "/api/groups/g/leave", json!({}), 200).await;
    request(&state, &member, GROUP, Value::Null, 403).await;
    let mut events = state.tx.subscribe();
    put(&state, &member, profile("Changed"), 200).await;
    let changed: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(changed["groupId"], "other");
    assert!(events.try_recv().is_err());
    assert_eq!(
        get(&state, &admin, GROUP).await,
        json!([{"memberId":"am","nickname":"Same","avatar":null}])
    );
    assert!(get(&state, &peer, OTHER)
        .await
        .as_array()
        .unwrap()
        .contains(&json!({"memberId":"other-sm","nickname":"Changed","avatar":null})));
    request(
        &state,
        &admin,
        "/api/admin/accounts/u-scoped/enabled",
        json!({"enabled":false}),
        200,
    )
    .await;
    assert_eq!(
        get(&state, &peer, OTHER).await,
        json!([{"memberId":"other-owner","nickname":"Private","avatar":null}])
    );
    request(
        &state,
        &admin,
        "/api/admin/accounts/u-scoped/delete",
        json!({"username":"scoped_u"}),
        200,
    )
    .await;
    assert!(
        crate::db::get_setting_str(&conn, "web_account_profile:u-scoped")
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn web_profile_rechecks_replaced_credentials_and_clears_atomically() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    put(&state, &member, profile("retained"), 200).await;
    let old = auth::WebSession::authenticate(&conn, &member).unwrap();
    let next = sign_in(&state, "scoped_u", "temporary test password")
        .await
        .unwrap()
        .0
        .token;
    // A request that already passed middleware must still lose write access.
    let late = crate::web::profile::update(
        State(state.clone()),
        axum::Extension(Arc::new(old)),
        axum::extract::RawQuery(None),
        Json(profile("late")),
    )
    .await;
    assert!(matches!(late, Err((StatusCode::UNAUTHORIZED, _))));
    put(&state, &member, profile("obsolete"), 401).await;
    request(&state, &member, GROUP, Value::Null, 401).await;
    conn.execute_batch(
        "CREATE TRIGGER reject_profile_delete BEFORE DELETE ON app_settings
        WHEN OLD.key='web_account_profile:u-scoped' BEGIN SELECT RAISE(IGNORE);END;",
    )
    .unwrap();
    put(&state, &next, profile(""), 500).await;
    request(
        &state,
        &admin,
        "/api/admin/accounts/u-scoped/delete",
        json!({"username":"scoped_u"}),
        500,
    )
    .await;
    assert_eq!(get(&state, &next, SELF).await, profile("retained"));
    assert!(crate::db::get_member(&conn, "sm").unwrap().is_active);
}
