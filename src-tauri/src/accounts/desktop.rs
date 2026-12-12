//! First-run state belongs to this desktop database. A missing marker means
//! a pre-existing installation, never permission to reclaim an account.
use super::auth;
use crate::db::{self, AppResult};
use crate::groups::guide::{self, Access};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Serialize;
use std::path::Path;

const STEP: &str = "desktop_setup_step";

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum Startup {
    Admin,
    Environment {
        username: String,
    },
    Ready {
        username: Option<String>,
        #[serde(rename = "guideAccess", skip_serializing_if = "Option::is_none")]
        guide_access: Option<Access>,
    },
}

pub fn initialize(path: &Path) -> AppResult<()> {
    // Reserve first run before normal seeding. A crash between the two
    // transactions must not turn a new installation into a legacy one.
    {
        let mut conn = db::open_db(path)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let empty: bool = tx
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table')",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if empty {
            db::ensure_settings_table(&tx)?;
            db::set_setting_str(&tx, STEP, "admin")?;
        }
        tx.commit().map_err(|e| e.to_string())?;
    }
    db::init_db(path)
}

pub fn startup(conn: &Connection) -> AppResult<Startup> {
    match db::get_setting_str(conn, STEP)?.as_deref() {
        None => Ok(Startup::Ready {
            username: None,
            guide_access: None,
        }),
        Some("admin") => Ok(Startup::Admin),
        Some(step @ ("environment" | "ready")) => {
            let username: String = conn
                .query_row(
                    "SELECT username FROM users WHERE id='seed-user-root' AND is_admin=1",
                    [],
                    |row| row.get(0),
                )
                .map_err(|_| "无法读取本地管理员账号。".to_string())?;
            if step == "environment" {
                Ok(Startup::Environment { username })
            } else {
                Ok(Startup::Ready {
                    username: Some(username),
                    guide_access: guide::access(conn)?,
                })
            }
        }
        Some(_) => Err("无法识别本地初始化进度，请检查应用版本。".into()),
    }
}

pub fn create_admin(conn: &mut Connection, username: &str, password: &str) -> AppResult<Startup> {
    let username = username.trim();
    if username.is_empty() || username.chars().any(char::is_control) {
        return Err("请输入有效的本地用户名。".into());
    }
    if password.len() < 16 || password.trim().is_empty() {
        return Err("密码至少需要 16 字节且不能全为空白。".into());
    }
    let hash = auth::hash_password(password)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if startup(&tx)? != Startup::Admin {
        return Err("此设备已完成管理员设置。".into());
    }
    let changed = tx
        .execute(
            "UPDATE users SET username=?1,password_hash=?2
         WHERE id='seed-user-root' AND username='root' AND is_admin=1 AND password_hash=?3",
            params![username, hash, auth::LOCKED_PASSWORD],
        )
        .map_err(|e| e.to_string())?;
    if changed != 1 {
        return Err("本地管理员已存在或身份已变更，不能覆盖。".into());
    }
    let linked = tx
        .execute(
            "UPDATE members SET display_name=?1, auth_user_id='seed-user-root'
         WHERE group_id='seed-group-ohmyworkpanel' AND id='seed-member-owner-root'
         AND kind='user' AND (auth_user_id IS NULL OR auth_user_id='seed-user-root')",
            [username],
        )
        .map_err(|e| e.to_string())?;
    if linked != 1 {
        return Err("无法关联默认群管理员。".into());
    }
    db::set_setting_str(&tx, STEP, "environment")?;
    let result = startup(&tx)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

pub fn finish(conn: &Connection) -> AppResult<Startup> {
    let detected = crate::agent_config::cli_presence()
        .into_iter()
        .filter(|tool| tool.present)
        .map(|tool| tool.cli)
        .collect::<Vec<_>>();
    finish_with(conn, &detected)
}

pub(crate) fn finish_with(conn: &Connection, detected: &[String]) -> AppResult<Startup> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let changed = tx
        .execute(
            "UPDATE app_settings SET value='ready' WHERE key=?1 AND value='environment'",
            [STEP],
        )
        .map_err(|e| e.to_string())?;
    if changed != 1 {
        return Err("请先创建本地管理员，或重新加载当前进度。".into());
    }
    guide::populate(&tx, detected)?;
    let result = startup(&tx)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

pub fn resume(conn: &Connection) -> AppResult<Startup> {
    let changed = conn.execute(
        "UPDATE app_settings SET value='environment' WHERE key=?1 AND value='ready'
         AND EXISTS (SELECT 1 FROM app_settings WHERE key='desktop_guide_access' AND value IN ('empty','chat'))",
        [STEP],
    ).map_err(|e|e.to_string())?;
    if changed != 1 {
        return Err("当前不能重新进入初始化。".into());
    }
    startup(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SECRET: &str = "test-local-passphrase";

    #[test]
    fn fresh_desktop_requires_an_admin_even_after_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("desktop.db");
        for _ in 0..2 {
            initialize(&path).unwrap();
            let conn = db::open_db(&path).unwrap();
            assert_eq!(
                db::get_setting_str(&conn, "desktop_setup_step")
                    .unwrap()
                    .as_deref(),
                Some("admin")
            );
            assert_eq!(startup(&conn).unwrap(), Startup::Admin);
            assert!(finish(&conn).is_err());
        }
    }

    #[test]
    fn local_identity_and_wizard_progress_survive_restart() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path();
        initialize(path).unwrap();
        let mut conn = db::open_db(path).unwrap();
        for (name, password) in [
            ("  ", SECRET),
            ("alice", "short"),
            ("alice", "                 "),
        ] {
            assert!(create_admin(&mut conn, name, password).is_err());
        }
        let env = create_admin(&mut conn, " alice ", SECRET).unwrap();
        assert_eq!(
            serde_json::to_value(&env).unwrap(),
            serde_json::json!({"step":"environment","username":"alice"})
        );
        drop(conn);
        initialize(path).unwrap();
        let mut conn = db::open_db(path).unwrap();
        assert_eq!(startup(&conn).unwrap(), env);
        assert!(create_admin(&mut conn, "someone", SECRET).is_err());
        let hash: String = conn
            .query_row(
                "SELECT u.password_hash FROM users u JOIN members m ON m.auth_user_id=u.id
             WHERE u.id='seed-user-root' AND u.username='alice' AND u.is_admin=1
             AND m.id='seed-member-owner-root' AND m.display_name='alice'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_ne!(hash, SECRET);
        assert!(auth::verify_password(SECRET, &hash).unwrap());
        let ready = finish_with(&conn, &[]).unwrap();
        assert_eq!(
            ready,
            Startup::Ready {
                username: Some("alice".into()),
                guide_access: Some(Access::Empty)
            }
        );
        drop(conn);
        initialize(path).unwrap();
        let conn = db::open_db(path).unwrap();
        assert_eq!(startup(&conn).unwrap(), ready);
        let count: i64 = conn
            .query_row("SELECT count(*) FROM users WHERE is_admin=1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn failed_owner_link_rolls_back_account_and_step() {
        let file = tempfile::NamedTempFile::new().unwrap();
        initialize(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "CREATE TRIGGER deny_link BEFORE UPDATE OF auth_user_id ON members
            BEGIN SELECT RAISE(ABORT, 'test link failure'); END;",
        )
        .unwrap();
        assert!(create_admin(&mut conn, "alice", SECRET).is_err());
        assert_eq!(startup(&conn).unwrap(), Startup::Admin);
        conn.execute_batch("DROP TRIGGER deny_link").unwrap();
        assert!(create_admin(&mut conn, "alice", SECRET).is_ok());
    }

    #[test]
    fn legacy_and_web_databases_cannot_be_claimed() {
        for password in [None, Some(SECRET)] {
            let file = tempfile::NamedTempFile::new().unwrap();
            db::init_db_with_admin_password(file.path(), password).unwrap();
            let conn = db::open_db(file.path()).unwrap();
            conn.execute(
                "UPDATE groups SET name='历史项目' WHERE id='seed-group-ohmyworkpanel'",
                [],
            )
            .unwrap();
            drop(conn);
            initialize(file.path()).unwrap();
            let mut conn = db::open_db(file.path()).unwrap();
            assert_eq!(
                startup(&conn).unwrap(),
                Startup::Ready {
                    username: None,
                    guide_access: None
                }
            );
            assert!(create_admin(&mut conn, "alice", SECRET).is_err());
            let name: String = conn
                .query_row(
                    "SELECT name FROM groups WHERE id='seed-group-ohmyworkpanel'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(name, "历史项目");
            assert!(db::get_setting_str(&conn, STEP).unwrap().is_none());
        }
    }
}
