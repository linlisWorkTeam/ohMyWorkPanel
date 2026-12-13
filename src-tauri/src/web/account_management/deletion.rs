//! Permanent Web retirement is a single transaction. No member-removal
//! cascade may erase messages, detach historical owners or stop active work.
use super::*;
use rusqlite::Transaction;

#[derive(Deserialize)]
pub(in crate::web) struct DeleteAccount {
    #[serde(default)]
    username: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::web) struct CloseAccount {
    #[serde(default)]
    current_password: String,
}

pub(in crate::web) async fn delete(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Extension(updates): Extension<SessionUpdates>,
    Path(target): Path<String>,
    Json(input): Json<DeleteAccount>,
) -> Outcome<Json<()>> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| UNAVAILABLE)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| UNAVAILABLE)?;
    require_other(&tx, &session, &target)?;
    let username: String = tx
        .query_row("SELECT username FROM users WHERE id=?1", [&target], |r| {
            r.get(0)
        })
        .optional()
        .map_err(|_| UNAVAILABLE)?
        .ok_or(MISSING)?;
    if input.username.is_empty() || username != input.username {
        return Err((StatusCode::BAD_REQUEST, "确认的用户名与目标账号不一致。"));
    }
    retire(tx, &state, &updates, &target)
}

pub(in crate::web) async fn close(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Extension(updates): Extension<SessionUpdates>,
    Json(input): Json<CloseAccount>,
) -> Outcome<Json<()>> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| UNAVAILABLE)?;
    let target = &session.claims.sub;
    check_session(&conn, &session)?;
    let previous = password_hash(&conn, target)?;
    let verified = tokio::task::spawn_blocking(move || {
        if input.current_password.is_empty()
            || !auth::verify_password(&input.current_password, &previous)
                .map_err(|_| UNAVAILABLE)?
        {
            return Err((StatusCode::BAD_REQUEST, "当前密码不正确。"));
        }
        Ok(previous)
    })
    .await
    .map_err(|_| UNAVAILABLE)??;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| UNAVAILABLE)?;
    check_session(&tx, &session)?;
    if password_hash(&tx, target)? != verified {
        return Err((StatusCode::CONFLICT, "密码已变更，请重试。"));
    }
    retire(tx, &state, &updates, target)
}

fn retire(
    tx: Transaction<'_>,
    state: &AppState,
    updates: &SessionUpdates,
    target: &str,
) -> Outcome<Json<()>> {
    if db::is_admin_user(&tx, target).map_err(|_| UNAVAILABLE)?
        && !auth::has_other_admin(&tx, target).map_err(|_| UNAVAILABLE)?
    {
        return Err((StatusCode::CONFLICT, "不能注销最后一名有效平台管理员。"));
    }
    // The original seed owner predates auth_user_id. Its fixed identifiers
    // are the only implicit association; never infer a link from a name.
    if target == "seed-user-root" {
        tx.execute(
            "UPDATE members SET auth_user_id='seed-user-root'
             WHERE id='seed-member-owner-root' AND group_id='seed-group-ohmyworkpanel'
               AND kind='user' AND auth_user_id IS NULL",
            [],
        )
        .map_err(|_| UNAVAILABLE)?;
    }
    let groups = tx
        .prepare("SELECT DISTINCT group_id FROM members WHERE kind='user' AND auth_user_id=?1")
        .and_then(|mut query| {
            query
                .query_map([target], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|_| UNAVAILABLE)?;
    super::super::profile::clear(&tx, target)?;
    auth::retire_account(&tx, target).map_err(|_| UNAVAILABLE)?;
    let changed =
        crate::groups::queue::withdrawal::cancel_account(&tx, target).map_err(|_| UNAVAILABLE)?;
    tx.execute(
        "UPDATE members SET is_active=0 WHERE kind='user' AND auth_user_id=?1",
        [target],
    )
    .map_err(|_| UNAVAILABLE)?;
    let still_active:bool=tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM members WHERE kind='user' AND auth_user_id=?1 AND is_active=1)",
        [target],|row|row.get(0)
    ).map_err(|_|UNAVAILABLE)?;
    if still_active {
        return Err(UNAVAILABLE);
    }
    let result = commit_revocation(tx, state, updates, target, changed)?;
    for group in groups {
        crate::web::web_emit(&state.tx, &group, "member_updated", None, None, None, None);
    }
    Ok(result)
}
