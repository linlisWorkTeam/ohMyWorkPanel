use super::account_management::{request, tokens};
use super::*;
use crate::db;

const ADD: &str = "/api/groups/g/members";

#[tokio::test]
async fn adapter_scope_rejects_remote_credentials_mixed_fields_and_custom_tools_before_creation() {
    let (_file, state, c) = fixture().await;
    let (admin, _) = tokens(&state).await;
    c.execute("UPDATE groups SET workspace_path='' WHERE id='g'", [])
        .unwrap();
    let mut events = state.tx.subscribe();
    let input = json!({"groupId":"g","kind":"agent","displayName":"unsupported","roleDescription":"",
        "adapter":"connecter-remote","connecterBaseUrl":"https://offline.invalid",
        "connecterBearer":"fixture","connecterEnv":"canary","connecterGroupRef":"wp:canary:g",
        "connecterTargetSubjectId":"runner:fixture"});
    request(&state, &admin, ADD, input, 400).await;
    let mut local = json!({"groupId":"g","kind":"agent","displayName":"unsupported","roleDescription":"","adapter":"codex"});
    for field in [
        "connecterBaseUrl",
        "connecterEnv",
        "connecterGroupRef",
        "connecterTargetSubjectId",
        "connecterBearer",
    ] {
        let mut bad = local.clone();
        bad[field] = json!("fixture");
        request(&state, &admin, ADD, bad, 400).await;
    }
    let mut web_path = local.clone();
    web_path["executablePath"] = json!("/host/codex");
    request(&state, &admin, ADD, web_path, 400).await;
    local["adapter"] = json!("custom-cli");
    request(&state, &admin, ADD, local.clone(), 400).await;
    let bot = json!({"groupId":"g","kind":"chatbot","displayName":"unsupported",
        "roleDescription":"","chatbotProvider":"deepseek","apiKey":"fixture-test-key"});
    let mut mixed = bot.clone();
    mixed["connecterBearer"] = json!("legacy-fixture");
    request(&state, &admin, ADD, mixed, 400).await;
    assert!(events.try_recv().is_err());
    let clean:bool=c.query_row("SELECT NOT EXISTS(SELECT 1 FROM members WHERE group_id='g' AND display_name='unsupported')
         AND NOT EXISTS(SELECT 1 FROM connecter_provider_profiles)",[],|r|r.get(0)).unwrap();
    assert!(clean);
    local["executablePath"] = json!("  ");
    for adapter in ["mock", "codex"] {
        local["displayName"] = json!(adapter);
        local["adapter"] = json!(adapter);
        let Json(response) = add_member_web(
            State(state.clone()),
            claims("u-admin", "admin_u"),
            Path("g".into()),
            Json(serde_json::from_value(local.clone()).unwrap()),
        )
        .await
        .unwrap();
        assert_eq!(response.member.adapter.as_deref(), Some(adapter));
        assert!(response.member.executable_path.is_none());
    }
    let Json(response) = add_member_web(
        State(state),
        claims("u-admin", "admin_u"),
        Path("g".into()),
        Json(serde_json::from_value(bot).unwrap()),
    )
    .await
    .unwrap();
    assert_eq!(response.member.adapter.as_deref(), Some("chatbot-deepseek"));
    assert!(response.member.api_key_set);
    assert!(db::require_supported_executor(&c, &response.member.id).is_ok());
    assert!(!serde_json::to_string(&response)
        .unwrap()
        .contains("fixture-test-key"));
}

#[tokio::test]
async fn adapter_scope_blocks_historical_members_without_fallback_or_losing_history() {
    let (_file, state, c) = fixture().await;
    let (admin, user) = tokens(&state).await;
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('local','g','agent','Local','','',1),('old','g','agent','Retired','','',1);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
        VALUES('local','codex','ready',1),('old','connecter-remote','ready',1);
        INSERT INTO messages VALUES('m','g','sm',NULL,'history','completed',1);
        INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,status,depth,created_at,provider_dispatch_id)
        VALUES('old-run','g','m','old','failed',0,1,'retired');").unwrap();
    for adapter in ["connecter-remote", "custom-cli"] {
        c.execute(
            "UPDATE agent_profiles SET adapter=?1 WHERE member_id='old'",
            [adapter],
        )
        .unwrap();
        request(
            &state,
            &user,
            "/api/messages",
            json!({
              "groupId":"g","senderMemberId":"sm","content":"not for the administrator",
              "mentionMemberIds":["old","local"]
            }),
            400,
        )
        .await;
        assert!(db::require_supported_executor(&c, "old").is_err());
        assert!(db::resolve_target_agent_ids(
            &c,
            "g",
            Some("local"),
            &["old".into(), "local".into()]
        )
        .is_err());
        assert!(db::resolve_target_agent_ids(&c, "g", Some("old"), &[]).is_err());
        assert!(db::create_task_run(&c, "g", "m", "old", None, 0).is_err());
    }
    c.execute(
        "UPDATE agent_profiles SET adapter='codex' WHERE member_id='old'",
        [],
    )
    .unwrap();
    assert!(db::retry_run(&c, "old-run").is_err());
    c.execute("INSERT INTO connecter_provider_profiles VALUES ('old','url','invalid','g','sub','env',1,1)",[]).unwrap();
    assert!(db::require_supported_executor(&c, "old").is_err());
    assert!(db::require_supported_executor(&c, "local").is_ok());
    c.execute(
        "UPDATE task_runs SET status='running' WHERE id='old-run'",
        [],
    )
    .unwrap();
    request(&state, &admin, "/api/runs/old-run/cancel", json!({}), 200).await;
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM messages WHERE group_id='g'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM task_runs WHERE group_id='g' AND status<>'cancelled'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    db::hard_delete_member(&c, "g", "old").unwrap();
    assert!(db::get_runs(&c, "g")
        .unwrap()
        .iter()
        .any(|r| r.id == "old-run"));
    assert_eq!(
        c.query_row("SELECT content FROM messages WHERE id='m'", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "history"
    );
}

#[test]
fn adapter_scope_desktop_executable_matches_a_builtin_candidate() {
    fn validate(adapter: &str, path: &str) -> Result<Option<String>, String> {
        db::validate_member_adapter("agent", Some(adapter), [None; 5], Some(path), false)
    }
    for (adapter, name) in [
        ("codex", "codex"),
        ("claude-code", "claude"),
        ("cursor", "agent"),
        ("cursor", "cursor-agent"),
        ("dsh", "dsh"),
    ] {
        let path = format!("/Program Files/tools/{name}");
        assert_eq!(
            validate(adapter, &path).unwrap().as_deref(),
            Some(path.as_str())
        );
    }
    #[cfg(windows)]
    for ext in ["EXE", "cmd", "BAT", "ps1"] {
        assert!(validate("cursor", &format!(r"C:\Tools\CURSOR-AGENT.{ext}")).is_ok());
    }
    for invalid in [
        "HTTP://example.invalid/codex",
        "file:///tmp/codex",
        "//host/share/codex",
        r"\\host\share\codex",
        "/x/other",
        "/bin/claude",
        "/x/codex.sh",
        "/x/codex --extra",
        "codex.exe.cmd",
        "/tmp/codex\n--arg",
    ] {
        assert!(validate("codex", invalid).is_err(), "{invalid}");
    }
    assert!(validate("mock", "/tmp/mock").is_err());
    assert!(validate("custom", "/tmp/custom").is_err());
    assert_eq!(validate("codex", "  ").unwrap(), None);
}
