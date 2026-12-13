use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::Utc;
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use rand_core::{OsRng, RngCore};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

pub(super) const LOCKED_PASSWORD: &str = "!";
const JWT_KEY_SETTING: &str = "web_jwt_signing_key";
static JWT_KEY: OnceLock<[u8; 32]> = OnceLock::new();

pub(crate) fn validate_bootstrap_password(password: &str) -> Result<(), String> {
    if password.len() < 16 || password.trim().is_empty() {
        return Err("管理员引导密码至少需要 16 字节且不能全为空白。".into());
    }
    Ok(())
}

pub(crate) fn ensure_seed_admin(conn: &Connection, password: Option<&str>) -> Result<(), String> {
    if account_deleted(conn, "seed-user-root")? {
        return Ok(());
    }
    let existing: Option<(String, bool)> = conn
        .query_row(
            "SELECT password_hash, is_admin FROM users WHERE username='root'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;

    if let Some((hash, admin)) = &existing {
        if !admin || (hash != LOCKED_PASSWORD && !verify_password("root", hash)?) {
            return Ok(());
        }
        if hash == LOCKED_PASSWORD && password.is_none() {
            return Ok(());
        }
    }

    let new_hash = match password {
        Some(password) => {
            validate_bootstrap_password(password)?;
            hash_password(password)?
        }
        None => LOCKED_PASSWORD.to_string(),
    };

    if let Some((old_hash, _)) = existing {
        // A concurrent startup or operator rotation must win over a stale read.
        conn.execute(
            "UPDATE users SET password_hash=?1 WHERE username='root' AND is_admin=1 AND password_hash=?2",
            params![new_hash, old_hash],
        )
    } else {
        // A desktop administrator can rename the original seed identity.
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin)
             VALUES('seed-user-root','root',?1,?2,1) ON CONFLICT(username) DO NOTHING ON CONFLICT(id) DO NOTHING",
            params![new_hash, crate::db::now()],
        )
    }
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn initialize_web_signing_key(conn: &Connection) -> Result<(), String> {
    let key = web_signing_key(conn)?;
    JWT_KEY
        .set(key)
        .map_err(|_| "Web 签名密钥已经初始化。".into())
}

fn web_signing_key(conn: &Connection) -> Result<[u8; 32], String> {
    let mut key = [0_u8; 32];
    OsRng.try_fill_bytes(&mut key).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR IGNORE INTO app_settings(key,value) VALUES(?1,?2)",
        params![JWT_KEY_SETTING, STANDARD.encode(key)],
    )
    .map_err(|e| e.to_string())?;
    crate::db::get_setting_str(conn, JWT_KEY_SETTING)?
        .and_then(|stored| STANDARD.decode(stored).ok())
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| "Web 签名密钥格式无效。".into())
}

fn jwt_key() -> Result<&'static [u8; 32], String> {
    JWT_KEY.get().ok_or_else(|| "Web 签名密钥未初始化。".into())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String, // user_id
    pub username: String,
    pub exp: usize,
}

pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| format!("password hash failed: {e}"))
}

pub fn verify_password(password: &str, hash: &str) -> Result<bool, String> {
    if hash == LOCKED_PASSWORD {
        return Ok(false);
    }
    let parsed_hash = PasswordHash::new(hash).map_err(|e| format!("invalid hash: {e}"))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok())
}

pub fn create_jwt(user_id: &str, username: &str) -> Result<String, String> {
    let exp = Utc::now().timestamp() as usize + 86400 * 7;
    sign_at(user_id, username, exp)
}

fn sign_at(user_id: &str, username: &str, exp: usize) -> Result<String, String> {
    let claims = Claims {
        sub: user_id.to_string(),
        username: username.to_string(),
        exp,
    };
    #[derive(Serialize)]
    struct SignedClaims {
        #[serde(flatten)]
        claims: Claims,
        jti: uuid::Uuid,
    }
    let issued = SignedClaims {
        claims,
        jti: uuid::Uuid::new_v4(),
    };
    encode(
        &Header::default(),
        &issued,
        &EncodingKey::from_secret(jwt_key()?),
    )
    .map_err(|e| format!("jwt sign failed: {e}"))
}

pub fn validate_jwt(token: &str) -> Result<Claims, String> {
    let token_data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(jwt_key()?),
        &Validation::default(),
    )
    .map_err(|e| format!("jwt validate failed: {e}"))?;
    Ok(token_data.claims)
}

fn status_key(user_id: &str) -> String {
    format!("web_account_status:{user_id}")
}

pub(crate) fn account_deleted(conn: &Connection, user_id: &str) -> Result<bool, String> {
    Ok(crate::db::get_setting_str(conn, &status_key(user_id))?.as_deref() == Some("deleted"))
}

pub(crate) fn account_blocked(conn: &Connection, user_id: &str) -> Result<bool, String> {
    Ok(matches!(
        crate::db::get_setting_str(conn, &status_key(user_id))?.as_deref(),
        Some("disabled" | "deleted")
    ))
}

// A locked seed identity is not a recovery administrator. Validate the
// stored credential format without running Argon2 under the writer lock.
pub(crate) fn has_other_admin(conn: &Connection, target: &str) -> Result<bool, String> {
    let mut query = conn
        .prepare(
            "SELECT password_hash FROM users WHERE id<>?1 AND is_admin=1
         AND NOT EXISTS(SELECT 1 FROM app_settings
           WHERE key='web_account_status:'||users.id AND value IN ('disabled','deleted'))",
        )
        .map_err(|e| e.to_string())?;
    let hashes = query
        .query_map([target], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    for stored in hashes {
        let stored = stored.map_err(|e| e.to_string())?;
        if let Ok(hash) = PasswordHash::new(&stored) {
            if matches!(hash.algorithm.as_str(), "argon2id" | "argon2i" | "argon2d")
                && hash.hash.is_some()
                && hash.salt.is_some()
                && argon2::Params::try_from(&hash).is_ok()
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

// Keep the unique username and id reserved for historical ownership.
pub(crate) fn retire_account(tx: &rusqlite::Transaction<'_>, user_id: &str) -> Result<(), String> {
    crate::operations::notifications::forget(tx, user_id)?;
    crate::db::set_setting_str(tx, &status_key(user_id), "deleted")?;
    let updated = tx
        .execute(
            "UPDATE users SET is_admin=0,password_hash=?1 WHERE id=?2",
            params![LOCKED_PASSWORD, user_id],
        )
        .map_err(|e| e.to_string())?;
    if updated != 1 || !account_deleted(tx, user_id)? {
        return Err("无法永久停用账号。".into());
    }
    Ok(())
}

pub(crate) fn account_disabled(conn: &Connection, user_id: &str) -> Result<bool, String> {
    Ok(crate::db::get_setting_str(conn, &status_key(user_id))?.as_deref() == Some("disabled"))
}

pub(crate) fn set_disabled(
    tx: &rusqlite::Transaction<'_>,
    user_id: &str,
    disabled: bool,
) -> Result<(), String> {
    if account_deleted(tx, user_id)? {
        return Err("该账号已删除。".into());
    }
    let key = status_key(user_id);
    if disabled {
        crate::db::set_setting_str(tx, &key, "disabled")?;
    } else {
        tx.execute("DELETE FROM app_settings WHERE key=?1", [key])
            .map_err(|e| e.to_string())?;
    }
    if account_disabled(tx, user_id)? != disabled {
        return Err("无法保存账号状态。".into());
    }
    Ok(())
}

fn session_key(user_id: &str) -> String {
    format!("web_session_sha256:{user_id}")
}

pub(crate) fn revoke_session(tx: &rusqlite::Transaction<'_>, user_id: &str) -> Result<(), String> {
    let key = session_key(user_id);
    tx.execute("DELETE FROM app_settings WHERE key=?1", [&key])
        .map_err(|e| e.to_string())?;
    if crate::db::get_setting_str(tx, &key)?.is_some() {
        return Err("无法撤销登录会话。".into());
    }
    Ok(())
}

fn fingerprint(token: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

// Invitation acceptance and login both publish the session in their existing
// writer transaction. A silently ignored write must not count as a login.
pub(super) fn store_session(
    tx: &rusqlite::Transaction<'_>,
    user_id: &str,
    token: &str,
) -> Result<(), String> {
    let rows = tx
        .execute(
            "INSERT INTO app_settings(key,value) VALUES(?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![session_key(user_id), fingerprint(token)],
        )
        .map_err(|e| e.to_string())?;
    if rows != 1 {
        return Err("无法保存登录会话。".into());
    }
    Ok(())
}

// Argon2 runs before taking the write lock. Recheck the exact identity and
// verified hash here so a concurrent password change cannot issue a session.
pub(crate) fn finish_login(
    conn: &mut Connection,
    user_id: &str,
    username: &str,
    verified_hash: &str,
) -> Result<Option<(String, bool)>, String> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if account_blocked(&tx, user_id)? {
        return Ok(None);
    }
    let role: Option<bool> = tx
        .query_row(
            "SELECT is_admin FROM users WHERE id=?1 AND username=?2 AND password_hash=?3",
            params![user_id, username, verified_hash],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(is_admin) = role else {
        return Ok(None);
    };
    let token = create_jwt(user_id, username)?;
    store_session(&tx, user_id, &token)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(Some((token, is_admin)))
}

// Hold only the signed claims and a digest on long-lived sockets.
pub(crate) struct WebSession {
    pub claims: Claims,
    pub(super) digest: String,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum SessionError {
    Invalid,
    Unavailable,
}
impl WebSession {
    pub(crate) fn session_binding(&self) -> &str {
        &self.digest
    }

    pub(crate) fn authenticate(conn: &Connection, token: &str) -> Result<Self, SessionError> {
        let session = Self {
            claims: validate_jwt(token).map_err(|_| SessionError::Invalid)?,
            digest: fingerprint(token),
        };
        session.check(conn)?;
        Ok(session)
    }

    pub(crate) fn check(&self, conn: &Connection) -> Result<(), SessionError> {
        if Utc::now().timestamp() as usize >= self.claims.exp {
            return Err(SessionError::Invalid);
        }
        let current: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM app_settings a JOIN users u ON u.id=?1
               WHERE a.key=?2 AND a.value=?3
                 AND NOT EXISTS(SELECT 1 FROM app_settings WHERE key=?4 AND value IN ('disabled','deleted')))",
                params![
                    self.claims.sub,
                    session_key(&self.claims.sub),
                    self.digest,
                    status_key(&self.claims.sub)
                ],
                |row| row.get(0),
            )
            .map_err(|_| SessionError::Unavailable)?;
        if current {
            Ok(())
        } else {
            Err(SessionError::Invalid)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_roundtrip() {
        let hash = hash_password("root").unwrap();
        assert!(verify_password("root", &hash).unwrap());
        assert!(!verify_password("wrong", &hash).unwrap());
    }

    #[test]
    fn rotated_admin_password_survives_restart() {
        let file = tempfile::NamedTempFile::new().unwrap();
        crate::db::init_db_with_admin_password(file.path(), Some("test bootstrap password"))
            .unwrap();
        let conn = crate::db::open_db(file.path()).unwrap();
        let rotated = hash_password("test rotated password").unwrap();
        conn.execute(
            "UPDATE users SET password_hash=?1 WHERE username='root'",
            [&rotated],
        )
        .unwrap();
        crate::db::init_db_with_admin_password(file.path(), Some("test bootstrap password"))
            .unwrap();
        assert_eq!(admin_hash(&conn), rotated);
    }

    #[test]
    fn fresh_and_legacy_default_accounts_are_locked_until_bootstrapped() {
        let file = tempfile::NamedTempFile::new().unwrap();
        crate::db::init_db(file.path()).unwrap();
        let conn = crate::db::open_db(file.path()).unwrap();
        assert_eq!(admin_hash(&conn), LOCKED_PASSWORD);
        conn.execute(
            "UPDATE users SET password_hash=?1 WHERE username='root'",
            [hash_password("root").unwrap()],
        )
        .unwrap();
        crate::db::init_db(file.path()).unwrap();
        assert!(!verify_password("root", &admin_hash(&conn)).unwrap());
        crate::db::init_db_with_admin_password(file.path(), Some("test bootstrap password"))
            .unwrap();
        assert!(verify_password("test bootstrap password", &admin_hash(&conn)).unwrap());
    }

    #[test]
    fn pre_role_database_upgrades_and_respects_later_demotion() {
        for bootstrap in [None, Some("legacy bootstrap passphrase")] {
            let file = tempfile::NamedTempFile::new().unwrap();
            let conn = crate::db::open_db(file.path()).unwrap();
            conn.execute_batch(
                "CREATE TABLE users(id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE,
                 password_hash TEXT NOT NULL, created_at INTEGER NOT NULL);",
            )
            .unwrap();
            let legacy = hash_password("root").unwrap();
            conn.execute(
                "INSERT INTO users VALUES('seed-user-root','root',?1,1),('ordinary','ordinary',?1,1)",
                [&legacy],
            ).unwrap();
            crate::db::init_db_with_admin_password(file.path(), bootstrap).unwrap();
            assert!(crate::db::is_admin_user(&conn, "seed-user-root").unwrap());
            assert!(!crate::db::is_admin_user(&conn, "ordinary").unwrap());
            let hash = admin_hash(&conn);
            assert!(!verify_password("root", &hash).unwrap());
            if let Some(password) = bootstrap {
                assert!(verify_password(password, &hash).unwrap());
            } else {
                assert_eq!(hash, LOCKED_PASSWORD);
            }

            conn.execute("UPDATE users SET is_admin=0 WHERE id='seed-user-root'", [])
                .unwrap();
            crate::db::init_db_with_admin_password(
                file.path(),
                Some("another bootstrap passphrase"),
            )
            .unwrap();
            assert!(!crate::db::is_admin_user(&conn, "seed-user-root").unwrap());
            assert_eq!(admin_hash(&conn), hash);
        }
    }

    fn admin_hash(conn: &Connection) -> String {
        conn.query_row(
            "SELECT password_hash FROM users WHERE username='root'",
            [],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn web_session_signatures_are_distinct_even_with_identical_expiry() {
        let _ = JWT_KEY.get_or_init(|| {
            let mut key = [0u8; 32];
            OsRng.fill_bytes(&mut key);
            key
        });
        let exp = Utc::now().timestamp() as usize + 60;
        let first = sign_at("uid-1", "name", exp).unwrap();
        let second = sign_at("uid-1", "name", exp).unwrap();
        assert!(first != second);
        assert_eq!(validate_jwt(&second).unwrap().exp, exp);
    }

    #[test]
    fn jwt_roundtrip() {
        let file = tempfile::NamedTempFile::new().unwrap();
        crate::db::init_db(file.path()).unwrap();
        let conn = crate::db::open_db(file.path()).unwrap();
        let key = web_signing_key(&conn).unwrap();
        assert_eq!(key, web_signing_key(&conn).unwrap());
        let _ = JWT_KEY.set(key);
        let token = create_jwt("uid-1", "root").unwrap();
        let claims = validate_jwt(&token).unwrap();
        assert_eq!(claims.sub, "uid-1");
        assert_eq!(claims.username, "root");
    }
}
