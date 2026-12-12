//! First-run configuration has no file, process or remote-provider import privileges.
//! The Web bundle importer intentionally has different semantics.
use crate::accounts::desktop::{self, Startup};
use crate::db::{self, AppResult};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use uuid::Uuid;

const GROUP: &str = "seed-group-ohmyworkpanel";

pub(crate) fn require_environment(conn: &Connection) -> AppResult<()> {
    if matches!(desktop::startup(conn)?, Startup::Environment { .. }) {
        Ok(())
    } else {
        Err("当前不在环境初始化步骤。".into())
    }
}

pub(crate) fn check_install(conn: &Connection, cli: &str) -> AppResult<()> {
    require_environment(conn)?;
    match cli {
        "codex" | "claude" | "cursor" | "opencode" | "dsh" => Ok(()),
        _ => Err("不支持安装此工具。".into()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bundle {
    schema_version: u32,
    codex: Option<Settings>,
    #[serde(default)]
    agents: Vec<Profile>,
}

#[derive(Deserialize)]
struct Profile {
    adapter: String,
    #[serde(flatten)]
    settings: Settings,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    enabled: Option<bool>,
    api_key: Option<String>,
    model: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    adapter: &'static str,
    id: &'static str,
    label: &'static str,
}

const CODEX: Target = Target {
    adapter: "codex",
    id: "seed-member-codex",
    label: "Codex",
};
const TARGETS: [Target; 3] = [
    CODEX,
    Target {
        adapter: "chatbot-deepseek",
        id: "seed-chatbot-deepseek",
        label: "DeepSeek ChatBot",
    },
    Target {
        adapter: "chatbot-opencode-go",
        id: "seed-chatbot-opencode-go",
        label: "OpenCode Go ChatBot",
    },
];

struct Change {
    target: Target,
    endpoint: Option<String>,
    key: Option<String>,
    model: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Summary {
    label: &'static str,
    model: Option<String>,
    replaces_key: bool,
    endpoint: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Preview {
    token: Uuid,
    changes: Vec<Summary>,
}

fn clean(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn parse(raw: &str) -> AppResult<Vec<Change>> {
    if raw.len() > 1024 * 1024 {
        return Err("配置文件不能超过 1 MiB。".into());
    }
    let bundle: Bundle = serde_json::from_str(raw)
        .map_err(|_| "配置格式无效，请选择面板导出的 JSON。".to_string())?;
    if bundle.schema_version != 1 {
        return Err("仅支持 schemaVersion 为 1 的配置。".into());
    }
    let mut changes: Vec<Change> = Vec::new();
    let codex = bundle.codex.map(|settings| Profile {
        adapter: "codex".into(),
        settings,
    });
    for Profile { adapter, settings } in codex.into_iter().chain(bundle.agents) {
        let Some(&target) = TARGETS.iter().find(|t| t.adapter == adapter) else {
            continue;
        };
        if settings.enabled == Some(false) {
            continue;
        }
        let key = clean(settings.api_key);
        let model = clean(settings.model).filter(|m| m != "default");
        if key.is_none() && model.is_none() {
            continue;
        }
        if key.as_ref().is_some_and(|k| {
            k.len() > 4096 || k.contains('*') || !k.bytes().all(|b| b.is_ascii_graphic())
        }) {
            return Err("密钥无效或已脱敏，请填写完整的 API Key。".into());
        }
        if model.as_ref().is_some_and(|m| {
            m.len() > 128
                || !m
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._/:".contains(&b))
        }) {
            return Err("模型名称无效。".into());
        }
        if let Some(change) = changes.iter_mut().find(|c| c.target == target) {
            if (change.key.is_some() && key.is_some() && change.key != key)
                || (change.model.is_some() && model.is_some() && change.model != model)
            {
                return Err(format!("{} 存在多份不同配置，请仅保留一份。", target.label));
            }
            if key.is_some() {
                change.key = key;
            }
            if model.is_some() {
                change.model = model;
            }
        } else {
            changes.push(Change {
                target,
                key,
                model,
                endpoint: None,
            });
        }
    }
    if changes.is_empty() {
        return Err("未找到可导入的 Codex 或 ChatBot 配置。".into());
    }
    Ok(changes)
}

fn check_target(conn: &Connection, change: &Change) -> AppResult<bool> {
    let target = change.target;
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM members WHERE id=?1)",
            [target.id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if exists {
        let valid: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM members m JOIN agent_profiles p ON m.id=p.member_id
             WHERE m.id=?1 AND m.group_id=?2 AND p.adapter=?3 AND p.system_locked=0
             AND (p.adapter='codex' OR COALESCE(p.api_url,'')='') AND COALESCE(p.executable_path,'')='')",
                params![target.id, GROUP, target.adapter],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !valid {
            return Err("目标成员已修改或锁定，无法应用配置。".into());
        }
    } else if target == CODEX {
        return Err("未找到预置 Codex 成员。".into());
    }
    if target != CODEX
        && change.key.is_none()
        && (!exists || db::get_agent_api_key(conn, target.id)?.is_none())
    {
        return Err(format!("{} 需要 API Key。", target.label));
    }
    Ok(exists)
}

fn endpoint(conn: &Connection, change: &Change) -> AppResult<Option<String>> {
    if change.target != CODEX {
        return crate::adapters::chatbot::provider_base_url(change.target.adapter)
            .map(|url| Some(url.to_string()));
    }
    let stored = clean(db::get_agent_api_url(conn, CODEX.id)?);
    if change.key.is_none() && !crate::groups::guide::codex_key_set(conn)? {
        return Ok(None);
    }
    let configured = clean(std::env::var("OHMYWORKPANEL_CODEX_BASE_URL").ok());
    let url = stored.or(configured).unwrap_or_else(|| {
        if change.key.is_some() {
            "https://api.openai.com/v1".into()
        } else {
            crate::adapters::codex::DEFAULT_BASE_URL.into()
        }
    });
    crate::adapters::codex::validate_destination(&url)?;
    Ok(Some(url))
}

fn apply(conn: &Connection, change: Change) -> AppResult<()> {
    let target = change.target;
    if endpoint(conn, &change)? != change.endpoint {
        return Err("目标服务地址已更改，请重新预览。".into());
    }
    if !check_target(conn, &change)? {
        let now = db::now();
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
             SELECT ?1,?2,'chatbot',?3,avatar_color,'ChatBot',1,?4 FROM members WHERE id=?5 AND group_id=?2",
            params![target.id,GROUP,target.label,now,CODEX.id]).map_err(|e|e.to_string())?;
        conn.execute(
            "INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at,warm_status,model)
             VALUES(?1,?2,'ready',?3,'cold',?4)",
            params![target.id,target.adapter,now,crate::adapters::chatbot::CHATBOT_MODEL]).map_err(|e|e.to_string())?;
    }
    if let Some(key) = change.key {
        if target == CODEX {
            db::set_member_api_url(conn, target.id, change.endpoint.as_deref())?;
        }
        db::set_member_api_key(conn, target.id, Some(&key))?;
    }
    if let Some(model) = change.model {
        db::set_member_model(conn, target.id, Some(&model))?;
    }
    Ok(())
}

// Keep only one reviewed plan in memory. A replacement, cancel or restart invalidates its token.
#[derive(Default)]
pub(crate) struct Pending(Mutex<Option<(Uuid, Vec<Change>)>>);

impl Pending {
    pub(crate) fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    pub(crate) fn preview(&self, conn: &Connection, raw: &str) -> AppResult<Preview> {
        let mut pending = self.0.lock().map_err(|_| "预览不可用。".to_string())?;
        *pending = None;
        require_environment(conn)?;
        let mut plan = parse(raw)?;
        let mut changes = Vec::new();
        for change in &mut plan {
            check_target(conn, change)?;
            change.endpoint = endpoint(conn, change)?;
            changes.push(Summary {
                label: change.target.label,
                model: change.model.clone(),
                replaces_key: change.key.is_some(),
                endpoint: change.endpoint.clone(),
            });
        }
        let token = Uuid::new_v4();
        *pending = Some((token, plan));
        Ok(Preview { token, changes })
    }

    pub(crate) fn confirm(&self, conn: &mut Connection, token: Uuid) -> AppResult<()> {
        let (_, plan) = self
            .0
            .lock()
            .map_err(|_| "预览不可用。".to_string())?
            .take()
            .filter(|(id, _)| *id == token)
            .ok_or_else(|| "预览已失效，请重新选择配置。".to_string())?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        require_environment(&tx)?;
        for change in plan {
            apply(&tx, change)?;
        }
        tx.commit().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = r#"{"schemaVersion":1,"codex":{"apiKey":"synthetic-codex","model":"model-a"},
      "files":{"../outside":"ignore"},"autoInstall":["cursor"],"agents":[
      {"adapter":"claude","apiKey":"ignore"},
      {"adapter":"chatbot-deepseek","memberId":"seed-member-codex","executable":"ignore","apiKey":"synthetic-bot","apiUrl":"https://ignored.invalid"}]}"#;

    #[test]
    fn preview_is_bound_to_one_confirmation_and_only_local_profiles() {
        let file = tempfile::NamedTempFile::new().unwrap();
        desktop::initialize(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        let pending = Pending::default();
        assert!(pending.preview(&conn, RAW).is_err());
        assert!(check_install(&conn, "codex").is_err());
        desktop::create_admin(&mut conn, "alice", "test-local-passphrase").unwrap();
        for cli in ["codex", "claude", "opencode", "cursor", "dsh"] {
            check_install(&conn, cli).unwrap();
            assert!(crate::agent_config::install_spec(cli).is_some());
        }
        assert!(check_install(&conn, "codex --other").is_err());
        let first = pending.preview(&conn, RAW).unwrap();
        assert_eq!(first.changes.len(), 2);
        let view = serde_json::to_value(&first).unwrap();
        assert!(
            view["changes"][0]["endpoint"].as_str().is_some(),
            "missing destination in Codex preview"
        );
        let json = serde_json::to_string(&first).unwrap();
        assert!(!json.contains("synthetic") && !json.contains("ignore"));
        assert!(db::get_agent_api_key(&conn, CODEX.id).unwrap().is_none());
        pending.clear();
        assert!(pending.confirm(&mut conn, first.token).is_err());
        let token = pending.preview(&conn, RAW).unwrap().token;
        pending.confirm(&mut conn, token).unwrap();
        assert!(pending.confirm(&mut conn, token).is_err());
        drop(conn);
        desktop::initialize(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        for (id, expected) in [
            (CODEX.id, "synthetic-codex"),
            (TARGETS[1].id, "synthetic-bot"),
        ] {
            let encrypted:String=conn.query_row("SELECT api_key FROM agent_profiles WHERE member_id=?1 AND executable_path IS NULL",[id],|r|r.get(0)).unwrap();
            let url = db::get_agent_api_url(&conn, id).unwrap();
            if id == CODEX.id {
                assert_eq!(url.as_deref(), view["changes"][0]["endpoint"].as_str());
            } else {
                assert!(url.is_none());
            }
            assert!(encrypted.starts_with("v1:") && !encrypted.contains(expected));
            assert_eq!(
                db::get_agent_api_key(&conn, id).unwrap().as_deref(),
                Some(expected)
            );
        }
        let token = pending
            .preview(&conn, r#"{"schemaVersion":1,"codex":{"model":"model-b"}}"#)
            .unwrap()
            .token;
        pending.confirm(&mut conn, token).unwrap();
        assert_eq!(
            db::get_agent_api_key(&conn, CODEX.id).unwrap().as_deref(),
            Some("synthetic-codex")
        );
        let token = pending.preview(&conn, RAW).unwrap().token;
        desktop::finish_with(&conn, &[]).unwrap();
        assert!(pending.confirm(&mut conn, token).is_err());
        assert!(pending.preview(&conn, RAW).is_err());
        assert!(check_install(&conn, "codex").is_err());
    }

    #[test]
    fn explicit_codex_destination_is_reviewed_and_bound_to_execution() {
        let file = tempfile::NamedTempFile::new().unwrap();
        desktop::initialize(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        desktop::create_admin(&mut conn, "alice", "test-local-passphrase").unwrap();
        let pending = Pending::default();
        let raw = r#"{"schemaVersion":1,"codex":{"apiKey":"synthetic-secret","baseUrl":"https://ignored.invalid/v1","model":"gpt-5"}}"#;
        let url = "https://trusted.invalid/v1";
        db::set_member_api_url(&conn, CODEX.id, Some(url)).unwrap();
        let first = pending.preview(&conn, raw).unwrap();
        assert_eq!(first.changes[0].endpoint.as_deref(), Some(url));
        db::set_member_api_url(&conn, CODEX.id, Some("https://changed.invalid/v1")).unwrap();
        assert!(pending.confirm(&mut conn, first.token).is_err());
        assert!(db::get_agent_api_key(&conn, CODEX.id).unwrap().is_none());
        db::set_member_api_url(&conn, CODEX.id, Some("https://private@invalid.test/v1")).unwrap();
        assert!(pending.preview(&conn, raw).is_err());
        db::set_member_api_url(&conn, CODEX.id, Some(url)).unwrap();
        let token = pending.preview(&conn, raw).unwrap().token;
        pending.confirm(&mut conn, token).unwrap();
        desktop::finish_with(&conn, &["codex".into()]).unwrap();
        let auth = crate::adapters::codex::Auth::for_member(&conn, CODEX.id, false).unwrap();
        let args = auth.args("hello", Some("gpt-5")).unwrap();
        assert!(args.iter().any(|a| a.contains(url)));
        assert!(args.iter().any(|a| a == "gpt-5"));
        assert!(!args
            .iter()
            .any(|a| a.contains("synthetic-secret") || a.contains("ignored.invalid")));
        assert!(
            matches!(auth,crate::adapters::codex::Auth::Panel{key,..} if key=="synthetic-secret")
        );
    }

    #[test]
    fn invalid_or_replaced_previews_and_failed_writes_leave_no_partial_config() {
        let file = tempfile::NamedTempFile::new().unwrap();
        desktop::initialize(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        desktop::create_admin(&mut conn, "alice", "test-local-passphrase").unwrap();
        let pending = Pending::default();
        let old = pending.preview(&conn, RAW).unwrap();
        for invalid in [
            "not-json",
            "{}",
            r#"{"schemaVersion":2}"#,
            r#"{"schemaVersion":1,"files":{"a":"b"}}"#,
            r#"{"schemaVersion":1,"codex":{"apiKey":"abcd******efgh"}}"#,
            r#"{"schemaVersion":1,"agents":[{"adapter":"chatbot-opencode-go","model":"m"}]}"#,
            r#"{"schemaVersion":1,"codex":{"apiKey":"first"},"agents":[{"adapter":"codex","apiKey":"second"}]}"#,
        ] {
            assert!(pending.preview(&conn, invalid).is_err());
        }
        assert!(pending.confirm(&mut conn, old.token).is_err());
        let token = pending.preview(&conn, RAW).unwrap().token;
        conn.execute_batch("CREATE TRIGGER rollback_test BEFORE INSERT ON members WHEN NEW.kind='chatbot' BEGIN SELECT RAISE(ABORT,'fail'); END;").unwrap();
        assert!(pending.confirm(&mut conn, token).is_err());
        assert!(db::get_agent_api_key(&conn, CODEX.id).unwrap().is_none());
        conn.execute(
            "UPDATE agent_profiles SET system_locked=1 WHERE member_id=?1",
            [CODEX.id],
        )
        .unwrap();
        assert!(pending.preview(&conn, RAW).is_err());
    }
}
