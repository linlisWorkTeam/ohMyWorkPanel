use super::*;
use crate::goals::{service, GoalBudget, GoalStatus};

#[tokio::test]
async fn archived_history_only_group_readers_can_access_and_no_manager_can_abort() {
    let (_file, state, c) = version_fixture().await;
    let path = &state.db_path;
    let id = service::create_goal(path, "g", "historic", GoalBudget::default(), false)
        .unwrap()
        .id;
    service::start_goal(path, &id).unwrap();
    let paused = service::pause_goal(path, &id).unwrap();
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    let get = |user| get_goal_web(State(state.clone()), claims(user, "read"), Path(id.clone()));
    let list = |user| list_goals_web(State(state.clone()), claims(user, "read"), Path("g".into()));
    let abort = |user| {
        abort_goal_web(
            State(state.clone()),
            claims(user, "write"),
            Path(id.clone()),
        )
    };
    assert!(matches!(
        get("u-alone").await,
        Err((StatusCode::FORBIDDEN, _))
    ));
    assert!(matches!(
        list("u-alone").await,
        Err((StatusCode::FORBIDDEN, _))
    ));
    for user in ["u-scoped", "u-owner", "u-admin"] {
        assert_eq!(get(user).await.unwrap().0, paused);
        assert_eq!(list(user).await.unwrap().0, std::slice::from_ref(&paused));
        assert!(matches!(abort(user).await, Err((StatusCode::FORBIDDEN, _))));
        assert!(matches!(
            advance_goal_web(
                State(state.clone()),
                claims(user, "write"),
                Path(id.clone())
            )
            .await,
            Err((StatusCode::FORBIDDEN, _))
        ));
    }
    assert!(service::abort_goal(path, &id).is_err());
    assert_eq!(service::get_goal(path, &id).unwrap().unwrap(), paused);
    c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    assert!(matches!(
        abort("u-scoped").await,
        Err((StatusCode::FORBIDDEN, _))
    ));
    assert_eq!(
        abort("u-owner").await.unwrap().0.status,
        GoalStatus::Aborted
    );
}

#[tokio::test]
async fn archived_history_versions_reveal_no_live_repository_and_preserve_old_roadmaps() {
    let (_file, state, c) = version_fixture().await;
    let tmp = tempfile::tempdir().unwrap();
    c.execute(
        "UPDATE groups SET archived=1,workspace_path=?1 WHERE id='g'",
        [tmp.path().to_str().unwrap()],
    )
    .unwrap();
    c.execute(
        "UPDATE project_versions SET what='historic roadmap' WHERE id='v'",
        [],
    )
    .unwrap();
    let desktop = crate::workflow::access::Versions {
        path: &state.db_path,
        user: None,
    };
    let read =
        |user| version_board_web(State(state.clone()), claims(user, "read"), Path("g".into()));
    assert!(matches!(
        read("u-alone").await,
        Err((StatusCode::FORBIDDEN, _))
    ));
    for user in ["u-scoped", "u-owner", "u-admin"] {
        let board = read(user).await.unwrap().0;
        assert!(!board.can_manage && board.active_version_id.is_none());
        assert_eq!(board.versions[0].what, "historic roadmap");
        assert!(board
            .git
            .error
            .as_deref()
            .is_some_and(|s| s.contains("归档")));
        assert!(matches!(
            pause_version_web(
                State(state.clone()),
                claims(user, "write"),
                Path("v".into())
            )
            .await,
            Err((StatusCode::FORBIDDEN, _))
        ));
    }
    let b = desktop.board("g").await.unwrap();
    assert!(b.git.error.as_deref().is_some_and(|s| s.contains("归档")));
    assert!(!b.can_manage);
    assert!(desktop.pause("v").is_err());
    c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    assert!(desktop.pause("v").is_ok());
}
