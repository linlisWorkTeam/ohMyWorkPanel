use super::*;

fn forbidden<T>(result: Result<T, (StatusCode, String)>) {
    assert!(matches!(result, Err((StatusCode::FORBIDDEN, _))));
}

#[tokio::test]
async fn only_platform_admin_can_change_the_shared_model() {
    let (_file, state, conn) = queue_fixture().await;
    // Legacy rows may contain a raw key. Only the presence flag belongs in Web responses.
    conn.execute(
        "INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at,model,api_key)
         VALUES('a','codex','codex','idle',1,'existing','test-key-marker')",
        [],
    ).unwrap();
    let update = |user, model: &str| {
        put_member_model_web(
            State(state.clone()),
            claims(user, "root"),
            Path("a".into()),
            Json(MemberModelBody {
                model: Some(model.into()),
            }),
        )
    };
    for user in ["u-scoped", "u-alone", "u-owner"] {
        forbidden(update(user, "blocked").await);
    }
    let read = || {
        get_group(
            State(state.clone()),
            claims("u-scoped", "scoped_u"),
            Path("g".into()),
        )
    };
    let Json(group) = read().await.unwrap();
    let agent = group.members.iter().find(|m| m.id == "a").unwrap();
    assert_eq!(agent.model.as_deref(), Some("existing"));
    assert!(agent.api_key_set);
    assert!(!serde_json::to_string(&group)
        .unwrap()
        .contains("test-key-marker"));
    assert!(matches!(
        update("u-admin", "chosen").await,
        Err((StatusCode::CONFLICT, _))
    ));
    conn.execute(
        "UPDATE task_runs SET status='completed' WHERE id='other-wait'",
        [],
    )
    .unwrap();
    let Json(updated) = update("u-admin", "chosen").await.unwrap();
    assert_eq!(updated.model.as_deref(), Some("chosen"));
    assert!(!serde_json::to_string(&updated)
        .unwrap()
        .contains("test-key-marker"));
    conn.execute("UPDATE users SET is_admin=0 WHERE id='u-admin'", [])
        .unwrap();
    forbidden(update("u-admin", "after-demotion").await);
    let Json(group) = read().await.unwrap();
    assert_eq!(
        group
            .members
            .iter()
            .find(|m| m.id == "a")
            .unwrap()
            .model
            .as_deref(),
        Some("chosen")
    );
}

#[tokio::test]
async fn workspace_permission_precedes_member_lookup_and_validation() {
    let (_file, state) = test_state().await;
    for id in ["missing", "sm"] {
        forbidden(
            put_member_workspace_web(
                State(state.clone()),
                claims("u-scoped", "root"),
                Path(id.into()),
                Json(MemberWorkspaceBody {
                    workspace_path: "".into(),
                }),
            )
            .await,
        );
    }
}

#[tokio::test]
async fn runtime_settings_are_readable_but_only_platform_admin_can_write() {
    let (_file, state) = test_state().await;
    let read = || get_settings_web(State(state.clone()));
    let Json(mut settings) = read().await.unwrap();
    let timeout = settings.run_timeout_seconds;
    settings.run_timeout_seconds += 1;
    let update = |user| {
        update_settings_web(
            State(state.clone()),
            claims(user, "root"),
            Json(settings.clone()),
        )
    };
    forbidden(update("u-scoped").await);
    assert_eq!(read().await.unwrap().0.run_timeout_seconds, timeout);
    let Json(saved) = update("u-admin").await.unwrap();
    assert_eq!(saved.run_timeout_seconds, timeout + 1);
    assert_eq!(read().await.unwrap().0.run_timeout_seconds, timeout + 1);
}

#[tokio::test]
async fn only_platform_admin_can_list_server_directories() {
    let (_file, state) = test_state().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("child")).unwrap();
    let list = |user| {
        list_server_dir_web(
            State(state.clone()),
            claims(user, "root"),
            axum::extract::Query([("path".into(), dir.path().display().to_string())].into()),
        )
    };
    forbidden(list("u-scoped").await);
    let Json(listing) = list("u-admin").await.unwrap();
    assert!(listing
        .entries
        .iter()
        .any(|entry| entry.is_dir && entry.name == "child"));
}

#[tokio::test]
async fn only_platform_admin_can_create_server_directories() {
    let (_file, state) = test_state().await;
    let dir = tempfile::tempdir().unwrap();
    let mkdir = |user| {
        create_server_dir_web(
            State(state.clone()),
            claims(user, "root"),
            Json(MkdirBody {
                parent: dir.path().display().to_string(),
                name: "child".into(),
            }),
        )
    };
    forbidden(mkdir("u-scoped").await);
    assert!(!dir.path().join("child").exists());
    let _ = mkdir("u-admin").await.unwrap();
    assert!(dir.path().join("child").is_dir());
}

#[tokio::test]
async fn server_ocr_checks_platform_admin_before_parsing_a_path() {
    let (_file, state) = test_state().await;
    // Missing path stops before invoking the host OCR tool.
    let ocr = |user| ocr_image_web(State(state.clone()), claims(user, "root"), Json(json!({})));
    forbidden(ocr("u-scoped").await);
    assert_eq!(ocr("u-admin").await.unwrap_err().0, StatusCode::BAD_REQUEST);
}
