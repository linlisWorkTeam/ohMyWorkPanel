//! Platform accounts are independent from group membership. Neither a group
//! creator nor a client-supplied account name grants administrative access.
use super::{
    emit_presence,
    session::{session_error, SessionUpdates},
    AppState,
};
use crate::{
    auth::{self, WebSession},
    db,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

mod deletion;
pub(super) use deletion::{close, delete};

type Error = (StatusCode, &'static str);
type Outcome<T> = Result<T, Error>;
const UNAVAILABLE: Error = (StatusCode::INTERNAL_SERVER_ERROR, "账号操作失败。");
const MISSING: Error = (StatusCode::NOT_FOUND, "账号不存在。");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Account {
    id: String,
    username: String,
    is_admin: bool,
    online: bool,
    is_self: bool,
    disabled: bool,
}

#[derive(Deserialize)]
pub(super) struct Enabled {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ResetPassword {
    #[serde(default)]
    new_password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ChangePassword {
    #[serde(default)]
    current_password: String,
    #[serde(default)]
    new_password: String,
}

fn check_session(conn: &Connection, session: &WebSession) -> Outcome<()> {
    session
        .check(conn)
        .map_err(|e| (session_error(e), "无法确认当前会话。"))
}

fn require_admin(conn: &Connection, session: &WebSession) -> Outcome<()> {
    check_session(conn, session)?;
    if !db::is_admin_user(conn, &session.claims.sub).map_err(|_| UNAVAILABLE)? {
        return Err((StatusCode::FORBIDDEN, "仅平台管理员可管理账号。"));
    }
    Ok(())
}

fn require_other(conn: &Connection, session: &WebSession, target: &str) -> Outcome<()> {
    require_admin(conn, session)?;
    if auth::account_deleted(conn, target).map_err(|_| UNAVAILABLE)? {
        return Err(MISSING);
    }
    if target == session.claims.sub {
        return Err((StatusCode::BAD_REQUEST, "请使用本人账号设置。"));
    }
    Ok(())
}

pub(super) async fn list(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
) -> Outcome<Json<Vec<Account>>> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| UNAVAILABLE)?;
    let tx = conn.transaction().map_err(|_| UNAVAILABLE)?;
    require_admin(&tx, &session)?;
    let online = state.presence.online_user_ids();
    let mut query = tx
        .prepare(
            "SELECT id,username,is_admin,EXISTS(
                SELECT 1 FROM app_settings WHERE key='web_account_status:'||users.id AND value='disabled'
             ) FROM users
             WHERE NOT EXISTS(SELECT 1 FROM app_settings WHERE key='web_account_status:'||users.id AND value='deleted')
             ORDER BY username,id",
        )
        .map_err(|_| UNAVAILABLE)?;
    let rows = query
        .query_map([], |row| {
            let id: String = row.get(0)?;
            let disabled: bool = row.get(3)?;
            Ok(Account {
                disabled,
                online: !disabled && online.binary_search(&id).is_ok(),
                is_self: id == session.claims.sub,
                id,
                username: row.get(1)?,
                is_admin: row.get(2)?,
            })
        })
        .map_err(|_| UNAVAILABLE)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| UNAVAILABLE)?;
    Ok(Json(rows))
}

enum PasswordAction {
    Reset { target: String },
    Change { current: String },
}

impl PasswordAction {
    fn target<'a>(&'a self, conn: &Connection, session: &'a WebSession) -> Outcome<&'a str> {
        match self {
            Self::Reset { target } => {
                require_other(conn, session, target)?;
                Ok(target)
            }
            Self::Change { .. } => {
                check_session(conn, session)?;
                Ok(&session.claims.sub)
            }
        }
    }
}

fn password_hash(conn: &Connection, target: &str) -> Outcome<String> {
    conn.query_row(
        "SELECT password_hash FROM users WHERE id=?1",
        [target],
        |r| r.get(0),
    )
    .optional()
    .map_err(|_| UNAVAILABLE)?
    .ok_or(MISSING)
}

// The value checked by Argon2 may have been replaced while it ran. An old
// request cannot win over a password change, role change or session rotation.
fn commit_password(
    conn: &mut Connection,
    session: &WebSession,
    action: &PasswordAction,
    previous: &str,
    hash: &str,
) -> Outcome<()> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| UNAVAILABLE)?;
    let target = action.target(&tx, session)?;
    if password_hash(&tx, target)? != previous {
        return Err((StatusCode::CONFLICT, "密码已变更，请重试。"));
    }
    if tx
        .execute(
            "UPDATE users SET password_hash=?1 WHERE id=?2 AND password_hash=?3",
            params![hash, target, previous],
        )
        .map_err(|_| UNAVAILABLE)?
        != 1
    {
        return Err(UNAVAILABLE);
    }
    tx.commit().map_err(|_| UNAVAILABLE)
}

async fn set_password(
    state: Arc<AppState>,
    session: Arc<WebSession>,
    action: PasswordAction,
    new_password: String,
) -> Outcome<Json<()>> {
    tokio::task::spawn_blocking(move || {
        let mut conn = db::open_db(&state.db_path).map_err(|_| UNAVAILABLE)?;
        let previous = {
            let tx = conn.transaction().map_err(|_| UNAVAILABLE)?;
            let target = action.target(&tx, &session)?;
            password_hash(&tx, target)?
        };
        auth::validate_bootstrap_password(&new_password).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                "新密码至少需要 16 字节且不能全为空白。",
            )
        })?;
        if let PasswordAction::Change { current } = &action {
            if !auth::verify_password(current, &previous).map_err(|_| UNAVAILABLE)? {
                return Err((StatusCode::BAD_REQUEST, "当前密码不正确。"));
            }
        }
        let hash = auth::hash_password(&new_password).map_err(|_| UNAVAILABLE)?;
        commit_password(&mut conn, &session, &action, &previous, &hash)?;
        Ok(Json(()))
    })
    .await
    .map_err(|_| UNAVAILABLE)?
}

pub(super) async fn reset(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(target): Path<String>,
    Json(input): Json<ResetPassword>,
) -> Outcome<Json<()>> {
    set_password(
        state,
        session,
        PasswordAction::Reset { target },
        input.new_password,
    )
    .await
}

pub(super) async fn change(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Json(input): Json<ChangePassword>,
) -> Outcome<Json<()>> {
    set_password(
        state,
        session,
        PasswordAction::Change {
            current: input.current_password,
        },
        input.new_password,
    )
    .await
}

pub(super) async fn logout(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Extension(updates): Extension<SessionUpdates>,
    Path(target): Path<String>,
) -> Outcome<Json<()>> {
    change_access(state, session, updates, target, Access::Logout)
}

pub(super) async fn set_enabled(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Extension(updates): Extension<SessionUpdates>,
    Path(target): Path<String>,
    Json(input): Json<Enabled>,
) -> Outcome<Json<()>> {
    let action = if input.enabled {
        Access::Enable
    } else {
        Access::Disable
    };
    change_access(state, session, updates, target, action)
}

enum Access {
    Logout,
    Disable,
    Enable,
}

fn change_access(
    state: Arc<AppState>,
    session: Arc<WebSession>,
    updates: SessionUpdates,
    target: String,
    action: Access,
) -> Outcome<Json<()>> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| UNAVAILABLE)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| UNAVAILABLE)?;
    require_other(&tx, &session, &target)?;
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id=?1)",
            [&target],
            |r| r.get(0),
        )
        .map_err(|_| UNAVAILABLE)?;
    if !exists {
        return Err(MISSING);
    }
    // Replayed enable requests must not revoke a fresh login. During an
    // actual transition, keep the account blocked until late work from
    // previously running tasks has also been withdrawn.
    let changed = match action {
        Access::Logout => Vec::new(),
        Access::Disable => {
            auth::set_disabled(&tx, &target, true).map_err(|_| UNAVAILABLE)?;
            crate::groups::queue::withdrawal::cancel_account(&tx, &target)
                .map_err(|_| UNAVAILABLE)?
        }
        Access::Enable => {
            if !auth::account_disabled(&tx, &target).map_err(|_| UNAVAILABLE)? {
                return Ok(Json(()));
            }
            let groups = crate::groups::queue::withdrawal::cancel_account(&tx, &target)
                .map_err(|_| UNAVAILABLE)?;
            auth::set_disabled(&tx, &target, false).map_err(|_| UNAVAILABLE)?;
            groups
        }
    };
    commit_revocation(tx, &state, &updates, &target, changed)
}

fn commit_revocation(
    tx: rusqlite::Transaction<'_>,
    state: &AppState,
    updates: &SessionUpdates,
    target: &str,
    changed: Vec<String>,
) -> Outcome<Json<()>> {
    auth::revoke_session(&tx, target).map_err(|_| UNAVAILABLE)?;
    state
        .presence
        .clear_on_commit(target, tx, || emit_presence(&state.tx, target, false))
        .map_err(|_| UNAVAILABLE)?;
    updates.send_replace(());
    for group in changed {
        crate::groups::queue_access::refresh(state.sched.clone(), group);
    }
    Ok(Json(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_rechecks_admin_session_role_and_verified_hash_after_slow_work() {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        let _ = auth::initialize_web_signing_key(&conn);
        let hash = auth::hash_password("temporary test password").unwrap();
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin)
             VALUES('admin','admin',?1,1,1),('target','target',?1,1,0)",
            [&hash],
        )
        .unwrap();
        let login = |c: &mut Connection| {
            let (token, _) = auth::finish_login(c, "admin", "admin", &hash)
                .unwrap()
                .unwrap();
            WebSession::authenticate(c, &token).unwrap()
        };
        let admin = login(&mut conn);
        let action = PasswordAction::Reset {
            target: "target".into(),
        };
        let stale = |c: &mut Connection, actor: &WebSession| {
            commit_password(c, actor, &action, &hash, "outdated")
        };
        conn.execute("UPDATE users SET is_admin=0 WHERE id='admin'", [])
            .unwrap();
        assert!(matches!(
            stale(&mut conn, &admin),
            Err((StatusCode::FORBIDDEN, _))
        ));
        conn.execute("UPDATE users SET is_admin=1 WHERE id='admin'", [])
            .unwrap();
        let fresh = login(&mut conn);
        assert!(matches!(
            stale(&mut conn, &admin),
            Err((StatusCode::UNAUTHORIZED, _))
        ));
        conn.execute(
            "UPDATE users SET password_hash='changed' WHERE id='target'",
            [],
        )
        .unwrap();
        assert!(matches!(
            stale(&mut conn, &fresh),
            Err((StatusCode::CONFLICT, _))
        ));
        assert!(password_hash(&conn, "target").unwrap() == "changed");
        let tx = conn.transaction().unwrap();
        auth::retire_account(&tx, "target").unwrap();
        tx.commit().unwrap();
        assert!(matches!(
            stale(&mut conn, &fresh),
            Err((StatusCode::NOT_FOUND, _))
        ));
        assert!(auth::account_deleted(&conn, "target").unwrap());
    }
}
