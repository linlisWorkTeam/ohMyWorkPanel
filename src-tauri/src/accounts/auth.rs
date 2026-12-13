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

#[derive(Debug, Serialize, Deserialize)]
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
    let claims = Claims {
        sub: user_id.to_string(),
        username: username.to_string(),
        exp,
    };
    encode(
        &Header::default(),
        &claims,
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
