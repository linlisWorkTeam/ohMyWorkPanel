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
