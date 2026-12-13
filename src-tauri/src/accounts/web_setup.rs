//! Web-only first-run bootstrap. No marker means that a database may never
//! be claimed over HTTP, even if an old installation still has a locked root.
use super::auth;
use crate::db::{self, AppResult};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand_core::{OsRng, RngCore};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

const PENDING: &str = "web_setup_pending";
const CODE_FILE: &str = "web-setup-code";
const FILE_ERROR: &str = "无法安全写入管理员设置码文件。";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdminConfig {
    password: String,
}

fn configured_password(
    dir: &Path,
    direct: Option<OsString>,
    file: Option<OsString>,
) -> AppResult<Option<String>> {
    let json = dir.join("web-admin.json");
    let has_json = match fs::symlink_metadata(&json) {
        Ok(_) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(_) => return Err("无法检查管理员配置文件。".into()),
    };
    let password = match (direct, file, has_json) {
        (None, None, false) => return Ok(None),
        (Some(value), None, false) => value
            .into_string()
            .map_err(|_| "管理员密码必须是 UTF-8。")?,
        (None, Some(path), false) => fs::read_to_string(path)
            .map_err(|_| "无法读取管理员密码文件。")?
            .trim_end_matches(['\r', '\n'])
            .to_owned(),
        (None, None, true) => {
            let bytes = fs::read(json).map_err(|_| "无法读取管理员配置文件。")?;
            serde_json::from_slice::<AdminConfig>(&bytes)
                .map_err(|_| "管理员配置 web-admin.json 只能包含 password 字符串字段。")?
                .password
        }
        _ => return Err("管理员初始化配置冲突，请只提供一种密码来源。".into()),
    };
    auth::validate_bootstrap_password(&password)?;
    Ok(Some(password))
}

fn digest(code: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(code.trim().as_bytes()))
}

// Only write into a new private inode. Atomic replacement never truncates
// a linked target, including when another process changes the path mid-write.
fn rotate(dir: &Path) -> AppResult<String> {
    let path = dir.join(CODE_FILE);
    match fs::symlink_metadata(&path) {
        #[cfg(unix)]
        Ok(meta) if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 => {
            return Err(FILE_ERROR.into())
        }
        Ok(meta) if meta.is_file() => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(FILE_ERROR.into()),
    }
    let mut bytes = [0u8; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| "无法生成管理员设置码。")?;
    let code = URL_SAFE_NO_PAD.encode(bytes);
    let mut staged = tempfile::NamedTempFile::new_in(dir).map_err(|_| FILE_ERROR)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|_| FILE_ERROR)?;
    }
    writeln!(staged, "{code}").map_err(|_| FILE_ERROR)?;
    staged.as_file().sync_all().map_err(|_| FILE_ERROR)?;
    staged.persist(path).map_err(|_| FILE_ERROR)?;
    Ok(digest(&code))
}

fn pending(conn: &Connection) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT s.value FROM app_settings s JOIN users u ON u.id='seed-user-root'
         WHERE s.key=?1 AND u.username='root' AND u.password_hash=?2 AND u.is_admin=1
           AND NOT EXISTS(SELECT 1 FROM users WHERE is_admin=1 AND id<>u.id)",
        params![PENDING, auth::LOCKED_PASSWORD],
        |row| row.get(0),
    )
    .optional()
}

pub(crate) fn required(conn: &Connection) -> AppResult<bool> {
    pending(conn)
        .map(|value| value.is_some())
        .map_err(|_| "无法读取管理员初始化状态。".into())
}

fn remove_code(dir: &Path) {
    // The committed DB state invalidates the file even if cleanup fails.
    if let Err(error) = fs::remove_file(dir.join(CODE_FILE)) {
        if error.kind() != io::ErrorKind::NotFound {
            eprintln!("请手动清理已失效的管理员设置码文件。");
        }
    }
}

pub fn initialize(path: &Path, direct: Option<OsString>, file: Option<OsString>) -> AppResult<()> {
    let dir = path.parent().ok_or("管理员数据目录无效。")?;
    let password = configured_password(dir, direct, file)?;
    let mut conn = db::open_db(path)?;
    // Reserve before seeding. A crash during schema initialization must not
    // make a new installation indistinguishable from a legacy locked account.
    {
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let (empty, settings): (bool, bool) = tx
            .query_row(
                "SELECT COUNT(*)=0, COUNT(CASE WHEN name='app_settings' THEN 1 END)>0
                 FROM sqlite_master WHERE type='table'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        if settings && db::get_setting_str(&tx, "desktop_setup_step")?.is_some() {
            return Err("该目录由桌面端管理，请为 Web 管理员选择独立的数据目录。".into());
        }
        if empty && password.is_none() {
            db::ensure_settings_table(&tx)?;
            db::set_setting_str(&tx, PENDING, "reserved")?;
        }
        tx.commit().map_err(|e| e.to_string())?;
    }
    db::init_db_with_admin_password(path, password.as_deref())?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if required(&tx)? {
        let hash = rotate(dir)?;
        db::set_setting_str(&tx, PENDING, &hash)?;
    } else if tx
        .execute("DELETE FROM app_settings WHERE key=?1", [PENDING])
        .map_err(|e| e.to_string())?
        == 1
    {
        remove_code(dir);
    }
    tx.commit().map_err(|e| e.to_string())
}

#[derive(Debug, PartialEq)]
pub(crate) enum ClaimError {
    AlreadySet,
    InvalidCode,
    WeakPassword,
    Unavailable,
}

fn verify_code(conn: &Connection, expected: &str) -> Result<(), ClaimError> {
    match pending(conn).map_err(|_| ClaimError::Unavailable)? {
        None => Err(ClaimError::AlreadySet),
        Some(hash) if hash == expected => Ok(()),
        Some(_) => Err(ClaimError::InvalidCode),
    }
}

pub(crate) fn claim(path: &Path, code: &str, password: &str) -> Result<(), ClaimError> {
    use ClaimError::*;
    let mut conn = db::open_db(path).map_err(|_| Unavailable)?;
    let expected = digest(code);
    // Reject bad codes before password hashing. Recheck under the writer lock
    // because a concurrent request or restart can invalidate this code.
    verify_code(&conn, &expected)?;
    auth::validate_bootstrap_password(password).map_err(|_| WeakPassword)?;
    let hash = auth::hash_password(password).map_err(|_| Unavailable)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Unavailable)?;
    verify_code(&tx, &expected)?;
    let changed = tx
        .execute(
            "UPDATE users SET password_hash=?1 WHERE id='seed-user-root'
             AND username='root' AND is_admin=1 AND password_hash=?2",
            params![hash, auth::LOCKED_PASSWORD],
        )
        .map_err(|_| Unavailable)?;
    if changed != 1 {
        return Err(AlreadySet);
    }
    tx.execute("DELETE FROM app_settings WHERE key=?1", [PENDING])
        .map_err(|_| Unavailable)?;
    tx.commit().map_err(|_| Unavailable)?;
    if let Some(dir) = path.parent() {
        remove_code(dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
