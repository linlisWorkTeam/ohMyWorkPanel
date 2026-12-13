use super::account_management::{request, request_method, tokens};
use super::*;
use crate::db;
use serde_json::Value;

const PATH: &str = "/api/groups/g/members/a/model-choice";
const LEGACY: &str = "/api/members/a/model";
const SETTING: &str = "/api/groups/g/members/a/cli-setting";

fn seeded(c: &rusqlite::Connection) {
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('a','g','agent','A','','',1),('b','g','agent','B','','',1),
        ('bot','g','chatbot','Bot','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at,model,cli_session_id,api_key)
        VALUES('a','codex','ready',1,'original','session','fixture-key'),
            ('b','codex','ready',1,'peer','separate',NULL),
            ('bot','chatbot-custom','ready',1,NULL,NULL,'fixture-key');
        INSERT INTO messages VALUES('m','g','sm',NULL,'task','completed',1);").unwrap();
}

fn choice(adapter: &str, old: Option<&str>, new: Option<&str>) -> Value {
    json!({"expectedAdapter":adapter,"expectedModel":old,"model":new})
}

#[tokio::test]
async fn model_choice_is_atomic_private_and_preserves_sessions_on_save_and_clear() {
    let (file, state, c) = fixture().await;
    seeded(&c);
    let (admin, user) = tokens(&state).await;
    let save = |body: Value, status| request_method(&state, &admin, "PUT", PATH, body, status);
    let mut events = state.tx.subscribe();
    let input = choice("codex", Some("original"), Some(" vendor/lab/model:1 "));
    request_method(&state, &user, "PUT", PATH, input.clone(), 403).await;
    request_method(
        &state,
        &admin,
        "PUT",
        "/api/groups/other/members/a/model-choice",
        input.clone(),
        403,
    )
    .await;
    for bad in [
        json!({"expectedAdapter":"codex","model":null}),
        json!({"expectedAdapter":"codex","expectedModel":"original"}),
        json!({"expectedAdapter":"codex","expectedModel":"original","model":null,"memberId":"b"}),
    ] {
        save(bad, 400).await;
    }
    save(choice("cursor", Some("original"), None), 409).await;
    save(choice("codex", None, None), 409).await;
    assert!(events.try_recv().is_err());
    let saved = save(input.clone(), 200).await;
    assert_eq!(saved["model"], "vendor/lab/model:1");
    assert!(!saved.to_string().contains("fixture-key"));
    let event: Value = serde_json::from_str(&events.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "group_updated");
    save(input.clone(), 409).await;
    assert!(events.try_recv().is_err());
    drop(c);
    let c = db::open_db(file.path()).unwrap();
    let model = "vendor/lab/model:1";
    assert_eq!(
        db::get_member(&c, "a").unwrap().model.as_deref(),
        Some(model)
    );
    assert_eq!(
        db::get_member(&c, "b").unwrap().model.as_deref(),
        Some("peer")
    );
    let run = db::create_task_run(&c, "g", "m", "a", None, 0).unwrap();
    for status in ["queued", "running"] {
        c.execute("UPDATE task_runs SET status=?1 WHERE id=?2", [status, &run])
            .unwrap();
        save(choice("codex", Some(model), None), 409).await;
        request_method(&state, &admin, "PUT", LEGACY, json!({"model":"new"}), 409).await;
    }
    c.execute("UPDATE task_runs SET status='completed' WHERE id=?1", [run])
        .unwrap();
    assert!(save(choice("codex", Some(model), None), 200).await["model"].is_null());
    assert_eq!(
        db::get_cli_session_id(&c, "a").unwrap().as_deref(),
        Some("session")
    );
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    save(choice("codex", None, None), 403).await;
    c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    let _ = sign_in(&state, "admin_u", "temporary test password")
        .await
        .unwrap();
    save(input, 401).await;
}
#[tokio::test]
async fn model_choice_legacy_and_new_routes_reject_bad_inputs_and_incompatible_effort() {
    let (_file, state, c) = fixture().await;
    seeded(&c);
    let (admin, _) = tokens(&state).await;
    let put = |path: &'static str, data: Value, status| {
        request_method(&state, &admin, "PUT", path, data, status)
    };
    for bad in [
        "  --flag",
        "valid\n",
        "bad\tname",
        "\rvalid",
        &"é".repeat(257),
    ] {
        put(LEGACY, json!({"model":bad}), 400).await;
        put(
            SETTING,
            json!({"field":"model","expectedAdapter":"codex","value":bad}),
            400,
        )
        .await;
        put(PATH, choice("codex", Some("original"), Some(bad)), 400).await;
    }
    c.execute(
        "UPDATE agent_profiles SET adapter='opencode',model='p/m' WHERE member_id='a'",
        [],
    )
    .unwrap();
    put(
        "/api/groups/g/members/a/effort",
        json!({"expectedAdapter":"opencode","effort":"low"}),
        200,
    )
    .await;
    put(LEGACY, json!({"model":"p/m#high"}), 400).await;
    put(
        SETTING,
        json!({"field":"model","expectedAdapter":"opencode","value":null}),
        400,
    )
    .await;
    put(
        PATH,
        choice("opencode", Some("p/m"), Some("no-provider")),
        400,
    )
    .await;
    put(PATH, choice("opencode", Some("p/m"), Some("p/n:2")), 200).await;
    assert_eq!(
        crate::agents::effort::load(&c, "a", "opencode")
            .unwrap()
            .as_deref(),
        Some("low")
    );
    c.execute_batch(
        "CREATE TRIGGER block BEFORE UPDATE OF model ON agent_profiles
        WHEN NEW.member_id='a' BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    put(PATH, choice("opencode", Some("p/n:2"), Some("p/n:3")), 500).await;
    assert_eq!(
        db::get_member(&c, "a").unwrap().model.as_deref(),
        Some("p/n:2")
    );
    assert_eq!(
        db::get_cli_session_id(&c, "a").unwrap().as_deref(),
        Some("session")
    );
}

#[tokio::test]
async fn model_choice_chatbot_and_manual_cli_creation_roundtrip() {
    let (_file, state, c) = fixture().await;
    let (admin, _) = tokens(&state).await;
    c.execute("UPDATE groups SET workspace_path='' WHERE id='g'", [])
        .unwrap();
    for (kind, adapter) in [("agent", "codex"), ("chatbot", "chatbot-deepseek")] {
        let mut body = json!({"groupId":"g","kind":kind,"displayName":kind,"roleDescription":"","model":" --option"});
        if kind == "chatbot" {
            body["apiKey"] = json!("fixture-key");
            body["chatbotProvider"] = json!("deepseek");
        } else {
            body["adapter"] = json!(adapter);
        }
        request(&state, &admin, "/api/groups/g/members", body.clone(), 400).await;
        let initial = (kind == "agent").then_some("custom/first:2");
        body["model"] = json!(initial);
        let Json(added) = add_member_web(
            State(state.clone()),
            claims("u-admin", "admin_u"),
            Path("g".into()),
            Json(serde_json::from_value(body).unwrap()),
        )
        .await
        .unwrap();
        assert_eq!(added.member.model.as_deref(), initial);
        let endpoint = format!("/api/groups/g/members/{}/model-choice", added.member.id);
        let custom = "vendor/not-in-list:v2";
        let saved = request_method(
            &state,
            &admin,
            "PUT",
            &endpoint,
            choice(adapter, initial, Some(custom)),
            200,
        )
        .await;
        assert_eq!(saved["model"], custom);
        let clear = request_method(
            &state,
            &admin,
            "PUT",
            &endpoint,
            choice(adapter, Some(custom), Some("  ")),
            200,
        )
        .await;
        assert!(clear["model"].is_null());
    }
}

#[tokio::test]
async fn model_choice_rejects_unsupported_adapters_and_detects_corrupt_storage() {
    let (_file, state, c) = fixture().await;
    seeded(&c);
    let (admin, _) = tokens(&state).await;
    for (adapter, status) in [("dsh", 400), ("mock", 403)] {
        c.execute(
            "UPDATE agent_profiles SET adapter=?1 WHERE member_id='a'",
            [adapter],
        )
        .unwrap();
        request_method(
            &state,
            &admin,
            "PUT",
            PATH,
            choice(adapter, Some("original"), Some("custom")),
            status,
        )
        .await;
        request_method(
            &state,
            &admin,
            "PUT",
            LEGACY,
            json!({"model":"custom"}),
            status,
        )
        .await;
        request_method(
            &state,
            &admin,
            "PUT",
            SETTING,
            json!({"expectedAdapter": adapter, "field":"model","value":"custom"}),
            status,
        )
        .await;
        assert_eq!(
            db::get_member(&c, "a").unwrap().model.as_deref(),
            Some("original")
        );
        assert!(crate::agents::model_choice::initial(adapter, Some("custom")).is_err());
        assert_eq!(
            crate::agents::model_choice::initial(adapter, None).unwrap(),
            None
        );
    }
    c.execute(
        "UPDATE agent_profiles SET adapter='codex',model=x'ff' WHERE member_id='a'",
        [],
    )
    .unwrap();
    assert!(db::get_member(&c, "a").is_err());
    request_method(
        &state,
        &admin,
        "PUT",
        PATH,
        choice("codex", None, Some("custom")),
        500,
    )
    .await;
}
