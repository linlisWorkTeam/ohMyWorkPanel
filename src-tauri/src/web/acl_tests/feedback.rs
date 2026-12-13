use super::*;
use crate::models::MessageFeedback;

type FeedbackResult = Result<Json<MessageFeedback>, (StatusCode, String)>;

async fn read(state: &Arc<AppState>, user: &str, message: &str, member: &str) -> FeedbackResult {
    get_message_feedback_web(
        State(state.clone()),
        claims(user, "root"),
        Path(message.into()),
        axum::extract::Query(FeedbackQuery {
            member_id: member.into(),
        }),
    )
    .await
}

async fn vote(
    state: &Arc<AppState>,
    user: &str,
    message: &str,
    member: &str,
    value: Option<&str>,
) -> FeedbackResult {
    vote_message_web(
        State(state.clone()),
        claims(user, "root"),
        Path(message.into()),
        Json(VoteMessageBody {
            member_id: member.into(),
            vote: value.map(str::to_owned),
        }),
    )
    .await
}

#[track_caller]
fn forbidden(result: FeedbackResult) {
    assert_eq!(result.unwrap_err().0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn personal_vote_can_change_or_clear_without_affecting_another_members_vote() {
    let (_file, state, _conn) = queue_fixture().await;
    let mine = |value| vote(&state, "u-scoped", "out", "sm", value);
    let Json(first) = mine(Some("up")).await.unwrap();
    assert_eq!(json!(first), json!({"up":1,"down":0,"myVote":"up"}));
    let Json(admin) = vote(&state, "u-admin", "out", "am", Some("up"))
        .await
        .unwrap();
    assert_eq!(admin.up, 2);
    let Json(changed) = mine(Some("down")).await.unwrap();
    assert_eq!(json!(changed), json!({"up":1,"down":1,"myVote":"down"}));
    assert_eq!(
        mine(Some("wrong")).await.unwrap_err().0,
        StatusCode::BAD_REQUEST
    );
    let Json(before_clear) = read(&state, "u-scoped", "out", "sm").await.unwrap();
    assert_eq!(json!(before_clear), json!(changed));
    let Json(cleared) = mine(None).await.unwrap();
    assert_eq!(json!(cleared), json!({"up":1,"down":0}));
}

#[tokio::test]
async fn personal_feedback_is_not_readable_as_another_member() {
    let (_file, state, conn) = queue_fixture().await;
    crate::db::vote_message(&conn, "out", "sm", Some("up")).unwrap();
    for user in ["u-admin", "u-owner", "u-alone"] {
        forbidden(read(&state, user, "out", "sm").await);
    }
    forbidden(read(&state, "u-scoped", "missing", "sm").await);
}

#[tokio::test]
async fn even_admin_cannot_cast_or_clear_someone_elses_vote() {
    let (_file, state, conn) = queue_fixture().await;
    crate::db::vote_message(&conn, "out", "sm", Some("up")).unwrap();
    for user in ["u-admin", "u-owner", "u-alone"] {
        forbidden(vote(&state, user, "out", "sm", Some("down")).await);
        forbidden(vote(&state, user, "out", "sm", None).await);
    }
    forbidden(vote(&state, "u-scoped", "missing", "sm", Some("up")).await);
    assert_eq!(
        crate::db::get_message_feedback(&conn, "out", "sm").unwrap(),
        (1, 0, Some("up".into()))
    );
}

#[tokio::test]
async fn even_a_user_in_both_groups_must_use_the_membership_of_the_message_group() {
    let (_file, state, conn) = queue_fixture().await;
    conn.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
         VALUES('other','Other','','sm2',1,'chat');
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
         VALUES('sm2','other','user','Scoped','','',1,'u-scoped');
         INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
         VALUES('other-msg','other','sm2','hello','completed',1);"
    ).unwrap();
    for (user, member) in [("u-scoped", "sm"), ("u-admin", "am")] {
        forbidden(vote(&state, user, "other-msg", member, Some("up")).await);
        forbidden(read(&state, user, "other-msg", member).await);
    }
    let Json(feedback) = vote(&state, "u-scoped", "other-msg", "sm2", Some("up"))
        .await
        .unwrap();
    assert_eq!(feedback.up, 1);
}

#[tokio::test]
async fn removal_revokes_both_operations_and_preserves_prior_vote() {
    let (_file, state, conn) = queue_fixture().await;
    let _ = vote(&state, "u-scoped", "out", "sm", Some("up"))
        .await
        .unwrap();
    let _ = remove_member_web(
        State(state.clone()),
        claims("u-admin", "admin_u"),
        Path(("g".into(), "sm".into())),
    )
    .await
    .unwrap();
    forbidden(read(&state, "u-scoped", "out", "sm").await);
    forbidden(vote(&state, "u-scoped", "out", "sm", None).await);
    assert_eq!(
        crate::db::get_message_feedback(&conn, "out", "sm").unwrap(),
        (1, 0, Some("up".into()))
    );
}

#[tokio::test]
async fn hidden_and_nonhuman_member_rows_do_not_grant_feedback() {
    let (_file, state, conn) = queue_fixture().await;
    for (kind, hidden) in [("user", 1), ("agent", 0)] {
        conn.execute(
            "UPDATE members SET kind=?1, roster_hidden=?2 WHERE id='sm'",
            params![kind, hidden],
        )
        .unwrap();
        forbidden(read(&state, "u-scoped", "out", "sm").await);
        forbidden(vote(&state, "u-scoped", "out", "sm", Some("up")).await);
    }
}

#[tokio::test]
async fn archived_feedback_is_readable_but_cannot_be_changed_or_cleared() {
    let (_file, state, conn) = queue_fixture().await;
    let mine = |value| vote(&state, "u-scoped", "out", "sm", value);
    let _ = mine(Some("up")).await.unwrap();
    conn.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    forbidden(mine(Some("down")).await);
    forbidden(mine(None).await);
    assert!(crate::db::vote_message(&conn, "out", "sm", None).is_err());
    let saved = read(&state, "u-scoped", "out", "sm").await.unwrap().0;
    assert_eq!(json!(saved), json!({"up":1,"down":0,"myVote":"up"}));
    forbidden(read(&state, "u-alone", "out", "sm").await);
    conn.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    assert_eq!(mine(None).await.unwrap().up, 0);
}
