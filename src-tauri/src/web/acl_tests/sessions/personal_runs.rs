use super::account_management::{request, tokens};
use super::*;
use crate::db;
use rusqlite::Connection;
use serde_json::Value;

const PATH: &str = "/api/account/runs";

fn insert(conn: &Connection, id: &str, created: i64, admin: bool) {
    let (sender, user) = if admin {
        ("am", "u-admin")
    } else {
        ("sm", "u-scoped")
    };
    conn.execute("INSERT OR IGNORE INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
            VALUES('a','g','agent','Agent A','','',1)",[]).unwrap();
    conn.execute("INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
            VALUES('in-'||?1,'g',?2,NULL,'private prompt','completed',1),('out-'||?1,'g','a',?1,'private output','completed',1)",params![id,sender]).unwrap();
    conn.execute("INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,output_message_id,created_at,started_at)
            VALUES(?1,'g','in-'||?1,'a',0,'completed','out-'||?1,?2,1)",params![id,created]).unwrap();
    let claim = json!({"user":user,"member":sender,"group":"g","run":id,"root":format!("in-{id}"),"sender":sender,"agent":"a"});
    db::insert_run_event(conn, id, "personal_dispatch", &claim.to_string()).unwrap();
}

fn evidence(conn: &Connection, id: &str, kind: &str, output: &str, tokens: u64) {
    let payload = json!({"groupId":"g","agentMemberId":"a","outputMessageId":output,
            "evidence":{"tokens":tokens,"files":["private file"]}});
    db::insert_run_event(conn, id, kind, &payload.to_string()).unwrap();
}

fn row(id: &str, created: i64, tokens: Option<u64>) -> Value {
    json!({"runId":id,"groupId":"g","groupName":"g","agentName":"Agent A","status":"completed","createdAt":created,"tokens":tokens})
}

async fn page(state: &Arc<AppState>, token: &str, path: &str) -> Value {
    request(state, token, path, Value::Null, 200).await
}

#[tokio::test]
async fn personal_runs_are_private_paginated_and_totalled_across_pages() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    for id in ["first", "a", "b", "admin"] {
        insert(
            &conn,
            id,
            if id == "first" {
                1700000000002
            } else {
                1700000000001
            },
            id == "admin",
        );
    }
    evidence(&conn, "a", "delivery_adapter", "out-a", 9);
    evidence(&conn, "first", "delivery_adapter", "out-first", 14);
    evidence(&conn, "admin", "delivery_reported", "out-admin", 800);
    evidence(&conn, "admin", "delivery_adapter", "out-a", 900);
    // The projection must still work if a legacy message body cannot be decoded as text.
    conn.execute("UPDATE messages SET content=x'FF' WHERE group_id='g'", [])
        .unwrap();
    let expected = json!({"totalRuns":3,"knownTokens":23,"unknownRuns":1,"runs":[row("first",1700000000002,Some(14)),row("b",1700000000001,None),row("a",1700000000001,Some(9))]});
    assert_eq!(page(&state, &member, PATH).await, expected);
    for offset in 0..=3 {
        let mut one = expected.clone();
        one["runs"] = json!(expected["runs"]
            .as_array()
            .unwrap()
            .iter()
            .skip(offset)
            .take(1)
            .collect::<Vec<_>>());
        assert_eq!(
            page(&state, &member, &format!("{PATH}?limit=1&offset={offset}")).await,
            one
        );
    }
    assert_eq!(
        page(&state, &admin, PATH).await,
        json!({"totalRuns":1,"knownTokens":null,"unknownRuns":1,"runs":[row("admin",1700000000001,None)]})
    );
    conn.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
        .unwrap();
    assert_eq!(
        page(&state, &member, PATH).await,
        json!({"totalRuns":0,"knownTokens":null,"unknownRuns":0,"runs":[]})
    );
}

#[tokio::test]
async fn personal_runs_keep_delivery_invocation_boundaries_and_ignore_untrusted_usage() {
    let (_file, state, conn) = fixture().await;
    let (_admin, member) = tokens(&state).await;
    insert(&conn, "x", 100, false);
    let observe = |n| evidence(&conn, "x", "delivery_adapter", "out-x", n);
    observe(2);
    observe(7);
    observe(7);
    observe(0);
    db::insert_run_event(
        &conn,
        "x",
        "context_read",
        r#"{"outputMessageId":"out-x","kind":"history","count":1}"#,
    )
    .unwrap();
    observe(4);
    db::insert_run_event(
        &conn,
        "x",
        "context_read",
        r#"{"outputMessageId":"wrong","kind":"history","count":1}"#,
    )
    .unwrap();
    observe(5);
    evidence(&conn, "x", "delivery_adapter", "old-output", 1000);
    evidence(&conn, "x", "delivery_reported", "out-x", 999);
    assert_eq!(
        crate::groups::delivery::get(&conn, "x")
            .unwrap()
            .adapter
            .tokens,
        Some(12)
    );
    assert_eq!(
        page(&state, &member, PATH).await,
        json!({"totalRuns":1,"knownTokens":12,"unknownRuns":0,"runs":[row("x",100,Some(12))]})
    );
}

#[tokio::test]
async fn personal_runs_reject_identity_parameters_bad_paging_and_stale_tokens() {
    let (_file, state, conn) = fixture().await;
    let (_admin, member) = tokens(&state).await;
    for query in [
        "userId=u-admin",
        "groupId=g",
        "offset=-1",
        "limit=-1",
        "limit=0",
        "limit=51",
        "limit=1&limit=2",
        "offset=1.5",
        "offset=",
    ] {
        request(
            &state,
            &member,
            &format!("{PATH}?{query}"),
            Value::Null,
            400,
        )
        .await;
    }
    for i in 0..21 {
        insert(&conn, &format!("id{i:02}"), i, false);
    }
    assert_eq!(
        page(&state, &member, PATH).await["runs"]
            .as_array()
            .unwrap()
            .len(),
        20
    );
    assert_eq!(
        page(&state, &member, &format!("{PATH}?limit=50")).await["runs"]
            .as_array()
            .unwrap()
            .len(),
        21
    );
    let old = auth::WebSession::authenticate(&conn, &member).unwrap();
    let _ = tokens(&state).await;
    let late = crate::web::personal_runs::list(
        State(state.clone()),
        axum::Extension(Arc::new(old)),
        axum::extract::Query(Default::default()),
    )
    .await;
    assert!(matches!(late, Err((StatusCode::UNAUTHORIZED, _))));
    request(&state, &member, PATH, Value::Null, 401).await;
}

#[tokio::test]
async fn scene_history_counts_older_receipts_and_keeps_the_cursor_stable() {
    let (_file, state, conn) = fixture().await;
    let (_, member) = tokens(&state).await;
    for n in 0..105 {
        insert(&conn, &format!("r{n}"), 200, n % 2 == 0);
    }
    evidence(&conn, "r0", "delivery_adapter", "out-r0", 11);
    evidence(&conn, "r104", "delivery_adapter", "out-r104", 17);
    evidence(&conn, "r103", "delivery_adapter", "out-r104", 123);
    evidence(&conn, "r102", "delivery_reported", "out-r102", 61);
    let path = "/api/groups/g/scene/history?memberId=a";
    let first = request(&state, &member, path, Value::Null, 200).await;
    assert_eq!(first["totalRuns"], 105);
    assert_eq!(first["completed"], 105);
    assert_eq!(first["knownTokens"], 28);
    assert_eq!(first["unknownRuns"], 103);
    assert_eq!(first["runs"].as_array().unwrap().len(), 20);
    assert_eq!(first["runs"][0]["tokens"], 17);
    assert_eq!(first["runs"][19]["runId"], "r85");
    assert!(first["runs"][1]["tokens"].is_null());
    assert!(!first.to_string().contains("private"));
    insert(&conn, "fresh", 200, true);
    let second = request(
        &state,
        &member,
        &format!("{path}&beforeRunId=r85"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(second["runs"][0]["runId"], "r84");
    assert_eq!(second["totalRuns"], 106);
    assert_eq!(second["hasMore"], true);
    let last = request(
        &state,
        &member,
        &format!("{path}&beforeRunId=r1"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(last["runs"][0]["tokens"], 11);
    assert_eq!(last["hasMore"], false);
}

#[tokio::test]
async fn platform_monitor_rejects_members_and_uses_actual_terminal_results() {
    let (_file, state, conn) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let path = "/api/metrics/runs?from=100&to=200&by=group";
    conn.execute("INSERT INTO logs(id,level,source,message,details,created_at) VALUES(1234567,'info','perf','fixture',?1,100)", [json!({"rssMb":42,"cpuPct":1}).to_string()]).unwrap();
    request(&state, &admin, "/api/metrics/latest", Value::Null, 200).await;
    request(&state, &member, "/api/metrics/latest", Value::Null, 403).await;
    request(&state, &member, path, Value::Null, 403).await;
    for (id, time) in [
        ("early", 99),
        ("success", 100),
        ("fail", 110),
        ("skip", 120),
        ("queued", 130),
        ("live", 140),
        ("late", 200),
    ] {
        insert(&conn, id, time, false);
    }
    conn.execute_batch(
        "UPDATE task_runs SET started_at=100,completed_at=160 WHERE id='success';
        UPDATE task_runs SET status='failed',started_at=120,completed_at=140 WHERE id='fail';
        UPDATE task_runs SET status='cancelled' WHERE id='skip';
        UPDATE task_runs SET status='queued' WHERE id='queued';
        UPDATE task_runs SET status='running' WHERE id='live';",
    )
    .unwrap();
    evidence(&conn, "success", "delivery_adapter", "out-success", 7);
    evidence(&conn, "fail", "delivery_reported", "out-fail", 300);
    let result = request(&state, &admin, path, Value::Null, 200).await;
    assert_eq!(
        result["totals"],
        json!({"runs":5,"completed":1,"failed":1,"other":1,"queued":1,"running":1,
        "knownUsdMicros":null,"incompleteCosts":5,"meanMs":40.0,"timed":2,"knownTokens":7,"unknownRuns":4,"agents":1})
    );
    assert_eq!(result["rows"][0]["id"], "g");
    assert!(!result.to_string().contains("private"));
    for query in [
        "from=100&to=99&by=group",
        "from=0&to=1&by=invalid",
        "from=0&to=1&by=task&user=admin",
    ] {
        request(
            &state,
            &admin,
            &format!("/api/metrics/runs?{query}"),
            Value::Null,
            400,
        )
        .await;
    }

    let old = auth::WebSession::authenticate(&conn, &admin).unwrap();
    let (next, _) = tokens(&state).await;
    let late =
        crate::web::monitor::latest(State(state.clone()), axum::Extension(Arc::new(old))).await;
    assert!(matches!(late, Err((StatusCode::UNAUTHORIZED, _))));
    conn.execute("UPDATE users SET is_admin=0 WHERE id='u-admin'", [])
        .unwrap();
    request(&state, &next, path, Value::Null, 403).await;
}

#[tokio::test]
async fn platform_monitor_paging_is_stable_and_counts_groups_separately() {
    let (_file, state, conn) = fixture().await;
    let (admin, _) = tokens(&state).await;
    for i in 0..21 {
        insert(&conn, &format!("t{i:02}"), 100, false);
    }
    conn.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
        SELECT 'second',name,'','other',1,'chat' FROM groups WHERE id='g';
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
        VALUES('second-a','second','chatbot','Agent A','','',1);
        INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        VALUES('prior','second','second-a','private','completed',1);
        INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at,started_at,completed_at)
        VALUES('t21','second','prior','second-a',0,'completed',100,200,100);").unwrap();
    let path = "/api/metrics/runs?from=99&to=101&by=";
    for by in ["agent", "group"] {
        let data = request(&state, &admin, &format!("{path}{by}"), Value::Null, 200).await;
        assert_eq!(data["totalRows"], 2);
        assert_eq!(data["totals"]["agents"], 2);
        assert_eq!(data["rows"][0]["counts"]["runs"], 1);
        assert_eq!(data["rows"][1]["counts"]["runs"], 21);
    }
    let data = request(
        &state,
        &admin,
        &format!("{path}task&offset=20"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(data["totals"]["runs"], 22);
    assert_eq!(data["totalRows"], 22);
    assert_eq!(data["rows"][0]["id"], "t01");
    assert_eq!(data["rows"].as_array().unwrap().len(), 2);
    assert!(data["totals"]["meanMs"].is_null());
    let all = request(&state, &admin, &format!("{path}global"), Value::Null, 200).await;
    assert_eq!(data["totals"], all["totals"]);
    assert_eq!(all["rows"], json!([]));
}

#[tokio::test]
async fn platform_monitor_profiles_use_historical_receipts_only() {
    let (_file, state, c) = fixture().await;
    let (admin, _) = tokens(&state).await;
    for id in ["a1", "b1", "c1"] {
        insert(&c, id, 100, id == "b1");
    }
    let path = "/api/metrics/runs?from=0&to=200&by=";
    let users = request(&state, &admin, &format!("{path}user"), Value::Null, 200).await;
    assert_eq!(users["totalRows"], 2);
    assert_eq!(users["rows"][0]["id"], "u-scoped");
    assert_eq!(users["rows"][0]["counts"]["runs"], 2);

    let event = |id: &str, kind: &str, payload: Value| {
        db::insert_run_event(&c, id, kind, &payload.to_string()).unwrap()
    };
    c.execute_batch("INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
        VALUES('old','g','V1','feature','released',1,1),
              ('new','g','V2','feature','planning',2,2);
        INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at,parent_run_id)
        VALUES('child','g','out-a1','a',1,'completed',102,'a1'),
              ('retry','g','in-b1','a',0,'completed',103,NULL);").unwrap();
    event("a1", "version_binding", json!({"versionId":"old"}));
    event("b1", "version_binding", json!({"versionId":"missing"}));
    event("child", "delegated", json!({"userRunId":"a1"}));
    event("retry", "retry_of", json!({"runId":"b1"}));
    let users = request(&state, &admin, &format!("{path}user"), Value::Null, 200).await;
    assert_eq!(users["rows"][0]["id"], "u-admin");
    assert_eq!(users["rows"][0]["counts"]["runs"], 2);
    assert_eq!(users["rows"][1]["counts"]["runs"], 3);
    let versions = request(&state, &admin, &format!("{path}version"), Value::Null, 200).await;
    assert_eq!(versions["totalRows"], 2);
    assert_eq!(versions["rows"][0]["name"], "未确认");
    assert_eq!(versions["rows"][1]["id"], "old");
    let payload = |model: &str| json!({"group":"g","agent":"a","output":"out-a1","model":model});
    event("a1", "monitor_model", payload("provider/first"));
    event("a1", "monitor_model", payload("provider/first"));
    event("c1", "monitor_model", payload("other-member"));
    c.execute("INSERT INTO agent_profiles(member_id,adapter,model,runtime_status,updated_at) VALUES('a','codex','current-model','ready',100)",[]).unwrap();
    let models = request(&state, &admin, &format!("{path}model"), Value::Null, 200).await;
    assert_eq!(models["rows"][1]["id"], "provider/first");
    assert_eq!(models["rows"][0]["counts"]["runs"], 4);
    assert!(!models.to_string().contains("current-model"));
    event("a1", "monitor_model", payload("conflicting-model"));
    let changed = request(&state, &admin, &format!("{path}model"), Value::Null, 200).await;
    assert_eq!(changed["totalRows"], 1);
    assert_eq!(changed["rows"][0]["name"], "未确认");

    c.execute(
        "UPDATE run_events SET payload=?1 WHERE run_id='child' AND kind='delegated'",
        [json!({"userRunId":"b1"}).to_string()],
    )
    .unwrap();
    let forged = request(&state, &admin, &format!("{path}user"), Value::Null, 200).await;
    assert_eq!(forged["totalRows"], 3);
    assert_eq!(forged["rows"][1]["name"], "未确认");
    db::insert_run_event(&c, "b1", "monitor_model", "not-json").unwrap();
    let safe = request(&state, &admin, &format!("{path}model"), Value::Null, 200).await;
    assert_eq!(safe, changed);
}

#[tokio::test]
async fn platform_monitor_sums_estimates_without_billing_duplicates_or_private_reports() {
    let (_file, state, c) = fixture().await;
    let (admin, _) = tokens(&state).await;
    for id in ["multi", "partial", "zero", "missing"] {
        insert(&c, id, 100, false);
    }
    let add = |id: &str, n: u64, kind: &str| {
        let payload = json!({"groupId":"g","agentMemberId":"a","outputMessageId":format!("out-{id}"),
            "evidence":{"usd_micros":n}});
        db::insert_run_event(&c, id, kind, &payload.to_string()).unwrap();
    };
    let boundary = |id: &str| {
        db::insert_run_event(
            &c,
            id,
            "context_read",
            &json!({"outputMessageId":format!("out-{id}"),"kind":"history","count":1}).to_string(),
        )
        .unwrap();
    };
    add("multi", 7, "delivery_adapter");
    add("multi", 7, "delivery_adapter");
    add("multi", 5, "delivery_adapter");
    boundary("multi");
    add("multi", 3, "delivery_adapter");
    add("partial", 4, "delivery_adapter");
    boundary("partial");
    add("zero", 0, "delivery_adapter");
    add("missing", 900, "delivery_reported");
    let path = "/api/metrics/runs?from=0&to=200&by=task";
    let report = request(&state, &admin, path, Value::Null, 200).await;
    assert_eq!(report["totals"]["knownUsdMicros"], 14);
    assert_eq!(report["totals"]["incompleteCosts"], 2);
    assert_eq!(report["totals"]["unknownRuns"], 4);
    let rows = report["rows"].as_array().unwrap();
    let counts = |id: &str| &rows.iter().find(|r| r["id"] == id).unwrap()["counts"];
    assert_eq!(counts("zero")["knownUsdMicros"], 0);
    assert_eq!(counts("multi")["knownUsdMicros"], 10);
    assert_eq!(counts("partial")["incompleteCosts"], 1);
    assert!(counts("missing")["knownUsdMicros"].is_null());
    let card = crate::groups::delivery::get(&c, "multi").unwrap();
    assert!(!serde_json::to_string(&card).unwrap().contains("usd_micros"));
}

#[tokio::test]
async fn platform_monitor_host_is_admin_only_and_does_not_return_device_identifiers() {
    let (_file, state, _c) = fixture().await;
    let (admin, guest) = tokens(&state).await;
    let path = "/api/metrics/host";
    request(&state, &guest, path, Value::Null, 403).await;
    let report = request(&state, &admin, path, Value::Null, 200).await;
    let fields = [
        "ts",
        "cpuPct",
        "memory",
        "disk",
        "receivedPerSec",
        "sentPerSec",
    ];
    assert!(report
        .as_object()
        .unwrap()
        .keys()
        .all(|name| fields.contains(&name.as_str())));
    assert!(report["ts"].as_i64().unwrap() > 0);
    for name in ["disk", "memory"] {
        if !report[name].is_null() {
            assert_eq!(report[name].as_object().unwrap().len(), 2);
            let available = report[name]["available"].as_u64().unwrap();
            let total = report[name]["total"].as_u64().unwrap();
            assert!(total > 0 && available <= total);
        }
    }
    if let Some(pct) = report["cpuPct"].as_f64() {
        assert!((0.0..=100.0).contains(&pct));
    }
}

#[tokio::test]
async fn platform_monitor_runtime_counts_current_users_only_and_limits_cli_details() {
    let (_file, state, c) = fixture().await;
    let (admin, guest) = tokens(&state).await;
    c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
         VALUES('monitor','g','agent','monitor','','',1);
         INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
         VALUES('monitor','opencode','disabled',1);").unwrap();
    let path = "/api/metrics/runtime";
    request(&state, &guest, path, Value::Null, 403).await;
    for token in [&admin, &guest, &guest] {
        request(&state, token, "/api/presence/heartbeat", json!({}), 200).await;
    }
    let report = request(&state, &admin, path, Value::Null, 200).await;
    assert_eq!(report["onlineUsers"], 2);
    assert_eq!(report["runnerSupported"], cfg!(target_os = "linux"));
    let rows = report["tools"].as_array().unwrap();
    let opencode = rows.iter().find(|row| row["id"] == "opencode").unwrap();
    assert_eq!(opencode["members"], 1);
    assert_eq!(opencode["blocked"], 1);
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    let archived = request(&state, &admin, path, Value::Null, 200).await;
    assert!(archived["tools"]
        .as_array()
        .unwrap()
        .iter()
        .all(|row| row["id"] != "opencode" || row["members"] == 0));
    assert!(rows.iter().all(|row| row["id"] != "mock"
        && row.as_object().unwrap().keys().all(|key| matches!(
            key.as_str(),
            "id" | "name" | "installed" | "members" | "blocked"
        ))));
    assert_eq!(report.as_object().unwrap().len(), 3);
    let tx = c.unchecked_transaction().unwrap();
    crate::auth::revoke_session(&tx, "u-scoped").unwrap();
    tx.commit().unwrap();
    assert_eq!(
        request(&state, &admin, path, Value::Null, 200).await["onlineUsers"],
        1
    );
}

#[tokio::test]
async fn monitor_alerts_are_admin_only_persist_thresholds_and_never_stop_tasks() {
    use super::account_management::request_method;
    let (_file, state, c) = fixture().await;
    let (admin, guest) = tokens(&state).await;
    let path = "/api/metrics/alerts";
    request(&state, &guest, path, Value::Null, 403).await;
    let initial = page(&state, &admin, path).await;
    let mut limits = initial["limits"].clone();
    limits["tokens"] = json!(7);
    limits["usdMicros"] = json!(4);
    let update = json!({"expected":initial["limits"],"limits":limits});
    request_method(&state, &guest, "PUT", path, update.clone(), 403).await;
    let mut invalid = update.clone();
    invalid["limits"]["cpu"] = json!(101);
    request_method(&state, &admin, "PUT", path, invalid, 400).await;
    request_method(&state, &admin, "PUT", path, update.clone(), 200).await;
    request_method(&state, &admin, "PUT", path, update, 409).await;
    insert(&c, "old", db::now() - 86_500_000, false);
    evidence(&c, "old", "delivery_adapter", "out-old", 5000);
    insert(&c, "live", db::now() - 5000, false);
    c.execute("UPDATE task_runs SET status='running' WHERE id='live'", [])
        .unwrap();
    insert(&c, "bill", db::now() - 1000, false);
    let receipt = json!({"groupId":"g","agentMemberId":"a","outputMessageId":"out-bill",
         "evidence":{"tokens":7,"usd_micros":4}});
    db::insert_run_event(&c, "bill", "delivery_adapter", &receipt.to_string()).unwrap();
    let report = page(&state, &admin, path).await;
    assert_eq!(report["limits"], limits);
    assert_eq!(report["knownTokens"], 7);
    assert_eq!(report["knownUsdMicros"], 4);
    assert_eq!(report["unknownRuns"], 1);
    assert_eq!(report["incompleteCosts"], 1);
    let active = report["active"].as_array().unwrap();
    assert!(active.contains(&json!("tokens")) && active.contains(&json!("usdMicros")));
    let status: String = c
        .query_row("SELECT status FROM task_runs WHERE id='live'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(status, "running");
}

#[tokio::test]
async fn platform_log_privacy_redacts_legacy_text_and_rejects_revoked_sessions() {
    use super::account_management::request_method;
    let (_file, state, c) = fixture().await;
    let (admin, guest) = tokens(&state).await;
    let marker = "PRIVATE_FIXTURE_VALUE";
    c.execute(
        "INSERT INTO logs VALUES(?1,'info','auth',?1,?1,1)",
        [marker],
    )
    .unwrap();
    let path = "/api/logs";
    request(&state, &guest, path, Value::Null, 403).await;
    let logs = page(&state, &admin, path).await;
    assert!(!logs.to_string().contains(marker));
    assert!(logs
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["message"] == "login failed"));
    let tx = c.unchecked_transaction().unwrap();
    crate::auth::revoke_session(&tx, "u-admin").unwrap();
    tx.commit().unwrap();
    request(&state, &admin, path, Value::Null, 401).await;
    request(&state, &admin, "/api/logs/count", Value::Null, 401).await;
    request_method(&state, &admin, "DELETE", path, Value::Null, 401).await;
    assert!(c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM logs WHERE id=?1)",
            [marker],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}

#[tokio::test]
async fn platform_log_search_uses_visible_text_and_pins_history_across_new_writes() {
    let (_file, state, c) = fixture().await;
    let (admin, guest) = tokens(&state).await;
    let path = "/api/logs/search";
    request(&state, &guest, path, json!({}), 403).await;
    for n in 0..57 {
        c.execute("INSERT INTO logs VALUES(?1,'warn','auth','wrong password for user: PRIVATE_FIXTURE',NULL,1234)",[format!("fixture-{n}")]).unwrap();
    }
    let mut filter = json!({"source":"AuT","text":"LOGIN FAILED","level":"warn"});
    let first = request(&state, &admin, path, filter.clone(), 200).await;
    assert_eq!(first["total"], 57);
    assert_eq!(first["entries"].as_array().unwrap().len(), 50);
    assert!(!first.to_string().contains("PRIVATE_FIXTURE"));
    for text in ["PRIVATE_FIXTURE", "%", "_"] {
        let result = request(
            &state,
            &admin,
            path,
            json!({"text":text,"level":"warn","source":"auth"}),
            200,
        )
        .await;
        assert_eq!(result["total"], 0);
    }
    crate::logger::warn(&c, "auth", "other", None);
    assert_eq!(
        request(&state, &admin, path, filter.clone(), 200).await["total"],
        58
    );
    filter["snapshot"] = first["snapshot"].clone();
    filter["offset"] = json!(50);
    let second = request(&state, &admin, path, filter.clone(), 200).await;
    assert_eq!(second["total"], 57);
    assert_eq!(second["entries"].as_array().unwrap().len(), 7);
    let mut seen = std::collections::HashSet::new();
    for page in [&first, &second] {
        for row in page["entries"].as_array().unwrap() {
            assert!(seen.insert(row["id"].as_str().unwrap()));
        }
    }
    crate::logger::clear_logs(&c).unwrap();
    crate::logger::warn(&c, "auth", "after", None);
    let expired = request(&state, &admin, path, filter, 200).await;
    assert_eq!(expired["expired"], true);
    assert_eq!(expired["entries"], json!([]));
}

#[tokio::test]
async fn log_cleanup_rolls_back_if_any_delete_or_receipt_is_ignored() {
    use super::account_management::request_method;
    let (_file, state, c) = fixture().await;
    let (admin, guest) = tokens(&state).await;
    let path = "/api/logs";
    crate::logger::warn(&c, "auth", "fixture", None);
    let before = page(&state, &admin, path).await;
    assert!(before.as_array().unwrap().len() > 1);
    request_method(&state, &guest, "DELETE", path, Value::Null, 403).await;
    for event in ["DELETE", "INSERT"] {
        c.execute_batch(&format!(
            "CREATE TRIGGER blocked BEFORE {event} ON logs BEGIN SELECT RAISE(IGNORE); END;"
        ))
        .unwrap();
        request_method(&state, &admin, "DELETE", path, Value::Null, 500).await;
        assert_eq!(page(&state, &admin, path).await, before);
        c.execute_batch("DROP TRIGGER blocked;").unwrap();
    }
    request_method(&state, &admin, "DELETE", path, Value::Null, 200).await;
    let after = page(&state, &admin, path).await;
    assert_eq!(after.as_array().unwrap().len(), 1);
    assert_eq!(after[0]["source"], "logs");
}

#[tokio::test]
async fn monitor_trace_reuses_request_boundary_and_never_returns_raw_events() {
    let (_file, state, c) = fixture().await;
    let (admin, guest) = tokens(&state).await;
    let path = "/api/metrics/runs/child/trace";
    request(&state, &guest, path, Value::Null, 403).await;
    request(&state, &admin, path, Value::Null, 404).await;
    for id in ["first", "second", "other", "legacy"] {
        insert(&c, id, 100, false);
        if id != "legacy" {
            db::insert_run_event(&c, id, "user_dispatch", "{}").unwrap();
        }
    }
    c.execute_batch("UPDATE task_runs SET root_message_id='in-first' WHERE id='second';
        INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,created_at)
        VALUES('child','g','out-first','a','first',1,'failed',200),
          ('retry','g','out-first','a','first',1,'running',300),
          ('bad','g','out-other','a','first',1,'running',201);
        INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
        VALUES('elsewhere','foreign','','n',1,'project');
        INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,created_at)
        VALUES('cross','elsewhere','out-first','a','first',1,'running',400);").unwrap();
    for id in ["child", "retry", "bad", "cross"] {
        db::insert_run_event(
            &c,
            id,
            "delegated",
            r#"{"userRunId":"first","secret":"PRIVATE"}"#,
        )
        .unwrap();
    }
    db::insert_run_event(&c, "retry", "retry_of", r#"{"runId":"child"}"#).unwrap();
    db::insert_run_event(&c, "second", "retry_of", r#"{"runId":"other"}"#).unwrap();
    db::insert_run_event(&c, "child", "phase", r#"{"phase":"PRIVATE"}"#).unwrap();
    db::insert_run_event(
        &c,
        "child",
        "phase",
        r#"{"phase":"streaming","note":"PRIVATE"}"#,
    )
    .unwrap();
    let trace = page(&state, &admin, path).await;
    assert_eq!(trace["linked"], true);
    let nodes = trace["nodes"].as_array().unwrap();
    assert_eq!(
        nodes
            .iter()
            .map(|n| n["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        vec!["first", "second", "child", "retry"]
    );
    assert_eq!(nodes[2]["parent"], "first");
    assert_eq!(nodes[2]["phases"].as_array().unwrap().len(), 1);
    assert_eq!(nodes[2]["phases"][0]["name"], "streaming");
    assert_eq!(nodes[3]["retryOf"], "child");
    assert!(nodes[1]["retryOf"].is_null());
    assert!(!trace.to_string().to_lowercase().contains("private"));
    let legacy = page(&state, &admin, "/api/metrics/runs/legacy/trace").await;
    assert_eq!(legacy["linked"], false);
    assert_eq!(legacy["nodes"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn notifications_isolate_accounts_and_only_mark_the_seen_snapshot() {
    let (_file, state, c) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let path = "/api/notifications";
    let mark = "/api/notifications/read";
    insert(&c, "one", 100, false);
    insert(&c, "two", 200, true);
    let first = page(&state, &member, path).await;
    assert_eq!(first.as_array().unwrap().len(), 1);
    assert_eq!(first[0]["runId"], "one");
    assert_eq!(first[0]["kind"], "completed");
    assert_eq!(first[0]["read"], false);
    assert!(!first.to_string().contains("private"));
    let mine = page(&state, &admin, path).await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(mine[0]["runId"], "two");
    insert(&c, "three", 300, false);
    c.execute(
        "UPDATE task_runs SET status='failed',error_message='private failure' WHERE id='three'",
        [],
    )
    .unwrap();
    let seen = json!({"ids":[first[0]["id"],mine[0]["id"]]});
    let result = request(&state, &member, mark, seen.clone(), 200).await;
    assert_eq!(result[0]["read"], false);
    assert_eq!(result[0]["kind"], "failed");
    assert_eq!(result[1]["read"], true);
    assert!(!result.to_string().contains("private"));
    assert_eq!(request(&state, &member, mark, seen, 200).await, result);
    assert_eq!(page(&state, &admin, path).await, mine);
    let (_, again) = tokens(&state).await;
    assert_eq!(page(&state, &again, path).await, result);
    insert(&c, "slow", 400, false);
    c.execute("UPDATE task_runs SET status='running' WHERE id='slow'", [])
        .unwrap();
    db::insert_run_event(&c, "slow", "silence_warning", "{}").unwrap();
    assert_eq!(page(&state, &again, path).await[0]["kind"], "silence");
    db::insert_run_event(&c, "slow", "continue_waiting", "{}").unwrap();
    assert_eq!(page(&state, &again, path).await, result);
    c.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
        .unwrap();
    assert_eq!(page(&state, &again, path).await, json!([]));
}

#[tokio::test]
async fn desktop_notifications_require_a_local_dispatch_and_keep_retry_identity() {
    use crate::operations::notifications::feed;
    let (_file, _state, c) = fixture().await;
    insert(&c, "web", 100, false);
    insert(&c, "local", 101, true);
    insert(&c, "bad", 102, true);
    c.execute("DELETE FROM run_events WHERE run_id IN ('local','bad')", [])
        .unwrap();
    for id in ["local", "bad"] {
        let proof = json!({"user":"local","run":id,"root":"in-local","group":"g","sender":"am","agent":"a"});
        db::insert_run_event(&c, id, "monitor_desktop", &proof.to_string()).unwrap();
    }
    c.execute(
        "INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at)
       VALUES('repeat','g','in-local','a',0,'failed',110)",
        [],
    )
    .unwrap();
    db::insert_run_event(&c, "repeat", "retry_of", r#"{"runId":"local"}"#).unwrap();
    let tx = c.unchecked_transaction().unwrap();
    let data = serde_json::to_value(feed(&tx, None, None).unwrap()).unwrap();
    assert_eq!(data.as_array().unwrap().len(), 2);
    assert_eq!(data[0]["runId"], "repeat");
    assert_eq!(data[1]["runId"], "local");
}

#[tokio::test]
async fn notification_mentions_only_follow_the_current_seat_and_actual_message() {
    use crate::operations::notifications::feed;
    let (_file, state, c) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let path = "/api/notifications";
    c.execute_batch(
        "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
          VALUES('text','g','am','@member private','completed',100),
                ('me','g','sm','self','completed',101),
                ('actual','g','am','private mention','completed',102),
                ('draft','g','am','not done','streaming',103);
         INSERT INTO mentions VALUES('me','sm'),('actual','sm'),('draft','sm');",
    )
    .unwrap();
    let inbox = page(&state, &member, path).await;
    assert_eq!(inbox.as_array().unwrap().len(), 1);
    assert_eq!(inbox[0]["kind"], "mention");
    assert_eq!(inbox[0]["messageId"], "actual");
    assert!(inbox[0]["runId"].is_null());
    assert!(!inbox.to_string().contains("private"));
    assert_eq!(page(&state, &admin, path).await, json!([]));
    c.execute("UPDATE members SET roster_hidden=1 WHERE id='sm'", [])
        .unwrap();
    assert_eq!(page(&state, &member, path).await, json!([]));
    let tx = c.unchecked_transaction().unwrap();
    tx.execute("UPDATE members SET roster_hidden=0 WHERE id='sm'", [])
        .unwrap();
    tx.execute("UPDATE groups SET owner_member_id='sm' WHERE id='g'", [])
        .unwrap();
    assert!(feed(&tx, None, None).unwrap().is_empty());
    tx.execute("UPDATE members SET auth_user_id=NULL WHERE id='sm'", [])
        .unwrap();
    assert_eq!(feed(&tx, None, None).unwrap().len(), 1);
    tx.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    assert!(feed(&tx, None, None).unwrap().is_empty());
    tx.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    tx.execute(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
         VALUES('off-group','other','','am',1)",
        [],
    )
    .unwrap();
    tx.execute("UPDATE members SET group_id='off-group' WHERE id='sm'", [])
        .unwrap();
    assert!(feed(&tx, None, None).unwrap().is_empty());
    tx.execute("UPDATE members SET group_id='g' WHERE id='sm'", [])
        .unwrap();
    tx.execute(
        "UPDATE messages SET sender_member_id='sm' WHERE id='actual'",
        [],
    )
    .unwrap();
    assert!(feed(&tx, None, None).unwrap().is_empty());
}

#[tokio::test]
async fn notification_target_rechecks_authority_and_projects_only_the_visible_answer() {
    let (_file, state, c) = fixture().await;
    let (admin, member) = tokens(&state).await;
    insert(&c, "target", 100, false);
    let content=json!({"v":1,"parts":[{"channel":"thinking","text":"private reasoning"},{"channel":"final","text":"shown answer"}]}).to_string();
    c.execute(
        "UPDATE messages SET content=?1 WHERE id='out-target'",
        [content],
    )
    .unwrap();
    c.execute_batch(
        "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        VALUES('notice-old','g','am','selected by id','completed',1);
        INSERT INTO mentions VALUES('notice-old','sm');
        WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<600)
        INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        SELECT 'later'||i,'g','am','later text','completed',i+1 FROM seq;",
    )
    .unwrap();
    let notices = page(&state, &member, "/api/notifications").await;
    assert_eq!(notices.as_array().unwrap().len(), 2);
    for item in notices.as_array().unwrap() {
        let path = format!("/api/notifications/{}/target", item["id"].as_str().unwrap());
        let detail = page(&state, &member, &path).await;
        assert_eq!(detail["id"], item["id"]);
        assert_eq!(detail["messageId"], item["messageId"]);
        assert_eq!(detail["runId"], item["runId"]);
        assert_eq!(
            detail["body"],
            if item["kind"] == "mention" {
                "selected by id"
            } else {
                "shown answer"
            }
        );
        assert!(!detail.to_string().contains("private"));
        request(&state, &admin, &path, Value::Null, 404).await;
        c.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
            .unwrap();
        request(&state, &member, &path, Value::Null, 404).await;
        c.execute("UPDATE members SET is_active=1 WHERE id='sm'", [])
            .unwrap();
    }
    request(
        &state,
        &member,
        "/api/notifications/notice-old/target",
        Value::Null,
        404,
    )
    .await;
}

#[tokio::test]
async fn notification_manual_review_follows_permission_and_accepts_only_one_decision() {
    let (_file, state, c) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let path = "/api/notifications";
    insert(&c, "my-review", 100, false);
    insert(&c, "others-review", 200, true);
    c.execute_batch("UPDATE groups SET group_kind='chat',owner_member_id='am' WHERE id='g';
        UPDATE task_runs SET status='awaiting_review',review_status='pending',reviewer_member_id='a';").unwrap();
    assert_eq!(page(&state, &admin, path).await, json!([]));
    c.execute("UPDATE task_runs SET reviewer_member_id=NULL", [])
        .unwrap();
    let mine = page(&state, &member, path).await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(mine[0]["runId"], "my-review");
    assert_eq!(mine[0]["kind"], "review");
    assert_eq!(
        page(&state, &admin, path).await.as_array().unwrap().len(),
        2
    );
    let target = format!(
        "/api/notifications/{}/target",
        mine[0]["id"].as_str().unwrap()
    );
    assert_eq!(
        page(&state, &member, &target).await["body"],
        "private output"
    );
    let route = "/api/runs/my-review/review";
    let approve = json!({"decision":"approved"});
    let reject = json!({"decision":"rejected"});
    request(
        &state,
        &member,
        "/api/runs/others-review/review",
        reject.clone(),
        403,
    )
    .await;
    c.execute("UPDATE members SET is_active=0 WHERE id='sm'", [])
        .unwrap();
    request(&state, &member, &target, Value::Null, 404).await;
    request(&state, &member, route, approve.clone(), 403).await;
    c.execute("UPDATE members SET is_active=1 WHERE id='sm'", [])
        .unwrap();
    assert_eq!(
        request(&state, &member, route, approve.clone(), 200).await,
        json!(["approved", "completed"])
    );
    request(&state, &admin, route, reject.clone(), 409).await;
    request(&state, &member, &target, Value::Null, 404).await;
    assert_eq!(
        request(
            &state,
            &admin,
            "/api/runs/others-review/review",
            reject,
            200
        )
        .await,
        json!(["rejected", "changes_requested"])
    );
    request(
        &state,
        &admin,
        "/api/runs/others-review/review",
        approve,
        409,
    )
    .await;
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM run_events WHERE kind IN ('review_approved','review_rejected')",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
    assert_eq!(page(&state, &member, path).await[0]["kind"], "completed");
}

#[tokio::test]
async fn login_expired_is_bound_to_a_single_failed_attempt() {
    let (_file, state, c) = fixture().await;
    let (admin, member) = tokens(&state).await;
    let path = "/api/notifications";
    insert(&c, "expired", 100, false);
    let payload =
        json!({"groupId":"g","agentMemberId":"a","outputMessageId":"out-expired","evidence":{}});
    db::insert_run_event(&c, "expired", "cli_login_expired", &payload.to_string()).unwrap();
    assert_eq!(page(&state, &member, path).await[0]["kind"], "completed");
    c.execute("UPDATE task_runs SET status='failed',error_message='private session_expired' WHERE id='expired'",[]).unwrap();
    let notices = page(&state, &member, path).await;
    assert_eq!(notices.as_array().unwrap().len(), 1);
    assert_eq!(notices[0]["kind"], "login_expired");
    assert!(!notices.to_string().contains("private"));
    let detail = format!("{path}/{}/target", notices[0]["id"].as_str().unwrap());
    assert!(!page(&state, &member, &detail)
        .await
        .to_string()
        .contains("private"));
    assert_eq!(page(&state, &admin, path).await, json!([]));
    c.execute(
        "UPDATE task_runs SET output_message_id=NULL WHERE id='expired'",
        [],
    )
    .unwrap();
    assert_eq!(page(&state, &member, path).await[0]["kind"], "failed");
    request(&state, &member, &detail, Value::Null, 404).await;
}
