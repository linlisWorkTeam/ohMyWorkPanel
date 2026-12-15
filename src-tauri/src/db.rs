use crate::models::{
    Experience, Feature, FeatureTask, Group, GroupState, JoinableUser, Member, Message,
    RoadmapItem, RuntimeSettings, TaskRun,
};
use chrono::Utc;
use rand_core::{OsRng, RngCore};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;
use std::sync::OnceLock;
use uuid::Uuid;

pub type AppResult<T> = Result<T, String>;

pub fn now() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn id() -> String {
    Uuid::new_v4().to_string()
}

pub fn open_db(path: &Path) -> AppResult<Connection> {
    let _ = KEY_FILE.set(path.with_extension("key"));
    let connection = Connection::open(path).map_err(|e| e.to_string())?;
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;",
        )
        .map_err(|e| e.to_string())?;
    Ok(connection)
}

/// 本机密钥文件：DB 同目录、<db 文件名>.key（首次启动生成 32 随机字节）。
static KEY_FILE: OnceLock<std::path::PathBuf> = OnceLock::new();
/// 进程内只计算/加载一次：避免并行测试或并发路径间互相覆写 key 文件。
static MACHINE_KEY: OnceLock<[u8; 32]> = OnceLock::new();

fn machine_key() -> [u8; 32] {
    *MACHINE_KEY.get_or_init(|| {
        let path = KEY_FILE
            .get()
            .cloned()
            .unwrap_or_else(|| std::env::temp_dir().join("ohmyworkpanel.key"));
        if let Ok(data) = std::fs::read(&path) {
            if data.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&data);
                return key;
            }
        }
        let mut key = [0u8; 32];
        OsRng.fill_bytes(&mut key);
        let _ = std::fs::write(&path, key);
        key
    })
}

/// 加密落库（AES-256-GCM）：`v1:<nonce_b64>:<ct_b64>`；空串原样返回。
pub fn encrypt_secret(plain: &str) -> AppResult<String> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    encrypt_with_key(plain, &machine_key())
}

// Deletion must not discard the only copy of project knowledge if the
// database key could not be persisted. Read the key from this database's
// directory, never from an unrelated temporary or previously opened store.
pub(crate) fn encrypt_retained_knowledge(conn: &Connection, plain: &str) -> AppResult<String> {
    encrypt_with_key(plain, &retained_key(conn, true)?)
}

pub(crate) fn decrypt_retained_knowledge(conn: &Connection, encoded: &str) -> AppResult<String> {
    if !encoded.starts_with("v1:") {
        return Err("无法识别本地记忆密文。".into());
    }
    decrypt_with_key(encoded, &retained_key(conn, false)?)
}

fn retained_key(conn: &Connection, create: bool) -> AppResult<[u8; 32]> {
    let file = conn
        .path()
        .filter(|p| !p.is_empty())
        .ok_or("缺少知识存储路径。")?;
    let path = Path::new(file).with_extension("key");
    let primary = KEY_FILE.get().is_some_and(|p| *p == path);
    let invalid = "无法验证项目知识的本地密钥。";
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() == 32 => {}
        Err(e) if create && e.kind() == std::io::ErrorKind::NotFound => {
            if primary {
                let _ = machine_key();
            } else {
                use std::io::Write;
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let mut key = [0; 32];
                OsRng.fill_bytes(&mut key);
                let mut f = options.open(&path).map_err(|_| invalid)?;
                f.write_all(&key)
                    .and_then(|_| f.sync_all())
                    .map_err(|_| invalid)?;
            }
        }
        _ => return Err(invalid.into()),
    }
    let key: [u8; 32] = std::fs::read(path)
        .map_err(|_| invalid)?
        .try_into()
        .map_err(|_| invalid)?;
    if primary && key != machine_key() {
        return Err(invalid.into());
    }
    Ok(key)
}

fn encrypt_with_key(plain: &str, key: &[u8; 32]) -> AppResult<String> {
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
    use base64::Engine;
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| e.to_string())?;
    let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut nonce_bytes);
    let ct = cipher
        .encrypt(&Nonce::from(nonce_bytes), plain.as_bytes())
        .map_err(|e| format!("secret encrypt failed: {e}"))?;
    let enc = base64::engine::general_purpose::STANDARD;
    Ok(format!("v1:{}:{}", enc.encode(nonce_bytes), enc.encode(ct)))
}

/// 解密读取；非 `v1:` 前缀的旧明文直通（存量兼容，本机密钥文件不变则始终可解）。
pub fn decrypt_secret(stored: &str) -> AppResult<String> {
    if !stored.starts_with("v1:") {
        return Ok(stored.to_string());
    }
    decrypt_with_key(stored, &machine_key())
}

fn decrypt_with_key(stored: &str, key: &[u8; 32]) -> AppResult<String> {
    use aes_gcm::aead::Aead;
    use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
    use base64::Engine;
    let mut parts = stored.splitn(3, ':');
    let _tag = parts.next();
    let nonce_b64 = parts.next().unwrap_or_default();
    let ct_b64 = parts.next().unwrap_or_default();
    let enc = base64::engine::general_purpose::STANDARD;
    let nonce_bytes = enc
        .decode(nonce_b64)
        .map_err(|e| format!("nonce decode: {e}"))?;
    let nonce: [u8; 12] = nonce_bytes
        .try_into()
        .map_err(|_| "nonce 长度非法".to_string())?;
    let ct = enc.decode(ct_b64).map_err(|e| format!("ct decode: {e}"))?;
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| e.to_string())?;
    let pt = cipher
        .decrypt(&Nonce::from(nonce), ct.as_ref())
        .map_err(|e| format!("secret decrypt failed（key 文件被换？）: {e}"))?;
    String::from_utf8(pt).map_err(|e| e.to_string())
}

pub fn get_task_run_provider_dispatch_id(
    connection: &Connection,
    run_id: &str,
) -> AppResult<Option<String>> {
    connection
        .query_row(
            "SELECT provider_dispatch_id FROM task_runs WHERE id=?1",
            params![run_id],
            |row| row.get(0),
        )
        .optional()
        .map(|value| value.flatten())
        .map_err(|e| e.to_string())
}

pub(crate) fn ensure_settings_table(connection: &Connection) -> AppResult<()> {
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )
        .map_err(|e| e.to_string())
}

pub fn init_db(path: &Path) -> AppResult<()> {
    init_db_with_admin_password(path, None)
}

pub fn init_db_with_admin_password(path: &Path, admin_password: Option<&str>) -> AppResult<()> {
    let connection = open_db(path)?;
    ensure_settings_table(&connection)?;
    // Initialize logs table
    crate::logger::init_logs_table(&connection)?;
    connection
        .execute_batch(
            "
        CREATE TABLE IF NOT EXISTS groups (
          id TEXT PRIMARY KEY, name TEXT NOT NULL, workspace_path TEXT NOT NULL,
          owner_member_id TEXT NOT NULL, admin_member_id TEXT, created_at INTEGER NOT NULL,
          announcement TEXT NOT NULL DEFAULT '',
          announcement_updated_at INTEGER
        );
        CREATE TABLE IF NOT EXISTS members (
          id TEXT PRIMARY KEY, group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
          kind TEXT NOT NULL CHECK(kind IN ('user','agent','chatbot')), display_name TEXT NOT NULL,
          avatar_color TEXT NOT NULL, role_description TEXT NOT NULL, is_active INTEGER NOT NULL DEFAULT 1,
          created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS agent_profiles (
          member_id TEXT PRIMARY KEY REFERENCES members(id) ON DELETE CASCADE,
          adapter TEXT NOT NULL, executable_path TEXT, runtime_status TEXT NOT NULL DEFAULT 'unknown', updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS messages (
          id TEXT PRIMARY KEY, group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
          sender_member_id TEXT NOT NULL REFERENCES members(id), parent_run_id TEXT,
          content TEXT NOT NULL, status TEXT NOT NULL, created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS mentions (
          message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
          member_id TEXT NOT NULL REFERENCES members(id), PRIMARY KEY(message_id, member_id)
        );
        CREATE TABLE IF NOT EXISTS task_runs (
          id TEXT PRIMARY KEY, group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
          root_message_id TEXT NOT NULL REFERENCES messages(id), agent_member_id TEXT NOT NULL REFERENCES members(id),
          parent_run_id TEXT, depth INTEGER NOT NULL DEFAULT 0, status TEXT NOT NULL,
          output_message_id TEXT, error_message TEXT, review_status TEXT,
          reviewer_member_id TEXT, created_at INTEGER NOT NULL,
          started_at INTEGER, completed_at INTEGER
        );
        CREATE TABLE IF NOT EXISTS run_events (
          id TEXT PRIMARY KEY, run_id TEXT NOT NULL REFERENCES task_runs(id) ON DELETE CASCADE,
          kind TEXT NOT NULL, payload TEXT NOT NULL, created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS users (
          id TEXT PRIMARY KEY, username TEXT NOT NULL UNIQUE,
          password_hash TEXT NOT NULL, created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS message_attachments (
          id TEXT PRIMARY KEY, message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
          file_name TEXT NOT NULL, mime_type TEXT NOT NULL, file_data BLOB NOT NULL,
          file_size INTEGER NOT NULL, created_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS message_feedback (
          message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
          member_id TEXT NOT NULL REFERENCES members(id) ON DELETE CASCADE,
          vote TEXT NOT NULL CHECK(vote IN ('up','down')),
          created_at INTEGER NOT NULL,
          PRIMARY KEY(message_id, member_id)
        );
        CREATE INDEX IF NOT EXISTS idx_messages_group_created ON messages(group_id, created_at);
        CREATE INDEX IF NOT EXISTS idx_runs_group_status ON task_runs(group_id, status, created_at);
 
         CREATE TABLE IF NOT EXISTS roadmap_items (
           id TEXT PRIMARY KEY, group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
           title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
           status TEXT NOT NULL DEFAULT 'backlog', priority TEXT NOT NULL DEFAULT 'medium',
           target_date TEXT, sort_order INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS features (
           id TEXT PRIMARY KEY, group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
           title TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
           status TEXT NOT NULL DEFAULT 'backlog', priority TEXT NOT NULL DEFAULT 'medium',
           area TEXT NOT NULL DEFAULT '',
           assignee_member_id TEXT REFERENCES members(id),
           target_roadmap_item_id TEXT REFERENCES roadmap_items(id) ON DELETE SET NULL,
           sort_order INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS feature_tasks (
           id TEXT PRIMARY KEY, feature_id TEXT NOT NULL REFERENCES features(id) ON DELETE CASCADE,
           title TEXT NOT NULL, done INTEGER NOT NULL DEFAULT 0,
           sort_order INTEGER NOT NULL DEFAULT 0, created_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_roadmap_items_group ON roadmap_items(group_id, sort_order);
         CREATE INDEX IF NOT EXISTS idx_features_group ON features(group_id, status, sort_order);
         CREATE INDEX IF NOT EXISTS idx_feature_tasks_feature ON feature_tasks(feature_id, sort_order);

         CREATE TABLE IF NOT EXISTS experiences (
           id TEXT PRIMARY KEY, group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
           source_member_id TEXT NOT NULL, title TEXT NOT NULL, content TEXT NOT NULL,
           tags TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_exp_group ON experiences(group_id);
         CREATE INDEX IF NOT EXISTS idx_exp_tags ON experiences(tags);
        ",
        )
        .map_err(|e| e.to_string())?;
    // 版本化 schema 迁移（PRAGMA user_version）：吸收历史遗留的逐列 ALTER 补丁。
    crate::db_migrations::migrate(&connection)?;
    let _ = connection.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS group_invites (
          token TEXT PRIMARY KEY,
          group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
          member_id TEXT NOT NULL REFERENCES members(id) ON DELETE CASCADE,
          created_by_user_id TEXT,
          expires_at INTEGER NOT NULL,
          consumed_at INTEGER,
          created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_group_invites_member ON group_invites(member_id);
        "#,
    );
    let _ = crate::extensions::ensure_extensions_table(&connection);
    crate::workflow::ensure_workflow_tables(&connection)?;
    let _ = connection.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS roadmap_orchestrations (
          id TEXT PRIMARY KEY,
          group_id TEXT NOT NULL,
          roadmap_item_id TEXT NOT NULL,
          status TEXT NOT NULL,
          cursor_feature_id TEXT,
          cursor_task_id TEXT,
          current_run_id TEXT,
          error_message TEXT,
          created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_orch_group ON roadmap_orchestrations(group_id, updated_at);
        CREATE INDEX IF NOT EXISTS idx_orch_item_status ON roadmap_orchestrations(roadmap_item_id, status);
        CREATE TABLE IF NOT EXISTS chat_context_summaries (
          group_id TEXT PRIMARY KEY REFERENCES groups(id) ON DELETE CASCADE,
          summary_text TEXT NOT NULL,
          through_created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS group_read_cursors (
          user_id TEXT NOT NULL,
          group_id TEXT NOT NULL REFERENCES groups(id) ON DELETE CASCADE,
          last_read_at INTEGER NOT NULL,
          PRIMARY KEY (user_id, group_id)
        );
        "#,
    );
    for (key, value) in [
        ("max_concurrent_runs", "3"),
        ("run_timeout_seconds", "86400"),
        ("context_message_limit", "40"),
        ("chat_context_message_limit", "12"),
        ("max_delegation_depth", "2"),
        ("heartbeat_auto", "1"),
        ("heartbeat_focus_seconds", "1"),
        ("heartbeat_background_seconds", "5"),
    ] {
        connection
            .execute(
                "INSERT OR IGNORE INTO app_settings(key, value) VALUES (?1, ?2)",
                params![key, value],
            )
            .map_err(|e| e.to_string())?;
    }
    // Default preset roles (always refresh known-good defaults for ohMyWorkPanel)
    let default_roles = serde_json::json!([
        {"name":"Codex","adapter":"codex","roleDescription":"项目开发主力（Codex CLI）","avatarColor":"#2b6cb0"},
        {"name":"Claude Code","adapter":"claude-code","roleDescription":"项目实现与代码审查（Claude Code CLI）","avatarColor":"#d69e2e"},
        {"name":"OpenCode","adapter":"opencode","roleDescription":"项目实现与验证（OpenCode CLI）","avatarColor":"#7c3aed"},
        {"name":"Cursor Agent","adapter":"cursor","roleDescription":"Cursor CLI（agent / cursor-agent）","avatarColor":"#38a169"},
        {"name":"DeepSeek Harness","adapter":"dsh","roleDescription":"项目开发（DeepSeek Harness）","avatarColor":"#6d28d9"}
    ]);
    connection
        .execute(
            "INSERT INTO app_settings(key, value) VALUES('preset_roles', ?1)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![default_roles.to_string()],
        )
        .map_err(|e| e.to_string())?;
    crate::groups::queue_lifecycle::recover(&connection)?;
    let _ = crate::release_drain::clear_on_startup(&connection);
    crate::auth::ensure_seed_admin(&connection, admin_password)?;
    ensure_default_seed(&connection)?;
    crate::workflow::versions::backfill(&connection)?;
    Ok(())
}

/// Default ohMyWorkPanel group with Codex / OpenClaw / Cursor Agent.
pub fn ensure_default_seed(connection: &Connection) -> AppResult<()> {
    const GROUP_ID: &str = "seed-group-ohmyworkpanel";
    const OWNER_MEMBER_ID: &str = "seed-member-owner-root";
    const CODEX_MEMBER_ID: &str = "seed-member-codex";
    const OPENCLAW_MEMBER_ID: &str = "seed-member-openclaw";
    const CURSOR_MEMBER_ID: &str = "seed-member-cursor";
    const WORKSPACE: &str = "/AI/ohMyWorkPanel";

    let created_at = now();

    let group_exists: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM groups WHERE id=?1",
            params![GROUP_ID],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if let Some(access) = crate::groups::guide::access(connection)? {
        if access == crate::groups::guide::Access::Chat {
            // Older desktop guides stored the default bot in the admin field.
            connection.execute(
                "UPDATE groups SET admin_member_id=NULL WHERE id=?1 AND admin_member_id IS NOT NULL",
                [GROUP_ID],
            ).map_err(|e| e.to_string())?;
        }
        // Never restore the development harness in an initialized tutorial group.
        return Ok(());
    }
    if group_exists > 0 {
        let _ = connection.execute(
            "UPDATE groups SET is_system=1 WHERE id=?1",
            params![GROUP_ID],
        );
        ensure_ohmyworkpanel_super_harness(connection, GROUP_ID)?;
        return Ok(());
    }

    connection
        .execute(
            "INSERT INTO groups(id, name, workspace_path, owner_member_id, admin_member_id, created_at, is_system)
             VALUES(?1, 'ohMyWorkPanel', ?2, ?3, ?4, ?5, 1)",
            params![GROUP_ID, WORKSPACE, OWNER_MEMBER_ID, CODEX_MEMBER_ID, created_at],
        )
        .map_err(|e| e.to_string())?;

    connection
        .execute(
            "INSERT INTO members(id, group_id, kind, display_name, avatar_color, role_description, is_active, created_at)
             VALUES(?1, ?2, 'user', 'root', '#5167f6', '管理员', 1, ?3)",
            params![OWNER_MEMBER_ID, GROUP_ID, created_at],
        )
        .map_err(|e| e.to_string())?;

    let agents = [
        (
            CODEX_MEMBER_ID,
            "Codex",
            "codex",
            "#2b6cb0",
            "项目开发主力（Codex CLI）",
        ),
        (
            OPENCLAW_MEMBER_ID,
            "OpenClaw",
            "openclaw",
            "#d69e2e",
            "产品设计、拉通对齐与运维",
        ),
        (
            CURSOR_MEMBER_ID,
            "Cursor Agent",
            "cursor",
            "#38a169",
            "Cursor CLI（agent / cursor-agent）",
        ),
    ];
    for (member_id, name, adapter, color, desc) in agents {
        connection
            .execute(
                "INSERT INTO members(id, group_id, kind, display_name, avatar_color, role_description, is_active, created_at)
                 VALUES(?1, ?2, 'agent', ?3, ?4, ?5, 1, ?6)",
                params![member_id, GROUP_ID, name, color, desc, created_at],
            )
            .map_err(|e| e.to_string())?;
        connection
            .execute(
                "INSERT INTO agent_profiles(member_id, adapter, executable_path, runtime_status, updated_at)
                 VALUES(?1, ?2, NULL, 'unknown', ?3)",
                params![member_id, adapter, created_at],
            )
            .map_err(|e| e.to_string())?;
    }

    // ohMyWorkPanel 组(种子/系统群)唯一完整自举执行者：linlis-super-harness（不可修改）
    ensure_ohmyworkpanel_super_harness(connection, GROUP_ID)?;

    Ok(())
}

/// Platform-locked ohMyWorkPanel self-bootstrap agent (`linlis-super-harness`).
/// Lives in the ohMyWorkPanel seed/system group (`is_system=1`) and is the ONLY executor
/// holding full self-bootstrap (面板自举/自改) write capability. system_locked=1 makes
/// it read-only in UI and rejects all mutations in backend commands.
fn ensure_ohmyworkpanel_super_harness(connection: &Connection, group_id: &str) -> AppResult<()> {
    const SUPER_HARNESS_MEMBER_ID: &str = "seed-member-linlis-super-harness";
    let created_at = now();
    connection
        .execute(
            "INSERT OR IGNORE INTO members(id, group_id, kind, display_name, avatar_color, role_description, is_active, created_at)
             VALUES(?1, ?2, 'agent', 'linlis-super-harness', '#7c3aed', 'ohMyWorkPanel 自举引导器（不可修改；唯一拥有面板自举/自改完整执行权）', 1, ?3)",
            params![SUPER_HARNESS_MEMBER_ID, group_id, created_at],
        )
        .map_err(|e| e.to_string())?;
    connection
        .execute(
            "INSERT INTO agent_profiles(member_id, adapter, executable_path, runtime_status, updated_at, system_locked)
             VALUES(?1, 'dsh', NULL, 'unknown', ?2, 1)
             ON CONFLICT(member_id) DO UPDATE SET adapter='dsh', system_locked=1, runtime_status='unknown'",
            params![SUPER_HARNESS_MEMBER_ID, created_at],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 普通项目群极简自举 Agent（bootstrap-dsh-<group>，system_locked=1，无面板写回权）。
/// chat 群不创建。幂等：重复调用 INSERT OR IGNORE / ON CONFLICT。
pub fn ensure_minimal_bootstrap_dsh(
    connection: &Connection,
    group_id: &str,
    group_kind: &str,
    roster_hidden: bool,
) -> AppResult<()> {
    if group_kind == "chat" {
        return Ok(());
    }
    let member_id = format!("bootstrap-dsh-{group_id}");
    let display = format!("bootstrap-dsh·{}", &group_id[..group_id.len().min(8)]);
    let ts = now();
    connection
        .execute(
            "INSERT OR IGNORE INTO members(id, group_id, kind, display_name, avatar_color, role_description, is_active, created_at, roster_hidden)
             VALUES(?1, ?2, 'agent', ?3, '#6d28d9', '极简 DSH 自举引导器（不可修改；仅组内 dsh 执行，无面板写回权）', 1, ?4, ?5)",
            params![&member_id, group_id, display, ts, roster_hidden],
        )
        .map_err(|e| e.to_string())?;
    connection
        .execute(
            "INSERT INTO agent_profiles(member_id, adapter, executable_path, runtime_status, updated_at, system_locked)
             VALUES(?1, 'dsh', NULL, 'unknown', ?2, 1)
             ON CONFLICT(member_id) DO UPDATE SET adapter='dsh', system_locked=1",
            params![&member_id, ts],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Reject mutations on platform-locked bootstrap agents (system_locked=1).
pub fn assert_member_mutable(connection: &Connection, member_id: &str) -> AppResult<()> {
    crate::groups::guide_access::require_member_mutable(connection, member_id)?;
    let locked: i64 = connection
        .query_row(
            "SELECT COALESCE(p.system_locked,0) FROM agent_profiles p WHERE p.member_id=?1",
            params![member_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if locked != 0 {
        return Err(
            "平台锁定的自举 Agent（bootstrap-dsh / linlis-super-harness）不可修改或移除。".into(),
        );
    }
    Ok(())
}

pub const GROUP_SELECT: &str = "SELECT id,name,workspace_path,owner_member_id,admin_member_id,created_at,COALESCE(announcement,''),announcement_updated_at,COALESCE(group_kind,'project'),COALESCE(archived,0),COALESCE(is_system,0) FROM groups";

pub fn group_from_row(row: &Row<'_>) -> rusqlite::Result<Group> {
    Ok(Group {
        id: row.get(0)?,
        name: row.get(1)?,
        workspace_path: row.get(2)?,
        owner_member_id: row.get(3)?,
        admin_member_id: row.get(4)?,
        created_at: row.get(5)?,
        announcement: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
        announcement_updated_at: row.get(7)?,
        group_kind: row
            .get::<_, Option<String>>(8)?
            .unwrap_or_else(|| "project".into()),
        archived: row.get::<_, i64>(9).unwrap_or(0) != 0,
        is_system: row.get::<_, i64>(10).unwrap_or(0) != 0,
        unread_count: 0,
    })
}

/// Reject deleting built-in system groups (guard for future delete APIs).
pub fn assert_group_deletable(connection: &Connection, group_id: &str) -> AppResult<()> {
    let is_system: i64 = connection
        .query_row(
            "SELECT COALESCE(is_system,0) FROM groups WHERE id=?1",
            params![group_id],
            |r| r.get(0),
        )
        .map_err(|_| format!("群不存在：{group_id}"))?;
    if is_system != 0 {
        return Err("系统种子群不可删除".into());
    }
    Ok(())
}

pub fn member_from_row(row: &Row<'_>) -> rusqlite::Result<Member> {
    let api_key: Option<String> = row.get(13)?;
    let kind: String = row.get(2)?;
    let is_active = row.get::<_, i64>(6)? != 0;
    let auth_user_id: Option<String> = row.get(17).ok().flatten();
    // Older adapter-only projections stop at auth_user_id. Only the roster
    // projection can distinguish a live invite from an expired placeholder.
    let invite_pending = kind == "user"
        && is_active
        && auth_user_id.is_none()
        && row.get::<_, bool>(20).unwrap_or(true);
    Ok(Member {
        id: row.get(0)?,
        group_id: row.get(1)?,
        kind,
        display_name: row.get(3)?,
        avatar_color: row.get(4)?,
        role_description: row.get(5)?,
        is_active,
        adapter: row.get(7)?,
        executable_path: row.get(8)?,
        runtime_status: row.get(9)?,
        tags: row.get(10)?,
        created_at: row.get(11)?,
        workspace_path: row.get(12)?,
        api_key_set: api_key.as_ref().map(|k| !k.is_empty()).unwrap_or(false),
        keep_alive: row.get::<_, i64>(14)? != 0,
        warm_status: row.get(15)?,
        model: row.get(16)?,
        auth_user_id,
        invite_pending,
        system_locked: row.get::<_, i64>(18).ok().unwrap_or(0) != 0,
        api_url: row.get(19).ok().flatten(),
    })
}

// Only the read projection carries the deletion marker. The original
// display name, sender id and group ownership remain available for history.
pub const MEMBER_SELECT: &str = "SELECT m.id,m.group_id,m.kind,
         CASE WHEN tombstone.key IS NULL THEN m.display_name ELSE m.display_name||'（已删除）' END,
         m.avatar_color,m.role_description,
         CASE WHEN tombstone.key IS NULL THEN m.is_active ELSE 0 END,
         CASE WHEN m.kind IN ('agent','chatbot') AND EXISTS(
             SELECT 1 FROM connecter_provider_profiles remote WHERE remote.member_id=m.id)
             THEN 'connecter-remote' ELSE p.adapter END,p.executable_path,
         CASE WHEN retiring.key IS NOT NULL THEN 'retiring' ELSE p.runtime_status END,COALESCE(m.tags,''),m.created_at,p.workspace_path,p.api_key,COALESCE(p.keep_alive,0),p.warm_status,p.model,m.auth_user_id,COALESCE(p.system_locked,0),p.api_url,
         CASE WHEN m.kind='user' AND m.auth_user_id IS NULL AND m.is_active=1 AND COALESCE(m.roster_hidden,0)=0
              THEN EXISTS(SELECT 1 FROM group_invites i WHERE i.member_id=m.id AND i.group_id=m.group_id
                          AND i.consumed_at IS NULL AND (i.expires_at=0 OR i.expires_at>unixepoch('subsec')*1000))
              ELSE 0 END
         FROM members m LEFT JOIN agent_profiles p ON p.member_id=m.id
         LEFT JOIN app_settings retiring ON m.kind IN ('agent','chatbot') AND retiring.key='member.retiring.'||m.id
         LEFT JOIN app_settings tombstone ON m.kind='user'
           AND tombstone.key='web_account_status:'||m.auth_user_id AND tombstone.value='deleted'";

pub fn message_from_row(row: &Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        id: row.get(0)?,
        group_id: row.get(1)?,
        sender_member_id: row.get(2)?,
        parent_run_id: row.get(3)?,
        content: row.get(4)?,
        status: row.get(5)?,
        created_at: row.get(6)?,
        has_thinking: false,
        has_artifact: false,
    })
}

/// Strip thinking/artifact bodies for chat list payloads; keep flags for lazy UI fetch.
pub fn project_message_for_client(mut message: Message) -> Message {
    let projected = crate::message_content::project_content_for_list(&message.content);
    message.content = projected.content;
    if message.parent_run_id.is_some()
        && message.status == "completed"
        && (message.content.contains("!handoff")
            || message.content.contains("!delivery")
            || message.content.contains("!git ")
            || message.content.contains("!version")
            || message.content.contains("!ask ")
            || message.content.contains("!roadmap ")
            || message.content.contains("!wave-")
            || message.content.contains("!precheck")
            || message.content.contains("!rework"))
    {
        let text = crate::message_content::extract_channel_text(&message.content, "final");
        let visible = crate::groups::handoff::visible_text(&text);
        if visible != text {
            message.content = if !visible.trim().is_empty() {
                visible
            } else if crate::groups::handoff::workflow_control(&text) {
                "已收到版本任务答复，请在版本页查看进度。".into()
            } else if text.contains("!rework") {
                "管理员已提交审查处理决定。".into()
            } else if text.contains("!delivery") || text.contains("!version") {
                "任务已完成。".to_string()
            } else {
                "已提交交接决定。".to_string()
            };
        }
    }
    message.has_thinking = projected.has_thinking;
    message.has_artifact = projected.has_artifact;
    message
}

// A stream may split a control into arbitrary fragments, even before
// the first word is recognizable. Ordinary work remains live.
pub(crate) fn holds_workflow_output(conn: &Connection, id: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND
             (kind='version_precheck' OR (kind='wave_step' AND
              CASE WHEN json_valid(payload) THEN json_extract(payload,'$.stage') END IN ('plan','check'))))",
        [id],|r|r.get(0)).map_err(|e|e.to_string())
}

// Cover both history and lazy channel requests. A partial reply has no
// trustworthy content until the run and its review have been resolved.
fn knowledge_projection(
    conn: &Connection,
    id: &str,
    text: &str,
    completed: bool,
) -> AppResult<Option<String>> {
    use crate::groups::knowledge;
    if !knowledge::marked(conn, id)? {
        return Ok(knowledge::control(text).then(|| "未授权的项目知识请求。".into()));
    }
    if !completed {
        return Ok(Some("项目知识请求尚未完成。".into()));
    }
    let (published, pending): (bool, bool) = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='knowledge_result'),
                t.status='awaiting_review' AND t.review_status IS 'pending'
         FROM task_runs t WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    Ok(Some(if published && !knowledge::control(text) {
        text.into()
    } else if pending {
        knowledge::preview(text)
    } else {
        "项目知识请求未生效。".into()
    }))
}

// The list and lazy channel APIs must agree about private workflow output.
// Conceal a lookup immediately, but never let an auxiliary query bypass a
// more restrictive rule for the final reply.
fn private_projection(
    conn: &Connection,
    receipts: &crate::groups::delivery::reads::Receipts,
    group: &str,
    message: &str,
    parent: Option<&str>,
    content: &str,
    completed: bool,
) -> AppResult<Option<String>> {
    use crate::groups::delivery::reads;
    let reading = receipts.contains(message, parent)
        || reads::guarded(conn, group, message, parent, content)?;
    if reading && !completed {
        return Ok(Some("上下文检索尚未完成。".into()));
    }
    if parent.is_none() && !reading {
        return Ok(None);
    }
    let text = crate::message_content::extract_channel_text(content, "final");
    if reading && reads::protocol(&text) {
        return Ok(Some("未生成有效的检索答复。".into()));
    }
    if let Some(id) = parent {
        let private = crate::groups::collaboration::public(conn, id, &text)?
            .or(crate::goals::scheduler_adapter::public(conn, id, &text)?)
            .or(knowledge_projection(conn, id, &text, completed)?);
        if private.is_some() {
            return Ok(private);
        }
    }
    Ok(reading.then(|| crate::groups::handoff::visible_text(&text)))
}

pub fn project_messages_for_client(
    conn: &Connection,
    mut messages: Vec<Message>,
) -> AppResult<Vec<Message>> {
    crate::groups::review_cards::conceal(conn, &mut messages)?;
    let receipts = crate::groups::delivery::reads::Receipts::load(
        conn,
        messages.iter().filter_map(|m| m.parent_run_id.as_deref()),
    )?;
    messages
        .into_iter()
        .map(|mut message| {
            if let Some(visible) = private_projection(
                conn,
                &receipts,
                &message.group_id,
                &message.id,
                message.parent_run_id.as_deref(),
                &message.content,
                message.status == "completed",
            )? {
                message.content = visible;
                message.has_artifact = false;
                message.has_thinking = false;
                return Ok(message);
            }
            if let Some(id) = message
                .parent_run_id
                .as_deref()
                .filter(|_| message.status != "completed")
            {
                if holds_workflow_output(conn, id)? {
                    message.content = if message.status == "streaming" {
                        "管理员正在处理版本任务。"
                    } else {
                        "管理员尚未完成版本任务。"
                    }
                    .into();
                }
            }
            let preview = if let Some(id) = message.parent_run_id.as_deref().filter(|_| {
                message.status == "completed"
                    && (message.content.contains("!wave-") || message.content.contains("!precheck"))
            }) {
                let text = crate::message_content::extract_channel_text(&message.content, "final");
                let details = if crate::workflow::precheck::marked(conn, id)? {
                    crate::workflow::precheck::review_preview(conn, id, &text)?
                } else {
                    crate::workflow::wave::review_preview(conn, id, &text)?
                };
                details.map(|details| {
                    let visible = crate::groups::handoff::visible_text(&text);
                    if visible.trim().is_empty() {
                        details
                    } else {
                        format!("{visible}\n\n{details}")
                    }
                })
            } else {
                None
            };
            let mut projected = project_message_for_client(message);
            if let Some(preview) = preview {
                projected.content = preview;
            }
            Ok(projected)
        })
        .collect()
}

pub fn get_message_channel_text(
    connection: &Connection,
    group_id: &str,
    message_id: &str,
    channel: &str,
) -> AppResult<String> {
    crate::groups::guide_access::require_visible(connection, group_id)?;
    let (content, parent, completed): (String, Option<String>, bool) = connection
        .query_row(
            "SELECT content,parent_run_id,status='completed' FROM messages WHERE id=?1 AND group_id=?2
              AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=messages.parent_run_id AND kind='review_decision')",
            params![message_id, group_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|_| "消息不存在。".to_string())?;
    let receipts =
        crate::groups::delivery::reads::Receipts::load(connection, parent.as_deref().into_iter())?;
    if let Some(visible) = private_projection(
        connection,
        &receipts,
        group_id,
        message_id,
        parent.as_deref(),
        &content,
        completed,
    )? {
        return Ok(
            if crate::message_content::normalize_channel(channel) == "final" {
                visible
            } else {
                String::new()
            },
        );
    }
    if let Some(id) = parent.as_deref().filter(|_| !completed) {
        if holds_workflow_output(connection, id)? {
            return Ok(String::new());
        }
    }
    let text = crate::message_content::extract_channel_text(&content, channel);
    if parent.is_some()
        && crate::message_content::normalize_channel(channel) == "final"
        && (text.contains("!version ")
            || text.contains("!ask ")
            || text.contains("!roadmap ")
            || text.contains("!wave-")
            || text.contains("!precheck"))
    {
        return Ok(crate::groups::handoff::visible_text(&text));
    }
    Ok(text)
}

pub fn run_from_row(row: &Row<'_>) -> rusqlite::Result<TaskRun> {
    Ok(TaskRun {
        id: row.get(0)?,
        group_id: row.get(1)?,
        root_message_id: row.get(2)?,
        agent_member_id: row.get(3)?,
        parent_run_id: row.get(4)?,
        depth: row.get(5)?,
        status: row.get(6)?,
        output_message_id: row.get(7)?,
        error_message: row.get(8)?,
        review_status: row.get(9)?,
        reviewer_member_id: row.get(10)?,
        created_at: row.get(11)?,
        started_at: row.get(12)?,
        completed_at: row.get(13)?,
        phase: row.get(14).ok().flatten(),
        phase_updated_at: row.get(15).ok().flatten(),
        context_reads: Vec::new(),
        cli_session: None,
    })
}

pub const RUN_SELECT: &str = "SELECT id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,output_message_id,error_message,review_status,reviewer_member_id,created_at,started_at,completed_at,phase,phase_updated_at FROM task_runs";

pub fn get_groups(connection: &Connection) -> AppResult<Vec<Group>> {
    if crate::groups::guide::access(connection)? == Some(crate::groups::guide::Access::Empty) {
        return Ok(vec![]);
    }
    let mut stmt = connection
        .prepare(&format!(
            "{GROUP_SELECT} ORDER BY archived ASC, created_at DESC"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], group_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn is_admin_user(connection: &Connection, user_id: &str) -> AppResult<bool> {
    let flag: i64 = connection
        .query_row(
            "SELECT COALESCE(is_admin,0) FROM users WHERE id=?1
             AND NOT EXISTS(SELECT 1 FROM app_settings
                 WHERE key='web_account_status:'||?1 AND value IN ('disabled','deleted'))",
            params![user_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or(0);
    Ok(flag != 0)
}

/// Users not already an active `kind=user` member of `group_id`.
pub fn list_joinable_users(
    connection: &Connection,
    group_id: &str,
) -> AppResult<Vec<JoinableUser>> {
    let mut stmt = connection
        .prepare(
            "SELECT id, username FROM users
             WHERE NOT EXISTS(SELECT 1 FROM app_settings
               WHERE key='web_account_status:'||users.id AND value IN ('disabled','deleted'))
             AND id NOT IN (
               SELECT auth_user_id FROM members
               WHERE group_id=?1 AND kind='user' AND is_active=1 AND auth_user_id IS NOT NULL
             )
             ORDER BY username COLLATE NOCASE ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id], |r| {
            Ok(JoinableUser {
                id: r.get(0)?,
                username: r.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Resolve `auth_user_id` when adding a kind=user member: link existing or create login.
pub fn resolve_user_member_auth_id(
    connection: &Connection,
    group_id: &str,
    existing_auth_user_id: Option<&str>,
    login_username: Option<&str>,
    login_password: Option<&str>,
) -> AppResult<String> {
    if let Some(uid) = existing_auth_user_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if crate::auth::account_deleted(connection, uid)? {
            return Err("所选登录用户不存在".into());
        }
        if crate::auth::account_disabled(connection, uid)? {
            return Err("已禁用的账号不能加入新群。".into());
        }
        let username: String = connection
            .query_row(
                "SELECT username FROM users WHERE id=?1",
                params![uid],
                |r| r.get(0),
            )
            .map_err(|_| "所选登录用户不存在".to_string())?;
        let n: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM members WHERE group_id=?1 AND auth_user_id=?2 AND is_active=1 AND kind='user' AND COALESCE(roster_hidden,0)=0",
                params![group_id, uid],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if n > 0 {
            return Err(format!("用户 {username} 已是本群成员"));
        }
        return Ok(uid.to_string());
    }

    let login_user = login_username
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "添加用户需填写登录用户名".to_string())?;
    let login_pass = login_password
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "添加用户需填写登录密码".to_string())?;
    if login_user.eq_ignore_ascii_case("root") {
        return Err("不能使用保留用户名 root".into());
    }
    if connection
        .query_row(
            "SELECT id FROM users WHERE username=?1",
            params![login_user],
            |_| Ok(()),
        )
        .is_ok()
    {
        return Err("登录用户名已被占用".into());
    }
    let uid = id();
    let password_hash = crate::auth::hash_password(login_pass)?;
    let created_at = now();
    connection
        .execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES(?1,?2,?3,?4,0)",
            params![uid, login_user, password_hash, created_at],
        )
        .map_err(|e| e.to_string())?;
    Ok(uid)
}

/// Groups visible to a login user. Admins see all; others only groups linked via members.auth_user_id.
pub fn get_groups_for_user(connection: &Connection, user_id: &str) -> AppResult<Vec<Group>> {
    if crate::auth::account_blocked(connection, user_id)? {
        return Ok(Vec::new());
    }
    let mut groups = if is_admin_user(connection, user_id)? {
        get_groups(connection)?
    } else {
        let mut stmt = connection
            .prepare(&format!(
                "{GROUP_SELECT} WHERE id IN (
               SELECT DISTINCT group_id FROM members
               WHERE auth_user_id=?1 AND is_active=1 AND kind='user' AND COALESCE(roster_hidden,0)=0
             ) ORDER BY archived ASC, created_at DESC"
            ))
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![user_id], group_from_row)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    for g in &mut groups {
        g.unread_count = count_group_unread(connection, user_id, &g.id)?;
    }
    // Unread first among non-archived; keep archived after (archived ASC already).
    groups.sort_by(|a, b| match (a.archived, b.archived) {
        (false, true) => std::cmp::Ordering::Less,
        (true, false) => std::cmp::Ordering::Greater,
        _ => {
            let au = if a.unread_count > 0 { 1 } else { 0 };
            let bu = if b.unread_count > 0 { 1 } else { 0 };
            bu.cmp(&au).then_with(|| b.created_at.cmp(&a.created_at))
        }
    });
    Ok(groups)
}

fn read_cursor_baseline(connection: &Connection, user_id: &str, group_id: &str) -> AppResult<i64> {
    let cursor: Option<i64> = connection
        .query_row(
            "SELECT last_read_at FROM group_read_cursors WHERE user_id=?1 AND group_id=?2",
            params![user_id, group_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(ts) = cursor {
        return Ok(ts);
    }
    // Never opened: baseline = membership join time (not entire history).
    let joined: Option<i64> = connection
        .query_row(
            "SELECT created_at FROM members WHERE group_id=?1 AND auth_user_id=?2 AND kind='user' AND is_active=1 AND COALESCE(roster_hidden,0)=0 ORDER BY created_at ASC LIMIT 1",
            params![group_id, user_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(joined.unwrap_or(0))
}

/// Messages after baseline, excluding the viewer's own user-member sends.
pub fn count_group_unread(
    connection: &Connection,
    user_id: &str,
    group_id: &str,
) -> AppResult<i64> {
    let baseline = read_cursor_baseline(connection, user_id, group_id)?;
    let n: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM messages m
             WHERE m.group_id=?1 AND m.created_at > ?2
               AND m.status != 'streaming'
               AND m.sender_member_id NOT IN (
                 SELECT id FROM members
                 WHERE group_id=?1 AND auth_user_id=?3 AND kind='user' AND is_active=1
               )",
            params![group_id, baseline, user_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(n)
}

pub fn mark_group_read(connection: &Connection, user_id: &str, group_id: &str) -> AppResult<()> {
    let ts = now();
    connection
        .execute(
            "INSERT INTO group_read_cursors(user_id, group_id, last_read_at)
             VALUES(?1,?2,?3)
             ON CONFLICT(user_id, group_id) DO UPDATE SET last_read_at=excluded.last_read_at",
            params![user_id, group_id, ts],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn user_can_access_group(
    connection: &Connection,
    user_id: &str,
    group_id: &str,
) -> AppResult<bool> {
    if crate::auth::account_blocked(connection, user_id)? {
        return Ok(false);
    }
    if is_admin_user(connection, user_id)? {
        return Ok(true);
    }
    let n: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM members WHERE group_id=?1 AND auth_user_id=?2 AND is_active=1 AND kind='user' AND COALESCE(roster_hidden,0)=0",
            params![group_id, user_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(n > 0)
}

pub fn require_group_access(
    connection: &Connection,
    user_id: &str,
    group_id: &str,
) -> AppResult<()> {
    if user_can_access_group(connection, user_id, group_id)? {
        Ok(())
    } else {
        Err("无权访问该群组。".into())
    }
}

pub fn require_admin(connection: &Connection, user_id: &str) -> AppResult<()> {
    if is_admin_user(connection, user_id)? {
        Ok(())
    } else {
        Err("需要管理员权限。".into())
    }
}

pub fn get_group(connection: &Connection, group_id: &str) -> AppResult<Group> {
    crate::groups::guide_access::require_visible(connection, group_id)?;
    connection
        .query_row(
            &format!("{GROUP_SELECT} WHERE id=?1"),
            params![group_id],
            group_from_row,
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "找不到群聊。".to_string())
}

pub fn set_group_archived(
    connection: &Connection,
    group_id: &str,
    archived: bool,
) -> AppResult<Group> {
    // Legacy local callers have no confirmation step and cannot terminate work.
    crate::groups::lifecycle::apply(connection, None, group_id, archived, None)
        .map(|saved| saved.group)
        .map_err(|error| error.message().to_owned())
}

pub(crate) const ARCHIVED_CONFIG: &str = "群已归档，请先恢复后再修改。";

pub(crate) fn require_config_writable(c: &Connection, group: &str) -> AppResult<()> {
    if group_archived(c, group)? {
        return Err(ARCHIVED_CONFIG.into());
    }
    Ok(())
}

// Always resolve the owning group from the profile in this transaction.
// Internal first-run setup may configure the system group, unlike interactive commands.
fn require_profile_open(c: &Connection, member: &str) -> AppResult<()> {
    crate::groups::retirement::writable(c, member)?;
    let group: String = c
        .query_row(
            "SELECT m.group_id FROM members m
             JOIN agent_profiles p ON p.member_id=m.id WHERE m.id=?1",
            [member],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("找不到 Agent 配置。")?;
    require_config_writable(c, &group)
}

pub fn set_member_model(
    connection: &Connection,
    member_id: &str,
    model: Option<&str>,
) -> AppResult<()> {
    edit_group_config(connection, || {
        require_profile_open(connection, member_id)?;
        let value = crate::agents::model_choice::normalize(model)?;
        let n = connection
            .execute(
                "UPDATE agent_profiles SET model=?1, updated_at=?2 WHERE member_id=?3",
                params![value, now(), member_id],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("找不到 Agent 配置。".into());
        }
        Ok(())
    })
}

/// Set the stored API key for an agent member profile (never returned to UI as raw value).
pub fn set_member_api_key(
    connection: &Connection,
    member_id: &str,
    key: Option<&str>,
) -> AppResult<()> {
    edit_group_config(connection, || {
        require_profile_open(connection, member_id)?;
        let trimmed = key.map(str::trim).filter(|s| !s.is_empty());
        let stored = match trimmed {
            Some(k) => Some(encrypt_secret(k)?),
            None => None,
        };
        let n = connection
            .execute(
                "UPDATE agent_profiles SET api_key=?1, updated_at=?2 WHERE member_id=?3",
                params![stored, now(), member_id],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("找不到 Agent 配置。".into());
        }
        crate::agents::availability::refresh_bot(connection, member_id)
    })
}

// Check archive state, update configuration and retire affected sessions
// under one write lock. Reuse the caller's transaction during imports.
pub(crate) fn edit_group_config<T>(
    conn: &Connection,
    change: impl FnOnce() -> AppResult<T>,
) -> AppResult<T> {
    let tx = conn
        .is_autocommit()
        .then(|| {
            rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        })
        .transpose()
        .map_err(|e| e.to_string())?;
    let value = change()?;
    if let Some(tx) = tx {
        tx.commit().map_err(|e| e.to_string())?;
    }
    Ok(value)
}

/// Set the executable path override for an agent member profile.
pub fn set_member_executable(
    connection: &Connection,
    member_id: &str,
    executable: Option<&str>,
) -> AppResult<()> {
    edit_group_config(connection, || {
        crate::groups::guide_access::require_member_mutable(connection, member_id)?;
        let former = get_member(connection, member_id)?;
        require_config_writable(connection, &former.group_id)?;
        let n = connection
            .execute(
                "UPDATE agent_profiles SET executable_path=?1, updated_at=?2,
                    runtime_status=CASE WHEN runtime_status IN ('unavailable','missing')
                        AND executable_path IS NOT ?1 THEN 'unknown' ELSE runtime_status END
                 WHERE member_id=?3",
                params![
                    executable.map(str::trim).filter(|s| !s.is_empty()),
                    now(),
                    member_id
                ],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("找不到 Agent 配置。".into());
        }
        if former.executable_path.as_deref() != executable.map(str::trim).filter(|s| !s.is_empty())
        {
            crate::groups::conversation::session::forget_member(
                connection,
                &former.group_id,
                member_id,
            )?;
        }
        Ok(())
    })
}

/// All agent member profiles (id, group, adapter, display name, model, executable, key set, locked).
/// Used by the agent-config import to provision existing members without creating new ones.
pub fn list_agent_profiles(
    connection: &Connection,
) -> AppResult<Vec<crate::agent_config::AgentProfileRow>> {
    let mut stmt = connection
        .prepare(
            "SELECT m.id, m.group_id, m.display_name, p.adapter, p.model, p.executable_path,
                    (p.api_key IS NOT NULL AND p.api_key <> '') AS key_set,
                    COALESCE(p.system_locked,0) AS locked
             FROM members m
             JOIN agent_profiles p ON p.member_id = m.id
             WHERE m.kind='agent' AND m.is_active=1
             ORDER BY m.group_id, m.created_at",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(crate::agent_config::AgentProfileRow {
                member_id: row.get(0)?,
                group_id: row.get(1)?,
                display_name: row.get(2)?,
                adapter: row.get(3)?,
                model: row.get(4)?,
                executable_path: row.get(5)?,
                api_key_set: row.get::<_, i64>(6)? != 0,
                system_locked: row.get::<_, i64>(7)? != 0,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Generic app_settings string read (None when absent).
pub fn get_setting_str(connection: &Connection, key: &str) -> AppResult<Option<String>> {
    connection
        .query_row(
            "SELECT value FROM app_settings WHERE key=?1",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| e.to_string())
}

/// Generic app_settings upsert.
pub fn set_setting_str(connection: &Connection, key: &str, value: &str) -> AppResult<()> {
    connection
        .execute(
            "INSERT INTO app_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn set_group_announcement(
    connection: &Connection,
    group_id: &str,
    announcement: &str,
) -> AppResult<Group> {
    edit_group_config(connection, || {
        crate::groups::guide_access::require_mutable(connection, group_id)?;
        if get_group(connection, group_id)?.archived {
            return Err(ARCHIVED_CONFIG.into());
        }
        let ts = now();
        let n = connection
            .execute(
                "UPDATE groups SET announcement=?1, announcement_updated_at=?2 WHERE id=?3",
                params![announcement, ts, group_id],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("找不到群聊。".into());
        }
        get_group(connection, group_id)
    })
}

pub fn update_group_workspace(
    connection: &Connection,
    group_id: &str,
    workspace_path: &str,
) -> AppResult<Group> {
    switch_workspace(connection, group_id, workspace_path, true)
}

pub(crate) fn switch_workspace(
    connection: &Connection,
    group_id: &str,
    workspace_path: &str,
    desktop: bool,
) -> AppResult<Group> {
    use crate::groups::{
        archive_work, conversation::session, guide_access, workspace, workspace_memory,
    };
    edit_group_config(connection, || {
        guide_access::require_mutable(connection, group_id)?;
        let former = get_group(connection, group_id)?;
        require_config_writable(connection, group_id)?;
        let target = crate::fs_browse::resolve_server_dir(workspace_path)?;
        let real = target.canonicalize().map_err(|e| e.to_string())?;
        let old = Path::new(&former.workspace_path);
        if old.is_absolute() && old.canonicalize().is_ok_and(|p| p == real) {
            return Ok(former);
        }
        archive_work::before_workspace_switch(connection, group_id)?;
        workspace::prepare(connection, &former, &target)?;
        if desktop {
            workspace_memory::retain(connection, &former)?;
        }
        session::forget_group(connection, group_id)?;
        let saved = target.to_str().ok_or("工作目录无法保存。")?;
        let n = connection
            .execute(
                "UPDATE groups SET workspace_path=?1 WHERE id=?2",
                params![saved, group_id],
            )
            .map_err(|e| e.to_string())?;
        let updated = get_group(connection, group_id)?;
        if n != 1 || updated.workspace_path != saved {
            return Err("未能更新群工作目录。".into());
        }
        Ok(updated)
    })
}

pub fn list_run_phases(
    conn: &Connection,
    run_id: &str,
) -> AppResult<Vec<crate::models::RunPhaseEntry>> {
    // 阶段时间线从 run_events 的 kind='phase' 事件投影（单一事件源），payload 形如
    // {"phase": "...", "elapsedMs": n, "totalMs": n}。
    let mut stmt = conn
        .prepare("SELECT payload,created_at FROM run_events WHERE run_id=?1 AND kind='phase' ORDER BY COALESCE(seq,0), created_at, id")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![run_id], |row| {
            let payload: String = row.get(0)?;
            let phase = serde_json::from_str::<serde_json::Value>(&payload)
                .ok()
                .and_then(|v| {
                    v.get("phase")
                        .and_then(|p| p.as_str().map(|s| s.to_string()))
                })
                .unwrap_or_else(|| "?".to_string());
            Ok(crate::models::RunPhaseEntry {
                phase,
                note: String::new(),
                created_at: row.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn set_run_phase(connection: &Connection, run_id: &str, phase: &str) -> AppResult<(i64, i64)> {
    let ts = now();
    let created: i64 = connection
        .query_row(
            "SELECT created_at FROM task_runs WHERE id=?1",
            params![run_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let prev: Option<i64> = connection
        .query_row(
            "SELECT phase_updated_at FROM task_runs WHERE id=?1",
            params![run_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .flatten();
    connection
        .execute(
            "UPDATE task_runs SET phase=?1, phase_updated_at=?2 WHERE id=?3",
            params![phase, ts, run_id],
        )
        .map_err(|e| e.to_string())?;
    let elapsed = ts - prev.unwrap_or(created);
    let total = ts - created;
    let payload = serde_json::json!({"phase": phase, "elapsedMs": elapsed, "totalMs": total});
    insert_run_event(connection, run_id, "phase", &payload.to_string())?;
    Ok((elapsed, total))
}

/// 自定义 OpenAI-compatible base URL（chatbot provider=custom 时使用）。
pub fn set_member_api_url(
    connection: &Connection,
    member_id: &str,
    api_url: Option<&str>,
) -> AppResult<()> {
    edit_group_config(connection, || {
        require_profile_open(connection, member_id)?;
        let trimmed = api_url.map(str::trim).filter(|s| !s.is_empty());
        let n = connection
            .execute(
                "UPDATE agent_profiles SET api_url=?1, updated_at=?2 WHERE member_id=?3",
                params![trimmed, now(), member_id],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("找不到 Agent 配置。".into());
        }
        crate::agents::availability::refresh_bot(connection, member_id)
    })
}

pub fn get_agent_api_url(connection: &Connection, member_id: &str) -> AppResult<Option<String>> {
    connection
        .query_row(
            "SELECT api_url FROM agent_profiles WHERE member_id=?1",
            params![member_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map_err(|e| e.to_string())
        .map(|v| v.flatten())
}

pub fn get_agent_api_key(connection: &Connection, member_id: &str) -> AppResult<Option<String>> {
    let raw: Option<String> = connection
        .query_row(
            "SELECT api_key FROM agent_profiles WHERE member_id=?1",
            params![member_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .flatten();
    match raw {
        Some(v) if !v.is_empty() => Ok(Some(decrypt_secret(&v)?)),
        _ => Ok(None),
    }
}

pub fn set_member_workspace(
    connection: &Connection,
    member_id: &str,
    workspace_path: &str,
) -> AppResult<()> {
    edit_group_config(connection, || {
        crate::groups::guide_access::require_member_mutable(connection, member_id)?;
        let former = get_member(connection, member_id)?;
        require_config_writable(connection, &former.group_id)?;
        let n = connection
            .execute(
                "UPDATE agent_profiles SET workspace_path=?1, updated_at=?2 WHERE member_id=?3",
                params![workspace_path, now(), member_id],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("找不到 Agent 配置。".into());
        }
        if former.workspace_path.as_deref().unwrap_or_default() != workspace_path {
            crate::groups::conversation::session::forget_member(
                connection,
                &former.group_id,
                member_id,
            )?;
        }
        Ok(())
    })
}

pub fn get_members(connection: &Connection, group_id: &str) -> AppResult<Vec<Member>> {
    crate::groups::guide_access::require_visible(connection, group_id)?;
    let mut stmt = connection
        .prepare(&format!(
            "{MEMBER_SELECT} WHERE m.group_id=?1 AND COALESCE(m.roster_hidden,0)=0 ORDER BY m.created_at,m.rowid"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id], member_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn get_member(connection: &Connection, member_id: &str) -> AppResult<Member> {
    connection
        .query_row(
            &format!("{MEMBER_SELECT} WHERE m.id=?1"),
            params![member_id],
            member_from_row,
        )
        .map_err(|_| format!("找不到成员：{member_id}"))
}

// Retain the desktop and Web call sites while keeping invitation policy together.
pub use crate::accounts::invites::{
    accept_invite, create_group_invite, preview_invite, GroupInvite, InvitePreview,
};

/// Permanently remove a member from the group roster.
/// Real DELETE when no message/run refs; otherwise `roster_hidden=1` to preserve history FKs.
#[cfg(any(feature = "gui", test))]
pub fn hard_delete_member(
    connection: &Connection,
    group_id: &str,
    member_id: &str,
) -> AppResult<()> {
    hard_delete_member_inner(connection, group_id, member_id, None)
}

#[cfg(test)]
pub(crate) fn hard_delete_member_as(
    connection: &Connection,
    group_id: &str,
    member_id: &str,
    actor: &str,
) -> AppResult<()> {
    hard_delete_member_inner(connection, group_id, member_id, Some(actor))
}

#[cfg(any(feature = "gui", test))]
fn hard_delete_member_inner(
    connection: &Connection,
    group_id: &str,
    member_id: &str,
    actor: Option<&str>,
) -> AppResult<()> {
    let tx =
        rusqlite::Transaction::new_unchecked(connection, rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
    if let Some(actor) = actor {
        require_admin(&tx, actor)?;
    }
    purge_in_tx(&tx, group_id, member_id)?;
    tx.commit().map_err(|e| e.to_string())
}

pub(crate) fn purge_in_tx(
    tx: &rusqlite::Transaction<'_>,
    group_id: &str,
    member_id: &str,
) -> AppResult<()> {
    if group_archived(tx, group_id)? {
        return Err("群已归档，不能永久清除成员。".into());
    }
    let retained: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM members m JOIN app_settings s
           ON s.key='web_account_status:'||m.auth_user_id AND s.value='deleted'
         WHERE m.group_id=?1 AND m.id=?2 AND m.kind='user')",
            params![group_id, member_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if retained {
        return Err("已删除账号的成员记录仅用于保留历史。".into());
    }
    let kind = crate::groups::admin::prepare_removal(tx, group_id, member_id)?;
    if kind != "user" && crate::groups::retirement::defer(tx, group_id, member_id, true)? {
        return Ok(());
    }
    let connection = tx;
    connection
        .execute(
            "DELETE FROM group_invites WHERE member_id=?1",
            params![member_id],
        )
        .map_err(|e| e.to_string())?;
    let msg_refs: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM messages WHERE sender_member_id=?1",
            params![member_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let run_refs: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM task_runs WHERE agent_member_id=?1 OR reviewer_member_id=?1",
            params![member_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let physical = msg_refs == 0 && run_refs == 0;
    let changed = if physical {
        connection
            .execute(
                "DELETE FROM mentions WHERE member_id=?1",
                params![member_id],
            )
            .map_err(|e| e.to_string())?;
        connection
            .execute(
                "DELETE FROM members WHERE id=?1 AND group_id=?2",
                params![member_id, group_id],
            )
            .map_err(|e| e.to_string())?
    } else {
        connection
            .execute(
                "UPDATE members SET is_active=0, roster_hidden=1, auth_user_id=NULL WHERE id=?1 AND group_id=?2",
                params![member_id, group_id],
            )
            .map_err(|e| e.to_string())?
    };
    if changed != 1 {
        return Err("未能清除群成员。".into());
    }
    if physical {
        crate::agents::worker_profile::clear(tx, member_id)?;
        crate::agents::effort::clear(tx, member_id)?;
        crate::agents::panel_tools::clear(tx, member_id)?;
        crate::agents::cli_limits::clear(tx, member_id)?;
    }
    Ok(())
}

/// Default hot window for group_state (older rows stay in DB, loaded via before-cursor).
pub const HOT_MESSAGE_LIMIT: i64 = 100;
pub const HOT_RUN_LIMIT: i64 = 100;

pub fn count_messages(connection: &Connection, group_id: &str) -> AppResult<i64> {
    connection
        .query_row(
            "SELECT COUNT(*) FROM messages WHERE group_id=?1",
            params![group_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())
}

/// Newest `limit` messages, returned in ascending created_at order.
pub fn get_messages_recent(
    connection: &Connection,
    group_id: &str,
    limit: i64,
) -> AppResult<Vec<Message>> {
    crate::groups::guide_access::require_visible(connection, group_id)?;
    let limit = limit.clamp(1, 5_000);
    let mut stmt = connection
        .prepare(
            "SELECT id,group_id,sender_member_id,parent_run_id,content,status,created_at FROM (
               SELECT id,group_id,sender_member_id,parent_run_id,content,status,created_at
               FROM messages WHERE group_id=?1
               ORDER BY created_at DESC, id DESC LIMIT ?2
             ) ORDER BY created_at ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id, limit], message_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

/// Messages with created_at strictly greater than `after_created_at`, oldest first, capped.
pub fn get_messages_after_created_at(
    connection: &Connection,
    group_id: &str,
    after_created_at: i64,
    limit: i64,
) -> AppResult<Vec<Message>> {
    let limit = limit.clamp(1, 5_000);
    let mut stmt = connection
        .prepare(
            "SELECT id,group_id,sender_member_id,parent_run_id,content,status,created_at
             FROM messages
             WHERE group_id=?1 AND created_at > ?2
             ORDER BY created_at ASC, id ASC
             LIMIT ?3",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id, after_created_at, limit], message_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

#[derive(Debug, Clone)]
pub struct ChatContextSummary {
    pub group_id: String,
    pub summary_text: String,
    pub through_created_at: i64,
    pub updated_at: i64,
}

pub fn get_chat_context_summary(
    connection: &Connection,
    group_id: &str,
) -> AppResult<Option<ChatContextSummary>> {
    connection
        .query_row(
            "SELECT group_id, summary_text, through_created_at, updated_at FROM chat_context_summaries WHERE group_id=?1",
            params![group_id],
            |r| {
                Ok(ChatContextSummary {
                    group_id: r.get(0)?,
                    summary_text: r.get(1)?,
                    through_created_at: r.get(2)?,
                    updated_at: r.get(3)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
}

pub fn upsert_chat_context_summary(
    connection: &Connection,
    group_id: &str,
    summary_text: &str,
    through_created_at: i64,
) -> AppResult<()> {
    let ts = now();
    connection
        .execute(
            "INSERT INTO chat_context_summaries(group_id, summary_text, through_created_at, updated_at)
             VALUES(?1,?2,?3,?4)
             ON CONFLICT(group_id) DO UPDATE SET
               summary_text=excluded.summary_text,
               through_created_at=excluded.through_created_at,
               updated_at=excluded.updated_at",
            params![group_id, summary_text, through_created_at, ts],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Messages strictly older than (before_created_at, before_id), ascending, up to limit.
pub fn get_messages_before(
    connection: &Connection,
    group_id: &str,
    before_created_at: i64,
    before_id: &str,
    limit: i64,
) -> AppResult<Vec<Message>> {
    crate::groups::guide_access::require_visible(connection, group_id)?;
    let limit = limit.clamp(1, 200);
    let mut stmt = connection
        .prepare(
            "SELECT id,group_id,sender_member_id,parent_run_id,content,status,created_at FROM (
               SELECT id,group_id,sender_member_id,parent_run_id,content,status,created_at
               FROM messages
               WHERE group_id=?1
                 AND (created_at < ?2 OR (created_at = ?2 AND id < ?3))
               ORDER BY created_at DESC, id DESC
               LIMIT ?4
             ) ORDER BY created_at ASC, id ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(
            params![group_id, before_created_at, before_id, limit],
            message_from_row,
        )
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn get_runs(connection: &Connection, group_id: &str) -> AppResult<Vec<TaskRun>> {
    get_runs_recent(connection, group_id, HOT_RUN_LIMIT)
}

pub fn get_runs_recent(
    connection: &Connection,
    group_id: &str,
    limit: i64,
) -> AppResult<Vec<TaskRun>> {
    let limit = limit.clamp(1, 500);
    let mut stmt = connection
        .prepare(
            "SELECT id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,output_message_id,error_message,review_status,reviewer_member_id,created_at,started_at,completed_at,phase,phase_updated_at FROM (
               SELECT id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,output_message_id,error_message,review_status,reviewer_member_id,created_at,started_at,completed_at,phase,phase_updated_at,rowid AS queued_order
               FROM task_runs WHERE group_id=?1
               ORDER BY created_at DESC, queued_order DESC LIMIT ?2
             ) AS t ORDER BY created_at ASC, queued_order ASC",
        )
        .map_err(|e| e.to_string())?;
    let mut rows = stmt
        .query_map(params![group_id, limit], run_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    crate::groups::delivery::reads::project(connection, &mut rows)?;
    Ok(rows)
}

pub fn group_state(connection: &Connection, group_id: &str) -> AppResult<GroupState> {
    group_state_with_queue(connection, group_id, crate::groups::queue::snapshot)
}

fn group_state_with_queue(
    connection: &Connection,
    group_id: &str,
    queue: impl FnOnce(&Connection, &str) -> AppResult<crate::groups::queue::QueueState>,
) -> AppResult<GroupState> {
    // Pin the same WAL snapshot for the hot window, cards and queue. New
    // projects already have a transaction and must see their pending writes.
    let _snapshot = connection
        .is_autocommit()
        .then(|| connection.unchecked_transaction())
        .transpose()
        .map_err(|e| e.to_string())?;
    let messages = get_messages_recent(connection, group_id, HOT_MESSAGE_LIMIT)?;
    let total = count_messages(connection, group_id)?;
    let runs = get_runs_recent(connection, group_id, HOT_RUN_LIMIT)?;
    let members = get_members(connection, group_id)?;
    Ok(GroupState {
        group: get_group(connection, group_id)?,
        scene: crate::groups::scene::read(connection, group_id, &members)?,
        members,
        messages_has_more: total > messages.len() as i64,
        messages_total: total,
        messages: project_messages_for_client(connection, messages)?,
        delegations: crate::groups::delegation::projection::assignments(
            connection, group_id, &runs,
        )?,
        reworks: crate::groups::review_cards::cards(connection, group_id, &runs)?,
        version_bindings: crate::groups::version_binding::bindings(connection, group_id, &runs)?,
        runs,
        handoffs: crate::groups::handoff::cards(connection, group_id)?,
        collaborations: crate::groups::collaboration::cards(connection, group_id)?,
        isolated_collaboration_run_ids: crate::groups::queue::isolated_ids(connection, group_id)?,
        queue: queue(connection, group_id)?,
    })
}

pub fn get_settings_from(connection: &Connection) -> AppResult<RuntimeSettings> {
    let get = |key: &str| -> AppResult<i64> {
        connection
            .query_row(
                "SELECT value FROM app_settings WHERE key=?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .map_err(|e| e.to_string())?
            .parse::<i64>()
            .map_err(|_| format!("设置 {key} 不是有效整数"))
    };
    let get_or = |key: &str, default: i64| -> i64 {
        connection
            .query_row(
                "SELECT value FROM app_settings WHERE key=?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    Ok(RuntimeSettings {
        max_concurrent_runs: get("max_concurrent_runs")?,
        run_timeout_seconds: get("run_timeout_seconds")?,
        context_message_limit: get("context_message_limit")?,
        chat_context_message_limit: get_or("chat_context_message_limit", 12).clamp(5, 40),
        max_delegation_depth: get("max_delegation_depth")?,
        heartbeat_auto: get_or("heartbeat_auto", 1) != 0,
        heartbeat_focus_seconds: get_or("heartbeat_focus_seconds", 1).max(1),
        heartbeat_background_seconds: get_or("heartbeat_background_seconds", 5).max(1),
    })
}

pub fn settings_or(conn: &Connection, key: &str, default: i64) -> AppResult<i64> {
    Ok(conn
        .query_row(
            "SELECT value FROM app_settings WHERE key=?1",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .and_then(|x| x.parse().ok())
        .unwrap_or(default))
}

pub fn get_cli_session_id(conn: &Connection, member_id: &str) -> AppResult<Option<String>> {
    let value: Option<Option<String>> = conn
        .query_row(
            "SELECT cli_session_id FROM agent_profiles WHERE member_id=?1",
            params![member_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(value.flatten().filter(|s| !s.trim().is_empty()))
}

pub fn set_cli_session_id(
    conn: &Connection,
    member_id: &str,
    session_id: Option<&str>,
) -> AppResult<()> {
    conn.execute(
        "UPDATE agent_profiles SET cli_session_id=?1, updated_at=?2 WHERE member_id=?3",
        params![session_id, now(), member_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn get_preset_roles(connection: &Connection) -> AppResult<Vec<crate::models::PresetRole>> {
    let json: Option<String> = connection
        .query_row(
            "SELECT value FROM app_settings WHERE key='preset_roles'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    match json {
        Some(val) => serde_json::from_str(&val).map_err(|e| format!("?????????{e}")),
        None => Ok(Vec::new()),
    }
}

pub fn insert_run_event(
    connection: &Connection,
    run_id: &str,
    kind: &str,
    payload: &str,
) -> AppResult<()> {
    connection
        .execute(
            "INSERT INTO run_events(id,run_id,kind,payload,seq,created_at) VALUES(?1,?2,?3,?4,(SELECT COALESCE(MAX(seq),0)+1 FROM run_events WHERE run_id=?2),?5)",
            params![id(), run_id, kind, payload, now()],
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Call from the same transaction that creates or claims work. A wakeup
/// collected before another connection archived the group can arrive late.
pub(crate) fn group_archived(conn: &Connection, group_id: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT COALESCE(archived,0) FROM groups WHERE id=?1",
        [group_id],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

pub fn create_task_run(
    conn: &Connection,
    group_id: &str,
    root_message_id: &str,
    agent_member_id: &str,
    parent_run_id: Option<&str>,
    depth: i64,
) -> AppResult<String> {
    // Background callers may not own a transaction. Never commit a child
    // before both its queue event and its inherited version are durable.
    let tx = conn
        .is_autocommit()
        .then(|| {
            rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        })
        .transpose()
        .map_err(|e| e.to_string())?;
    if group_archived(conn, group_id)? {
        return Err("群已归档，无法创建任务。".into());
    }
    require_available_executor(conn, agent_member_id)?;
    if crate::groups::retirement::unavailable(conn, group_id, agent_member_id)? {
        return Err("执行成员已移除或正在等待移除，请更换成员。".into());
    }
    let run_id = id();
    let ts = now();
    conn.execute(
        "INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,created_at,phase,phase_updated_at) VALUES(?1,?2,?3,?4,?5,?6,'queued',?7,'queued',?7)",
        params![
            run_id,
            group_id,
            root_message_id,
            agent_member_id,
            parent_run_id,
            depth,
            ts
        ],
    )
    .map_err(|e| e.to_string())?;
    insert_run_event(conn, &run_id, "queued", "{}")?;
    if let Some(parent) = parent_run_id {
        crate::groups::version_binding::inherit(conn, parent, &run_id)?;
    }
    if let Some(tx) = tx {
        tx.commit().map_err(|e| e.to_string())?;
    }
    Ok(run_id)
}

/// 运输层（Tauri command / Web handler）需要的取消上下文。
pub struct CancelRunInfo {
    pub group_id: String,
    pub output_message_id: Option<String>,
}

pub(crate) const ARCHIVED_WORK: &str = "群已归档，请先恢复后再操作。";

// Missing runs retain their existing not-found result. Check the actual
// parent group for interactive mutations, even for legacy rows still queued.
pub(crate) fn run_archived(conn: &Connection, run_id: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_runs t JOIN groups g ON g.id=t.group_id
         WHERE t.id=?1 AND g.archived<>0)",
        [run_id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

fn require_run_writable(conn: &Connection, run_id: &str) -> AppResult<()> {
    if run_archived(conn, run_id)? {
        return Err(ARCHIVED_WORK.into());
    }
    Ok(())
}

/// 取消任务（仅 queued/running 生效）：标 cancelled + 流式输出消息标 cancelled。
/// 返回 None 表示任务不存在或不在可取消状态；Some 供 transport 发事件。
pub fn cancel_run(conn: &Connection, run_id: &str) -> AppResult<Option<CancelRunInfo>> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    require_run_writable(&tx, run_id)?;
    let info = cancel_run_in_tx(&tx, run_id)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(info)
}

pub(crate) fn is_ordinary_run(conn: &Connection, run_id: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM run_events WHERE run_id=?1
         AND kind IN ('user_dispatch','delegated','delegation_summary','review_request','review_decision','goal_round'))",
        [run_id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn is_review_decision(conn: &Connection, id: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='review_decision')",
        [id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn cancel_run_in_tx(
    conn: &Connection,
    run_id: &str,
) -> AppResult<Option<CancelRunInfo>> {
    let running: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task_runs WHERE id=?1 AND status='running')",
            [run_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let info = conn
        .query_row(
            "UPDATE task_runs SET status='cancelled',completed_at=?1
             WHERE id=?2 AND status IN ('queued','running')
             RETURNING group_id,output_message_id",
            params![now(), run_id],
            |row| {
                Ok(CancelRunInfo {
                    group_id: row.get(0)?,
                    output_message_id: row.get(1)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(cancelled) = &info {
        if let Some(message_id) = &cancelled.output_message_id {
            conn.execute(
                "UPDATE messages SET status='cancelled' WHERE id=?1 AND status='streaming'
                 AND group_id=?2 AND parent_run_id=?3",
                params![message_id, cancelled.group_id, run_id],
            )
            .map_err(|e| e.to_string())?;
        }
        if running {
            crate::groups::retirement::settle(conn, &cancelled.group_id)?;
            crate::groups::review_context::discard(conn, run_id)?;
        } else {
            crate::groups::review_context::release(conn, run_id)?;
        }
        insert_run_event(conn, run_id, "cancelled", "{}")?;
        if crate::goals::scheduler_adapter::fail(conn, run_id, "本轮任务已取消，请确认后继续。")?
        {
            return Ok(info);
        }
        if crate::groups::collaboration::isolated(conn, run_id)? {
            crate::groups::collaboration::unavailable(conn, run_id)?;
            return Ok(info);
        }
        let manual = crate::groups::rework::fallback(conn, run_id, "管理员决策已取消。")?;
        if !manual && running && is_ordinary_run(conn, run_id)? {
            insert_run_event(conn, run_id, "queue_pending", "{}")?;
        }
    }
    Ok(info)
}

/// 重试任务：以原 root/agent 建新 run。返回 (new_id, group_id)；None 表示原任务不存在。
pub fn retry_run(conn: &Connection, run_id: &str) -> AppResult<Option<(String, String)>> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    require_run_writable(&tx, run_id)?;
    let result = retry_run_in_tx(&tx, run_id)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

pub(crate) fn retry_run_in_tx(
    conn: &Connection,
    run_id: &str,
) -> AppResult<Option<(String, String)>> {
    retry_run_as_in_tx(conn, run_id, None)
}

pub(crate) fn retry_run_as_in_tx(
    conn: &Connection,
    run_id: &str,
    agent: Option<&str>,
) -> AppResult<Option<(String, String)>> {
    if crate::groups::knowledge::marked(conn, run_id)? {
        return Err("请刷新项目知识并重新发送维护请求。".into());
    }
    // An administrator verdict is tied to one pending parent. Replaying it
    // as an ordinary agent message would bypass the review state machine.
    if crate::goals::scheduler_adapter::related(conn, run_id)? {
        return Err("请在目标页恢复目标。".into());
    }
    if crate::groups::collaboration::isolated(conn, run_id)? {
        return Err("跨群协作任务不能重试或更换执行者。".into());
    }
    if is_review_decision(conn, run_id)? {
        return Err("管理员决策不能重试或更换执行者。".into());
    }
    let run: Option<TaskRun> = conn
        .query_row(
            &format!("{} WHERE id=?1", RUN_SELECT),
            params![run_id],
            run_from_row,
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(run) = run else {
        return Ok(None);
    };

    if get_task_run_provider_dispatch_id(conn, run_id)?.is_some() {
        return Err(crate::adapters::RETIRED.into());
    }
    require_supported_executor(conn, &run.agent_member_id)?;
    if crate::marketing::retirement::registered(conn, run_id)? {
        return Err(crate::marketing::RETIRED.into());
    }
    let terminated: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='queue_terminated')",
            [run_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if terminated {
        return Err("任务已终止，请重新发送需求。".into());
    }
    let new_id = create_task_run(
        conn,
        &run.group_id,
        &run.root_message_id,
        agent.unwrap_or(&run.agent_member_id),
        run.parent_run_id.as_deref(),
        run.depth,
    )?;
    crate::groups::version_binding::inherit(conn, run_id, &new_id)?;
    // Carry the dispatch type, never lifecycle events or an unrelated handoff.
    for kind in [
        "user_dispatch",
        "delegated",
        "delegation_summary",
        "review_request",
        "ask_turn",
        "version_precheck",
    ] {
        let payload: Option<String> = conn
            .query_row(
                "SELECT payload FROM run_events WHERE run_id=?1 AND kind=?2 ORDER BY rowid LIMIT 1",
                params![run.id, kind],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(data) = payload {
            insert_run_event(conn, &new_id, kind, &data)?;
        }
    }
    insert_run_event(
        conn,
        &new_id,
        "retry_of",
        &serde_json::json!({"runId":run.id}).to_string(),
    )?;

    crate::workflow::wave::transfer(conn, run_id, &new_id)?;
    if crate::workflow::precheck::marked(conn, run_id)? {
        crate::workflow::acceptance::transfer(conn, run_id, &new_id)?;
    }
    Ok(Some((new_id, run.group_id)))
}

/// Keep decoding retired fields for older clients, but never persist them.
/// Only the built-in agent list is eligible, regardless of a host manifest.
pub(crate) fn validate_member_adapter(
    kind: &str,
    adapter: Option<&str>,
    legacy: [Option<&str>; 5],
    path: Option<&str>,
    web: bool,
) -> AppResult<Option<String>> {
    if legacy.iter().any(Option::is_some)
        || adapter.is_some_and(|name| {
            crate::adapters::AdapterKind::parse(name).is_err()
                && !(kind == "chatbot" && crate::adapters::chatbot::is_chatbot_adapter(name))
        })
    {
        return Err(crate::adapters::RETIRED.into());
    }
    let Some(path) = path.map(str::trim).filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    if web {
        return Err("网页添加成员不能指定服务器可执行文件路径。".into());
    }
    let tool = crate::adapters::AdapterKind::parse(adapter.unwrap_or("mock"))?;
    if kind != "agent" || !matches_local_executable(path, tool) {
        return Err("请选择与本地 CLI 对应的可执行文件。".into());
    }
    Ok(Some(path.to_owned()))
}

// Creation only. Previously saved paths and local configuration imports
// have their own compatibility rules. Do not probe a path during validation.
fn matches_local_executable(path: &str, tool: crate::adapters::AdapterKind) -> bool {
    if path.chars().any(char::is_control)
        || path.ends_with(['/', '\\'])
        || ["//", "\\\\", "\\/", "/\\"]
            .iter()
            .any(|prefix| path.starts_with(prefix))
    {
        return false;
    }
    if let Some((drive, rest)) = path.split_once(':') {
        if !cfg!(windows)
            || drive.len() != 1
            || !drive.as_bytes()[0].is_ascii_alphabetic()
            || !rest.starts_with(['/', '\\'])
            || rest.contains(':')
            || rest.starts_with("//")
        {
            return false;
        }
    }
    let Some(name) = std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
    else {
        return false;
    };
    #[cfg(windows)]
    {
        let stem = match name.rsplit_once('.') {
            Some((stem, ext))
                if ["exe", "cmd", "bat", "ps1"]
                    .iter()
                    .any(|s| ext.eq_ignore_ascii_case(s)) =>
            {
                stem
            }
            _ => name,
        };
        tool.candidate_executables()
            .iter()
            .any(|s| stem.eq_ignore_ascii_case(s))
    }
    #[cfg(not(windows))]
    {
        tool.candidate_executables().contains(&name)
    }
}

/// Existing remote profiles must stay readable and removable. Never read
/// their credentials, even if an old row now claims a built-in adapter.
pub(crate) fn require_supported_executor(conn: &Connection, member: &str) -> AppResult<()> {
    let record: Option<(String, Option<String>, bool)> = conn
        .query_row(
            "SELECT m.kind,p.adapter,EXISTS(
                 SELECT 1 FROM connecter_provider_profiles WHERE member_id=m.id)
             FROM members m LEFT JOIN agent_profiles p ON p.member_id=m.id WHERE m.id=?1",
            [member],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some((kind, adapter, remote)) = record {
        if remote
            || adapter.is_some_and(|name| match kind.as_str() {
                "agent" => crate::adapters::AdapterKind::parse(&name).is_err(),
                "chatbot" => {
                    !matches!(name.as_str(), "chatbot" | "mock")
                        && !crate::adapters::chatbot::is_chatbot_adapter(&name)
                }
                _ => false,
            })
        {
            return Err(crate::adapters::RETIRED.into());
        }
    }
    Ok(())
}

pub(crate) const UNAVAILABLE: &str = "执行成员不可用，请检查配置并重新检测后再派发。";

pub(crate) fn require_available_executor(conn: &Connection, member: &str) -> AppResult<()> {
    crate::agents::availability::require(conn, member)
}

pub fn active_agent_ids(
    conn: &Connection,
    group_id: &str,
    mentions: &[String],
) -> AppResult<Vec<String>> {
    use std::collections::HashSet;
    let mut unique = HashSet::new();
    let mut agents = Vec::new();
    for member_id in mentions {
        if !unique.insert(member_id.clone()) {
            continue;
        }
        if member_is_default_responder_candidate(conn, group_id, member_id)? {
            agents.push(member_id.clone());
        }
    }
    Ok(agents)
}

/// Only visible, active agents and chatbots can receive ordinary messages,
/// whether addressed explicitly or through the group administrator.
pub fn member_is_default_responder_candidate(
    conn: &Connection,
    group_id: &str,
    member_id: &str,
) -> AppResult<bool> {
    let kind: Option<String> = conn
        .query_row(
            "SELECT kind FROM members WHERE id=?1 AND group_id=?2 AND is_active=1
               AND COALESCE(roster_hidden,0)=0",
            params![member_id, group_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if !matches!(kind.as_deref(), Some("agent") | Some("chatbot")) {
        return Ok(false);
    }
    require_available_executor(conn, member_id)?;
    Ok(!crate::groups::retirement::pending(conn, member_id)?)
}

/// Who should run for a new message.
/// - No @mentions → fall back to group admin **only if set** and admin is agent/chatbot.
/// - @ only users (or inactive) → no agents (admin must not speak).
/// - @ agent/chatbot → those agents only.
pub fn resolve_target_agent_ids(
    conn: &Connection,
    group_id: &str,
    admin_member_id: Option<&str>,
    mentions: &[String],
) -> AppResult<Vec<String>> {
    let mut agents = active_agent_ids(conn, group_id, mentions)?;
    if agents.is_empty() && mentions.is_empty() {
        if let Some(admin) = admin_member_id {
            if member_is_default_responder_candidate(conn, group_id, admin)? {
                agents.push(admin.to_string());
            }
        } else if group_id == crate::groups::guide::GROUP
            && crate::groups::guide::access(conn)? == Some(crate::groups::guide::Access::Chat)
        {
            // A ChatBot can reply in the guide without gaining admin privileges.
            let default_bot = conn
                .query_row(
                    "SELECT id FROM members WHERE group_id=?1 AND kind='chatbot' AND is_active=1
                 AND roster_hidden=0 ORDER BY created_at,id LIMIT 1",
                    [group_id],
                    |row| row.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(bot) = default_bot {
                require_available_executor(conn, &bot)?;
                agents.push(bot);
            }
        }
    }
    Ok(agents)
}

// === Legacy project management ===

pub(crate) const INVALID_PROJECT_LINKS: &str = "无权访问该项目或关联资源。";

// A pending invitation is a roster placeholder, not an assignee.
pub(crate) fn valid_feature_links(
    conn: &Connection,
    group: &str,
    member: Option<&str>,
    item: Option<&str>,
) -> AppResult<bool> {
    conn.prepare_cached(
        "SELECT (?2 IS NULL OR EXISTS(
            SELECT 1 FROM members WHERE id=?2 AND group_id=?1 AND is_active=1 AND roster_hidden=0
                AND (kind<>'user' OR EXISTS(SELECT 1 FROM users WHERE users.id=members.auth_user_id))))
         AND (?3 IS NULL OR EXISTS(
            SELECT 1 FROM roadmap_items WHERE id=?3 AND group_id=?1))",
    )
    .map_err(|e| e.to_string())?
    .query_row(params![group, member, item], |r| r.get(0))
    .map_err(|e| e.to_string())
}

pub(crate) enum ProjectResource<'a> {
    Group(&'a str),
    Item(&'a str),
    Feature(&'a str),
    Task(&'a str),
}

impl ProjectResource<'_> {
    pub(crate) fn group(&self, conn: &Connection) -> AppResult<String> {
        match *self {
            Self::Group(id) => Ok(id.into()),
            Self::Item(id) => conn
                .query_row(
                    "SELECT group_id FROM roadmap_items WHERE id=?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| INVALID_PROJECT_LINKS.to_owned()),
            Self::Feature(id) => {
                let (group, member, item): (String, Option<String>, Option<String>) = conn
                    .query_row(
                        "SELECT group_id,assignee_member_id,target_roadmap_item_id
                         FROM features WHERE id=?1",
                        [id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| INVALID_PROJECT_LINKS.to_owned())?;
                if !valid_feature_links(conn, &group, member.as_deref(), item.as_deref())? {
                    return Err(INVALID_PROJECT_LINKS.into());
                }
                Ok(group)
            }
            Self::Task(id) => {
                let feature: String = conn
                    .query_row(
                        "SELECT feature_id FROM feature_tasks WHERE id=?1",
                        [id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| INVALID_PROJECT_LINKS.to_owned())?;
                ProjectResource::Feature(&feature).group(conn)
            }
        }
    }
}

// Both desktop commands and Web requests can carry identifiers retained
// before archival. Resolve their actual parent under the same write lock as
// the change. Web already holds that lock while checking manager privileges.
fn edit_project_resource<T>(
    conn: &Connection,
    resource: ProjectResource<'_>,
    change: impl FnOnce(&str) -> AppResult<T>,
) -> AppResult<T> {
    edit_group_config(conn, || {
        let group = resource.group(conn)?;
        if group_archived(conn, &group)? {
            return Err(ARCHIVED_WORK.into());
        }
        change(&group)
    })
}

// === PM: Roadmap Items ===

pub fn roadmap_item_from_row(row: &Row<'_>) -> rusqlite::Result<RoadmapItem> {
    Ok(RoadmapItem {
        id: row.get(0)?,
        group_id: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        status: row.get(4)?,
        priority: row.get(5)?,
        target_date: row.get(6)?,
        sort_order: row.get(7)?,
        created_at: row.get(8)?,
    })
}

pub fn get_roadmap_items(conn: &Connection, group_id: &str) -> AppResult<Vec<RoadmapItem>> {
    let mut stmt = conn
         .prepare("SELECT id,group_id,title,description,status,priority,target_date,sort_order,created_at FROM roadmap_items WHERE group_id=?1 ORDER BY sort_order,created_at")
         .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id], roadmap_item_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn create_roadmap_item_db(
    conn: &Connection,
    input: &crate::models::CreateRoadmapItemInput,
) -> AppResult<RoadmapItem> {
    edit_project_resource(conn, ProjectResource::Group(&input.group_id), |_| {
        let item = RoadmapItem {
            id: id(),
            group_id: input.group_id.clone(),
            title: input.title.clone(),
            description: input.description.clone().unwrap_or_default(),
            status: input.status.clone().unwrap_or_else(|| "backlog".into()),
            priority: input.priority.clone().unwrap_or_else(|| "medium".into()),
            target_date: input.target_date.clone(),
            sort_order: 0,
            created_at: now(),
        };
        conn.execute(
             "INSERT INTO roadmap_items(id,group_id,title,description,status,priority,target_date,sort_order,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
             params![item.id, item.group_id, item.title, item.description, item.status, item.priority, item.target_date, item.sort_order, item.created_at],
         )
         .map_err(|e| e.to_string())?;
        Ok(item)
    })
}

pub fn update_roadmap_item_db(
    conn: &Connection,
    id: &str,
    input: &crate::models::UpdateRoadmapItemInput,
) -> AppResult<RoadmapItem> {
    edit_project_resource(conn, ProjectResource::Item(id), |_| {
        let orig: RoadmapItem = conn
             .query_row("SELECT id,group_id,title,description,status,priority,target_date,sort_order,created_at FROM roadmap_items WHERE id=?1", params![id], roadmap_item_from_row)
             .map_err(|e| format!("roadmap item not found: {e}"))?;
        let updated = RoadmapItem {
            title: input.title.clone().unwrap_or(orig.title),
            description: input.description.clone().unwrap_or(orig.description),
            status: input.status.clone().unwrap_or(orig.status),
            priority: input.priority.clone().unwrap_or(orig.priority),
            target_date: input.target_date.clone().or(orig.target_date),
            sort_order: input.sort_order.unwrap_or(orig.sort_order),
            ..orig
        };
        conn.execute(
             "UPDATE roadmap_items SET title=?1,description=?2,status=?3,priority=?4,target_date=?5,sort_order=?6 WHERE id=?7",
             params![updated.title, updated.description, updated.status, updated.priority, updated.target_date, updated.sort_order, id],
         )
         .map_err(|e| e.to_string())?;
        Ok(updated)
    })
}

pub fn delete_roadmap_item_db(conn: &Connection, id: &str) -> AppResult<()> {
    edit_project_resource(conn, ProjectResource::Item(id), |group| {
        // The FK uses ON DELETE SET NULL. A legacy mismatched link must
        // never let deleting a local item update a different group's feature.
        let foreign: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM features
                        WHERE target_roadmap_item_id=?1 AND group_id<>?2)",
                params![id, group],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if foreign {
            return Err(INVALID_PROJECT_LINKS.into());
        }
        conn.execute("DELETE FROM roadmap_items WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    })
}

// === PM: Features ===

pub fn feature_from_row(row: &Row<'_>) -> rusqlite::Result<Feature> {
    Ok(Feature {
        id: row.get(0)?,
        group_id: row.get(1)?,
        title: row.get(2)?,
        description: row.get(3)?,
        status: row.get(4)?,
        priority: row.get(5)?,
        area: row.get(6)?,
        assignee_member_id: row.get(7)?,
        target_roadmap_item_id: row.get(8)?,
        sort_order: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

pub fn get_features(conn: &Connection, group_id: &str) -> AppResult<Vec<Feature>> {
    let mut stmt = conn
         .prepare("SELECT id,group_id,title,description,status,priority,area,assignee_member_id,target_roadmap_item_id,sort_order,created_at,updated_at FROM features WHERE group_id=?1 ORDER BY sort_order,created_at")
         .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id], feature_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn create_feature_db(
    conn: &Connection,
    input: &crate::models::CreateFeatureInput,
) -> AppResult<Feature> {
    edit_project_resource(conn, ProjectResource::Group(&input.group_id), |group| {
        if !valid_feature_links(
            conn,
            group,
            input.assignee_member_id.as_deref(),
            input.target_roadmap_item_id.as_deref(),
        )? {
            return Err(INVALID_PROJECT_LINKS.into());
        }
        let now_ts = now();
        let feature = Feature {
            id: id(),
            group_id: input.group_id.clone(),
            title: input.title.clone(),
            description: input.description.clone().unwrap_or_default(),
            status: input.status.clone().unwrap_or_else(|| "backlog".into()),
            priority: input.priority.clone().unwrap_or_else(|| "medium".into()),
            area: input.area.clone().unwrap_or_default(),
            assignee_member_id: input.assignee_member_id.clone(),
            target_roadmap_item_id: input.target_roadmap_item_id.clone(),
            sort_order: 0,
            created_at: now_ts,
            updated_at: now_ts,
        };
        conn.execute(
             "INSERT INTO features(id,group_id,title,description,status,priority,area,assignee_member_id,target_roadmap_item_id,sort_order,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
             params![feature.id, feature.group_id, feature.title, feature.description, feature.status, feature.priority, feature.area, feature.assignee_member_id, feature.target_roadmap_item_id, feature.sort_order, feature.created_at, feature.updated_at],
         )
         .map_err(|e| e.to_string())?;
        Ok(feature)
    })
}

pub fn update_feature_db(
    conn: &Connection,
    id: &str,
    input: &crate::models::UpdateFeatureInput,
) -> AppResult<Feature> {
    edit_project_resource(conn, ProjectResource::Feature(id), |group| {
        if !valid_feature_links(
            conn,
            group,
            input.assignee_member_id.as_deref(),
            input.target_roadmap_item_id.as_deref(),
        )? {
            return Err(INVALID_PROJECT_LINKS.into());
        }
        let orig: Feature = conn
             .query_row("SELECT id,group_id,title,description,status,priority,area,assignee_member_id,target_roadmap_item_id,sort_order,created_at,updated_at FROM features WHERE id=?1", params![id], feature_from_row)
             .map_err(|e| format!("feature not found: {e}"))?;
        let updated = Feature {
            title: input.title.clone().unwrap_or(orig.title),
            description: input.description.clone().unwrap_or(orig.description),
            status: input.status.clone().unwrap_or(orig.status),
            priority: input.priority.clone().unwrap_or(orig.priority),
            area: input.area.clone().unwrap_or(orig.area),
            assignee_member_id: input.assignee_member_id.clone().or(orig.assignee_member_id),
            target_roadmap_item_id: input
                .target_roadmap_item_id
                .clone()
                .or(orig.target_roadmap_item_id),
            sort_order: input.sort_order.unwrap_or(orig.sort_order),
            updated_at: now(),
            ..orig
        };
        conn.execute(
             "UPDATE features SET title=?1,description=?2,status=?3,priority=?4,area=?5,assignee_member_id=?6,target_roadmap_item_id=?7,sort_order=?8,updated_at=?9 WHERE id=?10",
             params![updated.title, updated.description, updated.status, updated.priority, updated.area, updated.assignee_member_id, updated.target_roadmap_item_id, updated.sort_order, updated.updated_at, id],
         )
         .map_err(|e| e.to_string())?;
        Ok(updated)
    })
}

pub fn delete_feature_db(conn: &Connection, id: &str) -> AppResult<()> {
    edit_project_resource(conn, ProjectResource::Feature(id), |_| {
        conn.execute("DELETE FROM features WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    })
}

// === PM: Feature Tasks ===

pub fn feature_task_from_row(row: &Row<'_>) -> rusqlite::Result<FeatureTask> {
    Ok(FeatureTask {
        id: row.get(0)?,
        feature_id: row.get(1)?,
        title: row.get(2)?,
        done: row.get::<_, i64>(3)? != 0,
        sort_order: row.get(4)?,
        created_at: row.get(5)?,
    })
}

pub fn get_feature_tasks(conn: &Connection, feature_id: &str) -> AppResult<Vec<FeatureTask>> {
    let mut stmt = conn
         .prepare("SELECT id,feature_id,title,done,sort_order,created_at FROM feature_tasks WHERE feature_id=?1 ORDER BY sort_order,created_at")
         .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![feature_id], feature_task_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn create_feature_task_db(
    conn: &Connection,
    input: &crate::models::CreateFeatureTaskInput,
) -> AppResult<FeatureTask> {
    edit_project_resource(conn, ProjectResource::Feature(&input.feature_id), |_| {
        let task = FeatureTask {
            id: id(),
            feature_id: input.feature_id.clone(),
            title: input.title.clone(),
            done: false,
            sort_order: 0,
            created_at: now(),
        };
        conn.execute(
             "INSERT INTO feature_tasks(id,feature_id,title,done,sort_order,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
             params![task.id, task.feature_id, task.title, 0i64, task.sort_order, task.created_at],
         )
         .map_err(|e| e.to_string())?;
        Ok(task)
    })
}

pub fn update_feature_task_db(
    conn: &Connection,
    id: &str,
    input: &crate::models::UpdateFeatureTaskInput,
) -> AppResult<FeatureTask> {
    edit_project_resource(conn, ProjectResource::Task(id), |_| {
        let orig: FeatureTask = conn
            .query_row(
                "SELECT id,feature_id,title,done,sort_order,created_at FROM feature_tasks WHERE id=?1",
                params![id],
                feature_task_from_row,
            )
            .map_err(|e| format!("task not found: {e}"))?;
        let updated = FeatureTask {
            title: input.title.clone().unwrap_or(orig.title),
            done: input.done.unwrap_or(orig.done),
            sort_order: input.sort_order.unwrap_or(orig.sort_order),
            ..orig
        };
        conn.execute(
            "UPDATE feature_tasks SET title=?1,done=?2,sort_order=?3 WHERE id=?4",
            params![updated.title, updated.done as i64, updated.sort_order, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(updated)
    })
}

pub fn delete_feature_task_db(conn: &Connection, id: &str) -> AppResult<()> {
    edit_project_resource(conn, ProjectResource::Task(id), |_| {
        conn.execute("DELETE FROM feature_tasks WHERE id=?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    })
}

// === PM: Aggregated State ===

pub fn get_roadmap_state_db(
    conn: &Connection,
    group_id: &str,
) -> AppResult<crate::models::RoadmapState> {
    let features = get_features(conn, group_id)?;
    let all_task_ids: Vec<String> = features.iter().map(|f| f.id.clone()).collect();
    let mut all_tasks = Vec::new();
    for fid in &all_task_ids {
        all_tasks.extend(get_feature_tasks(conn, fid)?);
    }
    Ok(crate::models::RoadmapState {
        group_id: group_id.into(),
        items: get_roadmap_items(conn, group_id)?,
        features,
        tasks: all_tasks,
    })
}

// === Shared Memory: Experiences ===

pub(crate) fn insert_experience(
    conn: &Connection,
    group_id: &str,
    source_member_id: &str,
    title: &str,
    content: &str,
    tags: &str,
) -> AppResult<String> {
    let eid = id();
    let now_ts = now();
    conn.execute(
        "INSERT INTO experiences(id,group_id,source_member_id,title,content,tags,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![eid, group_id, source_member_id, title, content, tags, now_ts, now_ts],
    ).map_err(|e| e.to_string())?;
    Ok(eid)
}

pub(crate) const KNOWLEDGE_WRITE_DENIED: &str = "请在项目知识中向管理员 Agent 发送维护请求。";

// Keep old desktop command signatures compatible without accepting a
// caller-supplied identity as authority to maintain shared knowledge.
pub fn save_experience(
    _conn: &Connection,
    _group_id: &str,
    _source_member_id: &str,
    _title: &str,
    _content: &str,
    _tags: &str,
) -> AppResult<String> {
    Err(KNOWLEDGE_WRITE_DENIED.into())
}

pub fn query_experiences(
    conn: &Connection,
    group_id: &str,
    query: &str,
    limit: i64,
) -> AppResult<Vec<Experience>> {
    let limit = limit.clamp(1, 50);
    let pattern = format!("%{}%", query);
    let mut stmt = conn.prepare(
        "SELECT id,group_id,source_member_id,title,content,tags,created_at,updated_at FROM experiences WHERE group_id=?1 AND (content LIKE ?2 OR title LIKE ?3 OR tags LIKE ?4) ORDER BY created_at DESC LIMIT ?5"
    ).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id, pattern, pattern, pattern, limit], |r| {
            Ok(Experience {
                id: r.get(0)?,
                group_id: r.get(1)?,
                source_member_id: r.get(2)?,
                title: r.get(3)?,
                content: r.get(4)?,
                tags: r.get(5)?,
                created_at: r.get(6)?,
                updated_at: r.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut results = Vec::new();
    for row in rows {
        results.push(row.map_err(|e| e.to_string())?);
    }
    Ok(results)
}

pub fn delete_experience(_conn: &Connection, _id: &str) -> AppResult<bool> {
    Err(KNOWLEDGE_WRITE_DENIED.into())
}

/// 裁决处于 pending 审查的任务（人类批准/拒绝与调度器内部 Agent 裁决共用同一状态机）。
/// 返回是否真正发生了变更（只有 pending → approved/rejected 才算）。
pub fn set_run_review(
    conn: &Connection,
    run_id: &str,
    review: &str,
    status: &str,
) -> AppResult<bool> {
    edit_group_config(conn, || {
        require_run_writable(conn, run_id)?;
        let changed = conn
            .execute(
                "UPDATE task_runs SET review_status=?1, status=?2
                 WHERE id=?3 AND review_status='pending'",
                params![review, status, run_id],
            )
            .map_err(|e| e.to_string())?;
        Ok(changed > 0)
    })
}

fn feedback_counts(
    conn: &Connection,
    message_id: &str,
    member_id: &str,
) -> AppResult<(i64, i64, Option<String>)> {
    let up: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM message_feedback WHERE message_id=?1 AND vote='up'",
            params![message_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let down: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM message_feedback WHERE message_id=?1 AND vote='down'",
            params![message_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let mine: Option<String> = conn
        .query_row(
            "SELECT vote FROM message_feedback WHERE message_id=?1 AND member_id=?2",
            params![message_id, member_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok((up, down, mine))
}

/// 投票/取消投票：vote=Some("up"|"down") 覆盖；None 清除。返回聚合 (up, down, my_vote)。
pub fn vote_message(
    conn: &Connection,
    message_id: &str,
    member_id: &str,
    vote: Option<&str>,
) -> AppResult<(i64, i64, Option<String>)> {
    edit_group_config(conn, || {
        let archived: bool = conn
            .query_row(
                "SELECT COALESCE(g.archived,0) FROM messages msg
                 JOIN members m ON m.group_id=msg.group_id
                 JOIN groups g ON g.id=msg.group_id WHERE msg.id=?1 AND m.id=?2",
                params![message_id, member_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if archived {
            return Err(ARCHIVED_WORK.into());
        }
        match vote {
            Some(v) if v == "up" || v == "down" => {
                conn.execute(
                    "INSERT INTO message_feedback(message_id,member_id,vote,created_at) VALUES(?1,?2,?3,?4)
                     ON CONFLICT(message_id,member_id) DO UPDATE SET vote=?3, created_at=?4",
                    params![message_id, member_id, v, now()],
                ).map_err(|e| e.to_string())?;
            }
            _ => {
                conn.execute(
                    "DELETE FROM message_feedback WHERE message_id=?1 AND member_id=?2",
                    params![message_id, member_id],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        feedback_counts(conn, message_id, member_id)
    })
}

/// 读取反馈聚合（不写）。
pub fn get_message_feedback(
    conn: &Connection,
    message_id: &str,
    member_id: &str,
) -> AppResult<(i64, i64, Option<String>)> {
    feedback_counts(conn, message_id, member_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_task_default_preserves_existing_deadlines() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        assert_eq!(
            get_settings_from(&conn).unwrap().run_timeout_seconds,
            86_400
        );
        for seconds in [900, 3600, 172_800] {
            conn.execute(
                "UPDATE app_settings SET value=?1 WHERE key='run_timeout_seconds'",
                [seconds.to_string()],
            )
            .unwrap();
            init_db(file.path()).unwrap();
            assert_eq!(
                get_settings_from(&conn).unwrap().run_timeout_seconds,
                seconds
            );
        }
    }

    #[test]
    fn message_feedback_vote_toggles_and_counts() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.', 'u',NULL,1)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('u','g','user','u','#000','',1,1,'')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('a','g','agent','a','#000','',1,1,'')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO messages VALUES('m','g','u',NULL,'x','completed',1)",
            [],
        )
        .unwrap();

        let (up, down, mine) = vote_message(&conn, "m", "u", Some("up")).unwrap();
        assert_eq!((up, down), (1, 0));
        assert_eq!(mine.as_deref(), Some("up"));

        // 同用户切到 down：up 归零
        let (up2, down2, mine2) = vote_message(&conn, "m", "u", Some("down")).unwrap();
        assert_eq!((up2, down2), (0, 1));
        assert_eq!(mine2.as_deref(), Some("down"));

        // 另一用户查看：聚合 1 down，my_vote None
        let (up3, down3, mine3) = get_message_feedback(&conn, "m", "a").unwrap();
        assert_eq!((up3, down3), (0, 1));
        assert_eq!(mine3, None);

        // 取消表决：清空
        let (up4, down4, mine4) = vote_message(&conn, "m", "u", None).unwrap();
        assert_eq!((up4, down4), (0, 0));
        assert_eq!(mine4, None);
    }

    #[test]
    fn retained_knowledge_requires_a_readable_persisted_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite3");
        let db = open_db(&path).unwrap();
        let text = "已审核的项目记录";
        let stored = encrypt_retained_knowledge(&db, text).unwrap();
        drop(db);
        let key_path = path.with_extension("key");
        let key = std::fs::read(&key_path).unwrap().try_into().unwrap();
        assert_eq!(decrypt_with_key(&stored, &key).unwrap(), text);
        let db = open_db(&path).unwrap();
        std::fs::write(&key_path, b"broken").unwrap();
        assert!(encrypt_retained_knowledge(&db, text).is_err());
        assert_eq!(std::fs::read(key_path).unwrap(), b"broken");
    }

    #[test]
    fn secret_encrypt_roundtrip_and_legacy_passthrough() {
        // 1) 纯函数进退
        let plain = "sk-test-abcdef1234567890";
        let enc = encrypt_secret(plain).unwrap();
        assert!(enc.starts_with("v1:"), "落库应为加密格式");
        assert_eq!(decrypt_secret(&enc).unwrap(), plain);
        // 密文不可含明文
        assert!(!enc.contains(plain));

        // 2) 旧明文直通（存量兼容）
        assert_eq!(
            decrypt_secret("sk-legacy-plain").unwrap(),
            "sk-legacy-plain"
        );

        // 3) 经 set/get 全链路（真实表）
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.','u',NULL,1)", []).unwrap();
        conn.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('a','g','agent','a','#000','',1,1,'')", []).unwrap();
        conn.execute("INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at) VALUES('a','mock',NULL,'ready',1)", []).unwrap();
        set_member_api_key(&conn, "a", Some("sk-real-99887766")).unwrap();
        // 落库原始值为 v1 密文
        let stored: String = conn
            .query_row(
                "SELECT api_key FROM agent_profiles WHERE member_id='a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(stored.starts_with("v1:"));
        // 读回解出原文
        assert_eq!(
            get_agent_api_key(&conn, "a").unwrap().as_deref(),
            Some("sk-real-99887766")
        );
        // 清空
        set_member_api_key(&conn, "a", None).unwrap();
        assert!(get_agent_api_key(&conn, "a").unwrap().is_none());
    }

    #[test]
    fn connecter_provider_profile_is_encrypted_cascades_and_anchors_dispatch() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.','u',NULL,1)", []).unwrap();
        conn.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('u','g','user','u','#000','',1,1,'')", []).unwrap();
        conn.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('a','g','agent','a','#000','',1,1,'')", []).unwrap();
        conn.execute("INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at) VALUES('a','connecter-remote',NULL,'unknown',1)", []).unwrap();
        conn.execute("INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES('m','g','u',NULL,'x','completed',1)", []).unwrap();
        conn.execute("INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at) VALUES('r','g','m','a',0,'running',1)", []).unwrap();

        // Reproduce an existing installation without exposing a production
        // endpoint for registering, loading or cancelling remote dispatches.
        conn.execute(
            "INSERT INTO connecter_provider_profiles VALUES
             ('a','https://connecter.example',?1,'wp:canary:g','runner:a','canary',1,1)",
            [encrypt_secret("service-secret-123").unwrap()],
        )
        .unwrap();
        conn.execute(
            "UPDATE task_runs SET provider_dispatch_id='dispatch-1' WHERE id='r'",
            [],
        )
        .unwrap();
        let stored: String = conn
            .query_row(
                "SELECT bearer_token FROM connecter_provider_profiles WHERE member_id='a'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(stored.starts_with("v1:"));
        assert!(!stored.contains("service-secret-123"));
        assert_eq!(decrypt_secret(&stored).unwrap(), "service-secret-123");
        assert!(cancel_run_in_tx(&conn, "r").unwrap().is_some());
        assert_eq!(
            get_task_run_provider_dispatch_id(&conn, "r")
                .unwrap()
                .as_deref(),
            Some("dispatch-1")
        );
        assert!(require_supported_executor(&conn, "a").is_err());

        conn.execute("DELETE FROM task_runs WHERE id='r'", [])
            .unwrap();
        conn.execute("DELETE FROM members WHERE id='a'", [])
            .unwrap();
        let profile_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM connecter_provider_profiles WHERE member_id='a'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(profile_count, 0);
    }

    #[test]
    fn cancel_and_retry_service_functions() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.','u',NULL,1)", []).unwrap();
        conn.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('u','g','user','u','#000','',1,1,'')", []).unwrap();
        conn.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('a','g','agent','a','#000','',1,1,'')", []).unwrap();
        conn.execute(
            "INSERT INTO messages VALUES('m','g','u',NULL,'x','completed',1)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,created_at) VALUES('r','g','m','a',NULL,0,'running',1)", []).unwrap();

        // cancel：running → cancelled，返回 group/输出
        let info = cancel_run(&conn, "r").unwrap().unwrap();
        assert_eq!(info.group_id, "g");
        let status: String = conn
            .query_row("SELECT status FROM task_runs WHERE id='r'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(status, "cancelled");
        // 已取消 → None（幂等）
        assert!(cancel_run(&conn, "r").unwrap().is_none());

        // retry：重开新 run
        let (new_id, group_id) = retry_run(&conn, "r").unwrap().unwrap();
        assert_eq!(group_id, "g");
        assert_ne!(new_id, "r");
        let new_status: String = conn
            .query_row(
                "SELECT status FROM task_runs WHERE id=?1",
                params![new_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(new_status, "queued");
        // 不存在 → None
        assert!(retry_run(&conn, "no-such").unwrap().is_none());
    }

    #[test]
    fn run_phase_timeline_projected_from_run_events() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.', 'u',NULL,1)",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('u','g','user','u','#000','',1,1,'')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('a','g','agent','a','#000','',1,1,'')",
            [],
        ).unwrap();
        conn.execute(
            "INSERT INTO messages VALUES('m','g','u',NULL,'x','completed',1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,created_at) VALUES('r','g','m','a',NULL,0,'running',1)",
            [],
        ).unwrap();

        set_run_phase(&conn, "r", "starting").unwrap();
        set_run_phase(&conn, "r", "streaming").unwrap();
        let phases = list_run_phases(&conn, "r").unwrap();
        assert_eq!(phases.len(), 2);
        assert_eq!(phases[0].phase, "starting");
        assert_eq!(phases[1].phase, "streaming");
        assert!(phases[0].created_at <= phases[1].created_at);
    }

    #[test]
    fn set_run_review_only_resolves_pending() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.', 'u',NULL,1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('u','g','user','u','#000','',1,1,'')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('a','g','agent','a','#000','',1,1,'')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at,cli_session_id) VALUES('a','mock',NULL,'unknown',1,NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages VALUES('m','g','u',NULL,'x','completed',1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,output_message_id,error_message,review_status,reviewer_member_id,created_at,started_at,completed_at) VALUES('r','g','m','a',NULL,0,'awaiting_review',NULL,NULL,'pending',NULL,1,NULL,NULL)",
            [],
        )
        .unwrap();

        // 批准 pending → 持久化
        assert!(set_run_review(&conn, "r", "approved", "completed").unwrap());
        let (review, status): (String, String) = conn
            .query_row(
                "SELECT review_status,status FROM task_runs WHERE id='r'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(review, "approved");
        assert_eq!(status, "completed");

        // 已裁决 → 二次调用为空操作
        assert!(!set_run_review(&conn, "r", "rejected", "changes_requested").unwrap());
    }

    #[test]
    fn database_interrupts_legacy_running_attempts_after_restart() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.', 'u',NULL,1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('u','g','user','u','#000','',1,1,'')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('a','g','agent','a','#000','',1,1,'')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at,cli_session_id) VALUES('a','mock',NULL,'unknown',1,NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages VALUES('m','g','u',NULL,'x','completed',1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at) VALUES('r','g','m','a',0,'running',1)",
            [],
        )
        .unwrap();
        drop(conn);
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        let status: String = conn
            .query_row("SELECT status FROM task_runs WHERE id='r'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let phase: Option<String> = conn
            .query_row("SELECT phase FROM task_runs WHERE id='r'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "interrupted");
        assert_eq!(phase.as_deref(), Some("interrupted"));
    }

    #[test]
    fn scoped_user_only_sees_linked_group() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        let ts = now();
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('u1','alice','x',?1,0)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g1','G1','.','m-owner',NULL,?1)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g2','G2','.','m-owner2',NULL,?1)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,auth_user_id) VALUES('m1','g1','user','Alice','#000','',1,?1,'u1')",
            params![ts],
        )
        .unwrap();
        assert!(user_can_access_group(&conn, "u1", "g1").unwrap());
        assert!(!user_can_access_group(&conn, "u1", "g2").unwrap());
        let visible = get_groups_for_user(&conn, "u1").unwrap();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "g1");
        assert!(is_admin_user(&conn, "seed-user-root").unwrap());
    }

    #[test]
    fn list_joinable_and_link_existing_user() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        let ts = now();
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('u1','alice','x',?1,0)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('u2','bob','x',?1,0)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g1','G1','.','m-owner',NULL,?1)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,auth_user_id) VALUES('m1','g1','user','Alice','#000','',1,?1,'u1')",
            params![ts],
        )
        .unwrap();

        let joinable = list_joinable_users(&conn, "g1").unwrap();
        assert!(joinable.iter().any(|u| u.username == "bob"));
        assert!(!joinable.iter().any(|u| u.username == "alice"));

        let linked = resolve_user_member_auth_id(&conn, "g1", Some("u2"), None, None).unwrap();
        assert_eq!(linked, "u2");
        let err = resolve_user_member_auth_id(&conn, "g1", Some("u1"), None, None).unwrap_err();
        assert!(err.contains("已是本群"));
        let taken =
            resolve_user_member_auth_id(&conn, "g1", None, Some("alice"), Some("pw")).unwrap_err();
        assert!(taken.contains("已被占用"));
    }

    #[test]
    fn archived_group_rejects_purging_inactive_member_until_restored() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,archived)
               VALUES('arch','G','.','owner',1,1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
               VALUES('gone','arch','user','Former','','',0,1);",
        )
        .unwrap();
        assert!(
            hard_delete_member_as(&conn, "arch", "gone", "seed-user-root")
                .unwrap_err()
                .contains("归档")
        );
        assert_eq!(get_member(&conn, "gone").unwrap().display_name, "Former");
        set_group_archived(&conn, "arch", false).unwrap();
        assert!(hard_delete_member_as(&conn, "arch", "gone", "unknown")
            .unwrap_err()
            .contains("管理员"));
        hard_delete_member_as(&conn, "arch", "gone", "seed-user-root").unwrap();
        assert!(get_member(&conn, "gone").is_err());
    }

    #[test]
    fn group_state_never_mixes_running_with_later_pending_failure() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        let writer = open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
               VALUES('g','g','.','u',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
               VALUES('u','g','user','u','','',1,1),('a','g','agent','a','','',1,1);
             INSERT INTO messages VALUES('m','g','u',NULL,'input','completed',1);
             INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at)
               VALUES('r','g','m','a',0,'running',1);",
        )
        .unwrap();
        insert_run_event(&conn, "r", "user_dispatch", "{}").unwrap();
        let view = group_state_with_queue(&conn, "g", |reader, group| {
            let tx = writer.unchecked_transaction().unwrap();
            tx.execute("UPDATE task_runs SET status='failed' WHERE id='r'", [])
                .unwrap();
            insert_run_event(&tx, "r", "queue_pending", "{}").unwrap();
            tx.commit().unwrap();
            crate::groups::queue::snapshot(reader, group)
        })
        .unwrap();
        assert_eq!(view.runs[0].status, "running");
        assert!(view.queue.pending.is_empty());
        let next = group_state(&conn, "g").unwrap();
        assert_eq!(next.runs[0].status, "failed");
        assert_eq!(next.queue.pending.len(), 1);
    }

    #[test]
    fn messages_hot_window_and_before_cursor() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.','u',NULL,1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,tags) VALUES('u','g','user','u','#000','',1,1,'')",
            [],
        )
        .unwrap();
        for i in 1..=15 {
            conn.execute(
                "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES(?1,'g','u',NULL,?2,'completed',?3)",
                params![format!("m{i}"), format!("c{i}"), i * 10],
            )
            .unwrap();
        }
        let recent = get_messages_recent(&conn, "g", 5).unwrap();
        assert_eq!(recent.len(), 5);
        assert_eq!(recent.first().unwrap().id, "m11");
        assert_eq!(recent.last().unwrap().id, "m15");
        let older =
            get_messages_before(&conn, "g", recent[0].created_at, &recent[0].id, 3).unwrap();
        assert_eq!(older.len(), 3);
        assert_eq!(older.last().unwrap().id, "m10");
        let state = group_state(&conn, "g").unwrap();
        assert_eq!(state.messages_total, 15);
        assert!(!state.messages_has_more); // 15 < HOT 100
        assert_eq!(state.messages.len(), 15);
    }

    #[test]
    fn resolve_target_agents_skips_admin_when_only_user_mentioned() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        let ts = now();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.','u','admin',?1)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at) VALUES('u','g','user','Owner','#000','',1,?1)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at) VALUES('guest','g','user','Guest','#000','',1,?1)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at) VALUES('admin','g','agent','Admin','#000','',1,?1)",
            params![ts],
        )
        .unwrap();
        // No mentions → admin fallback
        let no_mention = resolve_target_agent_ids(&conn, "g", Some("admin"), &[]).unwrap();
        assert_eq!(no_mention, vec!["admin".to_string()]);
        // Unset admin → no default responder
        let no_admin = resolve_target_agent_ids(&conn, "g", None, &[]).unwrap();
        assert!(no_admin.is_empty());
        // @user only → no agent
        let user_only =
            resolve_target_agent_ids(&conn, "g", Some("admin"), &["guest".into()]).unwrap();
        assert!(user_only.is_empty());
        // @agent → that agent
        let agent_hit =
            resolve_target_agent_ids(&conn, "g", Some("admin"), &["admin".into()]).unwrap();
        assert_eq!(agent_hit, vec!["admin".to_string()]);
    }

    #[test]
    fn resolve_target_chatbot_admin_is_default_responder() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        let ts = now();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind) VALUES('g','g','.','u','bot',?1,'chat')",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at) VALUES('u','g','user','Owner','#000','',1,?1)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at) VALUES('bot','g','chatbot','Cat','#000','',1,?1)",
            params![ts],
        )
        .unwrap();
        assert!(member_is_default_responder_candidate(&conn, "g", "bot").unwrap());
        let ids = resolve_target_agent_ids(&conn, "g", Some("bot"), &[]).unwrap();
        assert_eq!(ids, vec!["bot".to_string()]);
        // user cannot be default responder even if listed as admin
        let skip_user = resolve_target_agent_ids(&conn, "g", Some("u"), &[]).unwrap();
        assert!(skip_user.is_empty());
    }

    #[test]
    fn unread_counts_after_cursor_excludes_own() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        // Fixed timeline (avoid wall-clock races with mark_group_read's now()).
        let join_at = 1_000_000_i64;
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('u1','alice','x',?1,0)",
            params![join_at],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g','g','.','m1',NULL,?1)",
            params![join_at],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,auth_user_id) VALUES('m1','g','user','Alice','#000','',1,?1,'u1')",
            params![join_at],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at) VALUES('bot','g','chatbot','Bot','#000','',1,?1)",
            params![join_at],
        )
        .unwrap();
        // before mark: baseline = member created_at → later messages count
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES('m-own','g','m1',NULL,'me','completed',?1)",
            params![join_at + 10],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES('m-bot','g','bot',NULL,'hi','completed',?1)",
            params![join_at + 20],
        )
        .unwrap();
        assert_eq!(count_group_unread(&conn, "u1", "g").unwrap(), 1);
        // Pin cursor after existing messages (do not depend on wall clock).
        conn.execute(
            "INSERT INTO group_read_cursors(user_id, group_id, last_read_at) VALUES('u1','g',?1)",
            params![join_at + 50],
        )
        .unwrap();
        assert_eq!(count_group_unread(&conn, "u1", "g").unwrap(), 0);
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES('m-bot2','g','bot',NULL,'again','completed',?1)",
            params![join_at + 100],
        )
        .unwrap();
        assert_eq!(count_group_unread(&conn, "u1", "g").unwrap(), 1);
    }

    #[test]
    fn chat_context_summary_roundtrip_and_messages_after() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        let ts = now();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind) VALUES('g','g','.','u',NULL,?1,'chat')",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at) VALUES('u','g','user','u','#000','',1,?1)",
            params![ts],
        )
        .unwrap();
        for i in 1..=5 {
            conn.execute(
                "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES(?1,'g','u',NULL,?2,'completed',?3)",
                params![format!("m{i}"), format!("c{i}"), i * 10],
            )
            .unwrap();
        }
        upsert_chat_context_summary(&conn, "g", "摘要A", 30).unwrap();
        let s = get_chat_context_summary(&conn, "g").unwrap().unwrap();
        assert_eq!(s.summary_text, "摘要A");
        assert_eq!(s.through_created_at, 30);
        let after = get_messages_after_created_at(&conn, "g", 30, 10).unwrap();
        assert_eq!(after.len(), 2);
        assert_eq!(after[0].id, "m4");
    }

    #[test]
    fn seed_group_is_system_and_not_deletable() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        let seed = get_group(&conn, "seed-group-ohmyworkpanel").unwrap();
        assert!(seed.is_system);
        let err = assert_group_deletable(&conn, "seed-group-ohmyworkpanel").unwrap_err();
        assert!(err.contains("不可删除"));
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,is_system) VALUES('g2','g2','.','u',NULL,1,0)",
            [],
        )
        .unwrap();
        assert!(assert_group_deletable(&conn, "g2").is_ok());
    }

    #[test]
    fn invite_create_preview_accept_and_hard_delete() {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        let ts = now();
        conn.execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('u2','bob','x',?1,0)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES('g1','InviteG','.','m-owner',NULL,?1)",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,auth_user_id) VALUES('m-owner','g1','user','Owner','#000','',1,?1,'seed-user-root')",
            params![ts],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,auth_user_id) VALUES('m-pending','g1','user','Guest','#000','',1,?1,NULL)",
            params![ts],
        )
        .unwrap();
        let invite = create_group_invite(&conn, "g1", "m-pending", Some("seed-user-root")).unwrap();
        let preview = preview_invite(&conn, &invite.token).unwrap();
        assert!(preview.valid);
        assert_eq!(preview.group_name, "InviteG");
        let member = get_member(&conn, "m-pending").unwrap();
        assert!(member.invite_pending);
        let joined = accept_invite(&conn, &invite.token, "u2").unwrap();
        assert_eq!(joined.auth_user_id.as_deref(), Some("u2"));
        assert!(!joined.invite_pending);
        assert!(user_can_access_group(&conn, "u2", "g1").unwrap());
        assert!(!preview_invite(&conn, &invite.token).unwrap().valid);

        // Pending-free hard delete with no history → row gone.
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at) VALUES('m-tmp','g1','user','Tmp','#000','',0,?1)",
            params![ts],
        )
        .unwrap();
        hard_delete_member(&conn, "g1", "m-tmp").unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM members WHERE id='m-tmp'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(n, 0);

        // With message history → roster_hidden.
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES('msg1','g1','m-pending',NULL,'hi','completed',?1)",
            params![ts],
        )
        .unwrap();
        hard_delete_member(&conn, "g1", "m-pending").unwrap();
        let hidden: i64 = conn
            .query_row(
                "SELECT roster_hidden FROM members WHERE id='m-pending'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hidden, 1);
        assert!(get_members(&conn, "g1")
            .unwrap()
            .iter()
            .all(|m| m.id != "m-pending"));
        assert!(!user_can_access_group(&conn, "u2", "g1").unwrap());
    }
}

#[cfg(test)]
mod archived_project {
    use super::*;
    use serde_json::json;

    fn project() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        let conn = open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,group_kind,created_at,archived)
             VALUES('g','Archived','.','owner','project',1,1),('live','Active','.','other','project',1,0);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
             VALUES('a','g','agent','Agent','','',1);
             INSERT INTO roadmap_items(id,group_id,title,created_at)
             VALUES('r','g','Plan',1),('r2','live','Current',1);
             INSERT INTO features(id,group_id,title,assignee_member_id,target_roadmap_item_id,created_at,updated_at)
             VALUES('f','g','Feature','a','r',1,1),('live-f','live','Live',NULL,'r2',1,1);
             INSERT INTO feature_tasks(id,feature_id,title,created_at)
             VALUES('t','f','Task',1),('live-t','live-f','Other task',1);"
        ).unwrap();
        (file, conn)
    }

    fn input<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> T {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn archived_project_rejects_all_nine_desktop_writes_and_preserves_history() {
        let (_file, c) = project();
        let create = || json!({"groupId":"g","title":"Late"});
        let change = || json!({"groupId":"live","title":"Changed"});
        let before = json!(get_roadmap_state_db(&c, "g").unwrap());
        let results = [
            create_roadmap_item_db(&c, &input(create())).map(|_| ()),
            create_feature_db(&c, &input(create())).map(|_| ()),
            create_feature_task_db(&c, &input(json!({"featureId":"f","title":"New"}))).map(|_| ()),
            update_roadmap_item_db(&c, "r", &input(change())).map(|_| ()),
            update_feature_db(&c, "f", &input(change())).map(|_| ()),
            update_feature_task_db(&c, "t", &input(change())).map(|_| ()),
            delete_feature_task_db(&c, "t"),
            delete_feature_db(&c, "f"),
            delete_roadmap_item_db(&c, "r"),
        ];
        assert!(
            results
                .iter()
                .all(|r| r.as_ref().err().map(String::as_str) == Some(ARCHIVED_WORK)),
            "{results:?}"
        );
        assert_eq!(before, json!(get_roadmap_state_db(&c, "g").unwrap()));
        c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
            .unwrap();
        assert_eq!(
            update_feature_task_db(&c, "t", &input(change()))
                .unwrap()
                .title,
            "Changed"
        );
    }

    #[test]
    fn archived_project_foreign_links_never_change_another_group_by_cascade() {
        let (_file, c) = project();
        c.execute(
            "UPDATE features SET target_roadmap_item_id='r2' WHERE id='f'",
            [],
        )
        .unwrap();
        assert!(delete_roadmap_item_db(&c, "r2").is_err());
        assert_eq!(
            get_features(&c, "g").unwrap()[0]
                .target_roadmap_item_id
                .as_deref(),
            Some("r2")
        );
        assert_eq!(get_roadmap_items(&c, "live").unwrap().len(), 1);
    }

    #[test]
    fn archived_project_refuses_new_and_stale_mismatched_parents() {
        let (_file, c) = project();
        for link in [
            json!({"targetRoadmapItemId":"r"}),
            json!({"assigneeMemberId":"a"}),
        ] {
            let mut create = link.clone();
            create["groupId"] = json!("live");
            create["title"] = json!("New");
            assert!(create_feature_db(&c, &input(create)).is_err());
            assert!(update_feature_db(&c, "live-f", &input(link)).is_err());
        }
        c.execute(
            "UPDATE features SET target_roadmap_item_id='r' WHERE id='live-f'",
            [],
        )
        .unwrap();
        let change = || json!({"title":"Changed", "featureId":"live-f","targetRoadmapItemId":"r2"});
        assert!(create_feature_task_db(&c, &input(change())).is_err());
        assert!(update_feature_task_db(&c, "live-t", &input(change())).is_err());
        assert!(delete_feature_task_db(&c, "live-t").is_err());
        assert!(update_feature_db(&c, "live-f", &input(change())).is_err());
        assert!(delete_feature_db(&c, "live-f").is_err());
        assert_eq!(
            get_feature_tasks(&c, "live-f").unwrap()[0].title,
            "Other task"
        );
    }
}
