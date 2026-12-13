use super::*;

async fn project() -> (NamedTempFile, Arc<AppState>, rusqlite::Connection) {
    let fixture = queue_fixture().await;
    fixture.2.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
         VALUES('other','Other','.','remote',1,'project');
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
         VALUES('remote','other','user','Other','','',1,'u-alone');
         INSERT INTO roadmap_items(id,group_id,title,created_at)
         VALUES('r','g','Plan',1),('r2','other','Other plan',1),('empty','g','No work',2);
         INSERT INTO features(id,group_id,title,assignee_member_id,target_roadmap_item_id,created_at,updated_at)
         VALUES('f','g','Feature','a','r',1,1),('f2','other','Other feature','remote','r2',1,1);
         INSERT INTO feature_tasks(id,feature_id,title,created_at)
         VALUES('t','f','Task',1),('t2','f2','Other task',1);
         INSERT INTO roadmap_orchestrations(id,group_id,roadmap_item_id,status,created_at,updated_at)
         VALUES('o','g','r','running',1,1);"
    ).unwrap();
    fixture
}

fn body<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Json<T> {
    Json(serde_json::from_value(value).unwrap())
}

#[track_caller]
fn denied<T>(result: Result<Json<T>, (StatusCode, String)>) {
    assert!(matches!(result, Err((StatusCode::FORBIDDEN, _))));
}

async fn deny_reads(state: &Arc<AppState>, user: &str) {
    let state = || State(state.clone());
    let auth = || claims(user, "root");
    let group = || Path("g".into());
    denied(list_roadmap_items_web(state(), auth(), group()).await);
    denied(list_features_web(state(), auth(), group()).await);
    denied(list_feature_tasks_web(state(), auth(), Path("f".into())).await);
    denied(get_roadmap_state_web(state(), auth(), group()).await);
    denied(list_orchestrations_web(state(), auth(), group()).await);
}

#[tokio::test]
async fn reads_check_membership_at_request_time() {
    let (_file, state, conn) = project().await;
    deny_reads(&state, "u-alone").await;
    let auth = || claims("u-scoped", "scoped_u");
    let s = || State(state.clone());
    let group = || Path("g".into());
    assert_eq!(
        list_roadmap_items_web(s(), auth(), group())
            .await
            .unwrap()
            .0
            .len(),
        2
    );
    assert_eq!(
        list_features_web(s(), auth(), group()).await.unwrap().0[0].id,
        "f"
    );
    assert_eq!(
        list_feature_tasks_web(s(), auth(), Path("f".into()))
            .await
            .unwrap()
            .0[0]
            .id,
        "t"
    );
    assert_eq!(
        get_roadmap_state_web(s(), auth(), group())
            .await
            .unwrap()
            .0
            .tasks
            .len(),
        1
    );
    assert_eq!(
        list_orchestrations_web(s(), auth(), group())
            .await
            .unwrap()
            .0[0]
            .id,
        "o"
    );
    denied(list_feature_tasks_web(s(), auth(), Path("f2".into())).await);
    conn.execute("UPDATE members SET roster_hidden=1 WHERE id='sm'", [])
        .unwrap();
    deny_reads(&state, "u-scoped").await;
    conn.execute(
        "UPDATE members SET roster_hidden=0,is_active=0 WHERE id='sm'",
        [],
    )
    .unwrap();
    deny_reads(&state, "u-scoped").await;
}

#[tokio::test]
async fn same_group_member_cannot_modify_any_project_object() {
    let (_file, state, conn) = project().await;
    let auth = || claims("u-scoped", "root");
    let s = || State(state.clone());
    let create = || json!({"groupId":"g","title":"New"});
    let update = || json!({"title":"Changed"});
    denied(create_roadmap_item_web(s(), auth(), body(create())).await);
    denied(create_feature_web(s(), auth(), body(create())).await);
    denied(
        create_feature_task_web(s(), auth(), body(json!({"featureId":"f","title":"New"}))).await,
    );
    denied(update_roadmap_item_web(s(), auth(), Path("r".into()), body(update())).await);
    denied(update_feature_web(s(), auth(), Path("f".into()), body(update())).await);
    denied(update_feature_task_web(s(), auth(), Path("t".into()), body(update())).await);
    denied(delete_feature_task_web(s(), auth(), Path("t".into())).await);
    denied(delete_feature_web(s(), auth(), Path("f".into())).await);
    denied(delete_roadmap_item_web(s(), auth(), Path("r".into())).await);
    let original = crate::db::get_roadmap_state_db(&conn, "g").unwrap();
    assert_eq!(original.features.len(), 1);
    assert_eq!(original.tasks[0].title, "Task");
}

#[tokio::test]
async fn owner_and_admin_manage_only_active_projects() {
    let (_file, state, conn) = project().await;
    let s = || State(state.clone());
    let owner = || claims("u-owner", "owner");
    let admin = || claims("u-admin", "admin");
    let item = || body(json!({"groupId":"g","title":"New"}));
    let Json(roadmap) = create_roadmap_item_web(s(), owner(), item()).await.unwrap();
    let Json(feature) = create_feature_web(
        s(),
        owner(),
        body(json!({
            "title": "New", "groupId": "g",
            "assigneeMemberId": "a", "targetRoadmapItemId": roadmap.id
        })),
    )
    .await
    .unwrap();
    let Json(updated) = update_feature_web(
        s(),
        admin(),
        Path(feature.id.clone()),
        body(json!({"assigneeMemberId":"sm"})),
    )
    .await
    .unwrap();
    assert_eq!(updated.assignee_member_id.as_deref(), Some("sm"));
    assert_eq!(updated.target_roadmap_item_id.as_ref(), Some(&roadmap.id));
    let Json(renamed) = update_roadmap_item_web(
        s(),
        owner(),
        Path(roadmap.id.clone()),
        body(json!({"title":"Updated"})),
    )
    .await
    .unwrap();
    assert_eq!(renamed.title, "Updated");
    let Json(task) = create_feature_task_web(
        s(),
        admin(),
        body(json!({"featureId":feature.id,"title":"New"})),
    )
    .await
    .unwrap();
    assert!(
        update_feature_task_web(
            s(),
            owner(),
            Path(task.id.clone()),
            body(json!({"done":true}))
        )
        .await
        .unwrap()
        .0
        .done
    );
    let Json(()) = delete_feature_task_web(s(), admin(), Path(task.id))
        .await
        .unwrap();
    let Json(()) = delete_feature_web(s(), owner(), Path(feature.id))
        .await
        .unwrap();
    let Json(()) = delete_roadmap_item_web(s(), admin(), Path(roadmap.id))
        .await
        .unwrap();
    conn.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    denied(create_roadmap_item_web(s(), owner(), item()).await);
    denied(create_roadmap_item_web(s(), admin(), item()).await);
    conn.execute(
        "UPDATE groups SET archived=0,group_kind='chat' WHERE id='g'",
        [],
    )
    .unwrap();
    denied(create_roadmap_item_web(s(), admin(), item()).await);
}

#[tokio::test]
async fn actual_target_group_controls_mutations_even_if_payload_claims_a_local_group() {
    let (_file, state, _conn) = project().await;
    let s = || State(state.clone());
    let auth = || claims("u-owner", "owner");
    let fake = || json!({"groupId":"g","featureId":"f","title":"New"});
    denied(update_roadmap_item_web(s(), auth(), Path("r2".into()), body(fake())).await);
    denied(update_feature_web(s(), auth(), Path("f2".into()), body(fake())).await);
    denied(update_feature_task_web(s(), auth(), Path("t2".into()), body(fake())).await);
    denied(
        create_feature_task_web(s(), auth(), body(json!({"featureId":"f2","title":"New"}))).await,
    );
}

#[tokio::test]
async fn cross_group_links_and_unavailable_assignees_are_refused() {
    let (_file, state, conn) = project().await;
    let s = || State(state.clone());
    let auth = || claims("u-admin", "admin");
    conn.execute_batch(
        "UPDATE members SET roster_hidden=1 WHERE id='sm';
         UPDATE members SET is_active=0 WHERE id='b';
         UPDATE members SET auth_user_id=NULL WHERE id='om'",
    )
    .unwrap();
    for (member, roadmap) in [
        ("remote", "r"),
        ("a", "r2"),
        ("sm", "r"),
        ("b", "r"),
        ("om", "r"),
    ] {
        let input = || {
            json!({
                "title": "New", "groupId": "g", "assigneeMemberId": member,
                "targetRoadmapItemId": roadmap
            })
        };
        denied(create_feature_web(s(), auth(), body(input())).await);
        denied(update_feature_web(s(), auth(), Path("f".into()), body(input())).await);
    }
    let features = crate::db::get_features(&conn, "g").unwrap();
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].title, "Feature");
}

#[tokio::test]
async fn legacy_mismatches_are_absent_from_lists_state_and_task_routes() {
    let (_file, state, conn) = project().await;
    conn.execute_batch(
        "INSERT INTO features(id,group_id,title,assignee_member_id,target_roadmap_item_id,created_at,updated_at)
         VALUES('bad1','g','Other member','remote','r',2,2),('bad2','g','Other plan',NULL,'r2',3,3);
         INSERT INTO feature_tasks(id,feature_id,title,created_at)
         VALUES('bad-task','bad1','Other work',1);
         INSERT INTO roadmap_orchestrations(id,group_id,roadmap_item_id,status,created_at,updated_at)
         VALUES('bad-o','g','r2','paused',1,2);"
    ).unwrap();
    let s = || State(state.clone());
    let auth = || claims("u-owner", "owner");
    let group = || Path("g".into());
    let Json(board) = get_roadmap_state_web(s(), auth(), group()).await.unwrap();
    assert_eq!(board.features.len(), 1);
    assert_eq!(board.features[0].id, "f");
    assert_eq!(board.tasks.len(), 1);
    assert_eq!(board.tasks[0].id, "t");
    assert_eq!(
        list_features_web(s(), auth(), group())
            .await
            .unwrap()
            .0
            .len(),
        1
    );
    assert_eq!(
        list_orchestrations_web(s(), auth(), group())
            .await
            .unwrap()
            .0
            .len(),
        1
    );
    denied(list_feature_tasks_web(s(), auth(), Path("bad1".into())).await);
    denied(delete_feature_task_web(s(), auth(), Path("bad-task".into())).await);
    // ON DELETE SET NULL would otherwise mutate the foreign group's feature.
    denied(delete_roadmap_item_web(s(), claims("u-alone", "other"), Path("r2".into())).await);
}

#[tokio::test]
async fn orchestration_controls_require_a_manager_and_return_forbidden() {
    let (_file, state, _conn) = project().await;
    let s = || State(state.clone());
    let auth = || claims("u-scoped", "root");
    let orch = || Path("o".into());
    denied(start_roadmap_item_web(s(), auth(), Path("empty".into())).await);
    denied(pause_orchestration_web(s(), auth(), orch()).await);
    denied(resume_orchestration_web(s(), auth(), orch()).await);
    denied(cancel_orchestration_web(s(), auth(), orch()).await);
    let Json(paused) = pause_orchestration_web(s(), claims("u-owner", "owner"), orch())
        .await
        .unwrap();
    assert_eq!(paused.status, "paused");
    let Json(cancelled) = cancel_orchestration_web(s(), claims("u-admin", "admin"), orch())
        .await
        .unwrap();
    assert_eq!(cancelled.status, "cancelled");
}

#[tokio::test]
async fn stale_owner_token_after_account_deletion_cannot_read_or_write() {
    let (_file, state, conn) = project().await;
    // auth_user_id is a legacy text column; stale references may survive account removal.
    conn.execute("DELETE FROM users WHERE id='u-owner'", [])
        .unwrap();
    deny_reads(&state, "u-owner").await;
    denied(delete_feature_web(State(state), claims("u-owner", "owner"), Path("f".into())).await);
}
