use crate::db::{self, AppResult};
use rusqlite::{params, Connection};
use serde::Serialize;

pub(crate) const GROUP: &str = "seed-group-ohmyworkpanel";
const ACCESS: &str = "desktop_guide_access";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    Empty,
    Chat,
    Project,
}

pub(crate) fn access(conn: &Connection) -> AppResult<Option<Access>> {
    match db::get_setting_str(conn, ACCESS)?.as_deref() {
        None => Ok(None),
        Some("empty") => Ok(Some(Access::Empty)),
        Some("chat") => Ok(Some(Access::Chat)),
        Some("project") => Ok(Some(Access::Project)),
        _ => Err("引导群状态损坏，请检查本地数据。".into()),
    }
}

// Keep stable IDs across resume so model settings, encrypted keys and message authors survive.
const CLIS: [(&str, &str, &str); 5] = [
    ("codex", "seed-member-codex", "Codex"),
    ("claude", "guide-claude", "Claude Code"),
    ("cursor", "seed-member-cursor", "Cursor Agent"),
    ("opencode", "guide-opencode", "OpenCode"),
    ("dsh", "guide-dsh", "DeepSeek Harness"),
];
const CONFIRMED: &str = "desktop_confirmed_clis";

pub(crate) fn confirmed(conn: &Connection) -> AppResult<Vec<String>> {
    db::get_setting_str(conn, CONFIRMED)?
        .map(|s| serde_json::from_str(&s).map_err(|_| "无法读取登录确认记录。".to_string()))
        .unwrap_or_else(|| Ok(vec![]))
}

#[cfg(any(feature = "gui", test))]
pub(crate) fn set_confirmed(
    conn: &mut Connection,
    cli: &str,
    value: bool,
    detected: &[String],
) -> AppResult<()> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    crate::agents::desktop_setup::require_environment(&tx)?;
    if !CLIS.iter().any(|(name, _, _)| *name == cli)
        || (value && !detected.iter().any(|n| n == cli))
    {
        return Err("请先检测并安装对应的 CLI。".into());
    }
    let mut names = confirmed(&tx)?;
    names.retain(|n| n != cli);
    if value {
        names.push(cli.to_string());
    }
    db::set_setting_str(
        &tx,
        CONFIRMED,
        &serde_json::to_string(&names).map_err(|e| e.to_string())?,
    )?;
    tx.commit().map_err(|e| e.to_string())
}

pub(crate) fn codex_key_set(conn: &Connection) -> AppResult<bool> {
    readable_key(conn, CLIS[0].1)
}

// A lost machine key must not prevent skipping setup. Preserve the unreadable
// encrypted value until the owner explicitly replaces it. Propagate SQL errors.
fn readable_key(conn: &Connection, id: &str) -> AppResult<bool> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT (SELECT api_key FROM agent_profiles WHERE member_id=?1)",
            [id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(stored.is_some_and(|s| db::decrypt_secret(&s).is_ok_and(|k| !k.trim().is_empty())))
}

/// Called inside the same write transaction as the transition to Ready.
/// Only the fresh desktop wizard can opt a database into guide semantics.
pub(crate) fn populate(conn: &rusqlite::Transaction<'_>, detected: &[String]) -> AppResult<()> {
    let confirmed = confirmed(conn)?;
    let key = codex_key_set(conn)?;
    // Hide dormant seed profiles, including the privileged bootstrap harness. Never
    // reuse a system-locked profile as a participant in a tutorial conversation.
    conn.execute(
        "UPDATE members SET is_active=0,roster_hidden=1 WHERE group_id=?1 AND kind IN ('agent','chatbot')",
        [GROUP],
    )
    .map_err(|e| e.to_string())?;
    let mut active = Vec::new();
    for (cli, id, label) in CLIS {
        let adapter = if cli == "claude" { "claude-code" } else { cli };
        if !detected.iter().any(|n| n == cli)
            || !(confirmed.iter().any(|n| n == cli) || (adapter == "codex" && key))
        {
            continue;
        }
        conn.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
             SELECT ?1,?2,'agent',?3,avatar_color,'帮助新用户了解面板',1,?4 FROM members WHERE id='seed-member-owner-root' AND group_id=?2
             ON CONFLICT(id) DO NOTHING",params![id,GROUP,label,db::now()]).map_err(|e|e.to_string())?;
        conn.execute("INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES(?1,?2,'unknown',?3)
            ON CONFLICT(member_id) DO NOTHING",params![id,adapter,db::now()]).map_err(|e|e.to_string())?;
        let n=conn.execute("UPDATE members SET is_active=1,roster_hidden=0,display_name=?3,role_description='帮助新用户了解面板'
            WHERE id=?1 AND group_id=?2 AND kind='agent' AND EXISTS(
            SELECT 1 FROM agent_profiles WHERE member_id=?1 AND adapter=?4 AND system_locked=0)",params![id,GROUP,label,adapter]).map_err(|e|e.to_string())?;
        if n != 1 {
            return Err("无法更新引导成员。".into());
        }
        active.push((id, label));
    }
    let has_cli = !active.is_empty();
    for (id, label) in [
        ("seed-chatbot-deepseek", "DeepSeek ChatBot"),
        ("seed-chatbot-opencode-go", "OpenCode Go ChatBot"),
    ] {
        if readable_key(conn, id)? {
            let changed=conn.execute(
                "UPDATE members SET is_active=1,roster_hidden=0 WHERE id=?1 AND group_id=?2 AND kind='chatbot'",
                params![id,GROUP],
            ).map_err(|e|e.to_string())?;
            if changed != 1 {
                return Err("无法更新引导群的 ChatBot。".into());
            }
            active.push((id, label));
        }
    }
    let level = if has_cli {
        "project"
    } else if active.is_empty() {
        "empty"
    } else {
        "chat"
    };
    db::set_setting_str(conn, ACCESS, level)?;
    let first = active.first().filter(|_| has_cli).map(|(id, _)| *id);
    if conn.execute("UPDATE groups SET name='新手引导群',group_kind='chat',workspace_path='',admin_member_id=?1,archived=0
        WHERE id=?2 AND is_system=1",params![first,GROUP]).map_err(|e|e.to_string())?!=1 {
        return Err("无法初始化引导群。".into());
    }
    if let Some((sender, label)) = active.first() {
        let welcome=format!("欢迎来到 ohMyWorkPanel！这里是新手引导群，不关联本地项目。\n先试试发送「@{label} 介绍一下你能做什么」。\n协作示例：先请一位 Agent 梳理需求，再请另一位复核。跨对话时请先交接。\n配置可用的 CLI 后，点击工作空间旁的 ＋ 创建项目群，选择项目目录和团队。");
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
             VALUES('desktop-guide-welcome',?1,?2,?3,'completed',?4) ON CONFLICT(id) DO NOTHING",
            params![GROUP, sender, welcome, db::now()],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::desktop;

    fn setup(path: &std::path::Path) -> Connection {
        desktop::initialize(path).unwrap();
        let mut conn = db::open_db(path).unwrap();
        desktop::create_admin(&mut conn, "alice", "test-local-passphrase").unwrap();
        conn
    }

    #[test]
    fn completed_guide_rejects_archive_deletion_and_member_changes_across_restart() {
        use crate::groups::{admin, deletion, lifecycle};

        let file = tempfile::NamedTempFile::new().unwrap();
        let mut c = setup(file.path());
        let installed: [String; 2] = ["claude".into(), "dsh".into()];
        for cli in &installed {
            set_confirmed(&mut c, cli, true, &installed).unwrap();
        }
        desktop::finish_with(&c, &installed).unwrap();
        let original = db::group_state(&c, GROUP).unwrap();
        assert_eq!(original.members.len(), 3);
        assert_eq!(original.messages.len(), 1);
        assert_eq!(
            original.group.admin_member_id.as_deref(),
            Some("guide-claude")
        );

        assert!(matches!(
            lifecycle::preview(&mut c, None, GROUP, true),
            Err(lifecycle::Error::Denied)
        ));
        assert!(matches!(
            lifecycle::apply(&c, None, GROUP, true, None),
            Err(lifecycle::Error::Denied)
        ));
        assert!(matches!(
            deletion::preview(&mut c, None, GROUP),
            Err(deletion::Error::Denied)
        ));
        assert!(matches!(
            deletion::apply(&mut c, None, GROUP, &original.group.name, ""),
            Err(deletion::Error::Denied)
        ));
        assert!(admin::set(&c, GROUP, Some("guide-dsh")).is_err());
        {
            let tx = c.transaction().unwrap();
            assert!(admin::require_open(&tx, GROUP).is_err());
            assert!(admin::deactivate(&tx, GROUP, "guide-dsh").is_err());
            tx.commit().unwrap();
        }
        assert!(db::hard_delete_member(&c, GROUP, "guide-dsh").is_err());
        drop(c);
        desktop::initialize(file.path()).unwrap();
        let c = db::open_db(file.path()).unwrap();
        let after = db::group_state(&c, GROUP).unwrap();
        assert!(!after.group.archived);
        assert!(after.group.workspace_path.is_empty());
        assert_eq!(after.group.admin_member_id, original.group.admin_member_id);
        let roster = |items: &[crate::models::Member]| {
            items
                .iter()
                .map(|m| (m.id.clone(), m.display_name.clone(), m.is_active))
                .collect::<Vec<_>>()
        };
        assert_eq!(roster(&after.members), roster(&original.members));
        assert_eq!(after.messages.len(), 1);
        assert_eq!(after.messages[0].id, original.messages[0].id);
        assert_eq!(after.messages[0].content, original.messages[0].content);
        assert!(after.runs.is_empty());
    }

    #[test]
    fn unreadable_keys_allow_skip_without_erasing_saved_credentials() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut conn = setup(file.path());
        let pending = crate::agents::desktop_setup::Pending::default();
        let preview=pending.preview(&conn,r#"{"schemaVersion":1,"agents":[{"adapter":"chatbot-deepseek","apiKey":"synthetic-bot"}]}"#).unwrap();
        let token = serde_json::from_value(serde_json::to_value(preview).unwrap()["token"].clone())
            .unwrap();
        pending.confirm(&mut conn, token).unwrap();
        conn.execute("UPDATE agent_profiles SET api_key='v1:damaged:invalid' WHERE member_id IN ('seed-member-codex','seed-chatbot-deepseek')",[]).unwrap();
        desktop::finish_with(&conn, &["codex".into()]).unwrap();
        assert_eq!(access(&conn).unwrap(), Some(Access::Empty));
        desktop::resume(&conn).unwrap();
        set_confirmed(&mut conn, "claude", true, &["claude".into()]).unwrap();
        desktop::finish_with(&conn, &["claude".into()]).unwrap();
        assert_eq!(db::get_members(&conn, GROUP).unwrap().len(), 2);
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM agent_profiles WHERE api_key='v1:damaged:invalid'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            2
        );
    }

    #[test]
    fn every_confirmed_tool_resolves_to_an_executable_adapter() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut conn = setup(file.path());
        let installed = CLIS.map(|(cli, _, _)| cli.to_string());
        for cli in &installed {
            set_confirmed(&mut conn, cli, true, &installed).unwrap();
        }
        desktop::finish_with(&conn, &installed).unwrap();
        let members = db::get_members(&conn, GROUP).unwrap();
        assert_eq!(members.len(), 1 + installed.len());
        let auth =
            crate::adapters::codex::Auth::for_member(&conn, "seed-member-codex", false).unwrap();
        let args = auth.args("hello", None).unwrap();
        assert_eq!(args, ["exec", "--json", "--skip-git-repo-check", "hello"]);
        assert!(matches!(auth, crate::adapters::codex::Auth::Native));
        assert!(matches!(
            crate::adapters::codex::Auth::for_member(&conn, "seed-member-codex", true).unwrap(),
            crate::adapters::codex::Auth::Legacy(None)
        ));
        for member in members.iter().filter(|m| m.kind == "agent") {
            let name = member.adapter.as_deref().unwrap();
            crate::adapters::AdapterKind::parse(name).unwrap();
        }
    }

    #[test]
    fn no_agent_means_empty_workbench_even_after_restart() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let conn = setup(file.path());
        desktop::finish_with(&conn, &["claude".into()]).unwrap();
        assert!(
            db::get_groups(&conn).unwrap().is_empty(),
            "BR-017: the fixed development group was exposed"
        );
        assert!(db::group_state(&conn, GROUP).is_err());
        drop(conn);
        desktop::initialize(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        assert_eq!(access(&conn).unwrap(), Some(Access::Empty));
        assert!(db::get_groups(&conn).unwrap().is_empty());
        assert!(db::get_group(&conn, GROUP).is_err());
    }

    #[test]
    fn confirmed_installed_clis_survive_restart_without_seed_or_welcome_duplication() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut conn = setup(file.path());
        let installed = [
            "claude".into(),
            "opencode".into(),
            "dsh".into(),
            "cursor".into(),
        ];
        assert!(set_confirmed(&mut conn, "codex", true, &installed).is_err());
        assert!(set_confirmed(&mut conn, "mock", true, &["mock".into()]).is_err());
        for name in &installed {
            set_confirmed(&mut conn, name, true, &installed).unwrap();
        }
        set_confirmed(&mut conn, "cursor", false, &installed).unwrap();
        // An executable removed before finishing cannot be counted as ready.
        drop(conn);
        desktop::initialize(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        assert_eq!(confirmed(&conn).unwrap(), ["claude", "opencode", "dsh"]);
        let ready =
            desktop::finish_with(&conn, &["claude".into(), "cursor".into(), "dsh".into()]).unwrap();
        assert_eq!(
            serde_json::to_value(ready).unwrap()["guideAccess"],
            "project"
        );
        assert!(desktop::resume(&conn).is_err());
        drop(conn);
        desktop::initialize(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        let state = db::group_state(&conn, GROUP).unwrap();
        assert_eq!(state.group.group_kind, "chat");
        assert_eq!(state.group.workspace_path, "");
        assert_eq!(state.group.admin_member_id.as_deref(), Some("guide-claude"));
        assert_eq!(state.members.len(), 3);
        assert!(state
            .members
            .iter()
            .any(|m| m.id == "guide-dsh" && !m.system_locked));
        assert_eq!(state.messages.len(), 1);
        assert!(state.messages[0].content.contains("@Claude Code"));
        assert!(state.runs.is_empty());
        assert!(db::assert_group_deletable(&conn, GROUP).is_err());
        assert!(db::set_group_archived(&conn, GROUP, true).is_err());
        assert!(db::update_group_workspace(&conn, GROUP, ".").is_err());
        assert!(db::set_member_workspace(&conn, "guide-claude", ".").is_err());
        assert!(db::hard_delete_member(&conn, GROUP, "guide-dsh").is_err());
        assert!(db::create_group_invite(&conn, GROUP, "guide-dsh", None).is_err());
        assert_eq!(
            db::resolve_target_agent_ids(&conn, GROUP, state.group.admin_member_id.as_deref(), &[])
                .unwrap(),
            ["guide-claude"]
        );
    }

    #[test]
    fn resume_empty_then_chatbot_then_codex_preserves_history_and_keys() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut conn = setup(file.path());
        db::set_member_api_key(&conn, "seed-member-codex", Some("synthetic-codex")).unwrap();
        desktop::finish_with(&conn, &[]).unwrap();
        assert_eq!(access(&conn).unwrap(), Some(Access::Empty));
        desktop::resume(&conn).unwrap();
        let pending = crate::agents::desktop_setup::Pending::default();
        let preview=pending.preview(&conn,r#"{"schemaVersion":1,"agents":[{"adapter":"chatbot-deepseek","apiKey":"synthetic-bot"}]}"#).unwrap();
        let token = serde_json::from_value(serde_json::to_value(preview).unwrap()["token"].clone())
            .unwrap();
        pending.confirm(&mut conn, token).unwrap();
        desktop::finish_with(&conn, &["claude".into()]).unwrap();
        assert_eq!(access(&conn).unwrap(), Some(Access::Chat));
        let state = db::group_state(&conn, GROUP).unwrap();
        assert_eq!(state.members.len(), 2);
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.messages[0].sender_member_id, "seed-chatbot-deepseek");
        assert!(
            state.group.admin_member_id.is_none(),
            "BR-296: ChatBot is a responder, not an administrator"
        );
        assert_eq!(
            db::resolve_target_agent_ids(&conn, GROUP, None, &[]).unwrap(),
            ["seed-chatbot-deepseek"]
        );
        desktop::resume(&conn).unwrap();
        desktop::finish_with(&conn, &["codex".into()]).unwrap();
        assert_eq!(access(&conn).unwrap(), Some(Access::Project));
        let next = db::group_state(&conn, GROUP).unwrap();
        assert_eq!(next.members.len(), 3);
        assert_eq!(next.messages.len(), 1);
        assert_eq!(next.messages[0].id, state.messages[0].id);
        assert_eq!(
            next.group.admin_member_id.as_deref(),
            Some("seed-member-codex")
        );
        assert_eq!(
            db::get_agent_api_key(&conn, "seed-member-codex")
                .unwrap()
                .as_deref(),
            Some("synthetic-codex")
        );
        assert_eq!(
            db::get_agent_api_key(&conn, "seed-chatbot-deepseek")
                .unwrap()
                .as_deref(),
            Some("synthetic-bot")
        );
    }

    #[test]
    fn failed_welcome_rolls_back_guide_and_setup_progress() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let mut conn = setup(file.path());
        let tools = ["cursor".into()];
        set_confirmed(&mut conn, "cursor", true, &tools).unwrap();
        conn.execute_batch("CREATE TRIGGER fail_welcome BEFORE INSERT ON messages BEGIN SELECT RAISE(ABORT,'fail'); END;").unwrap();
        assert!(desktop::finish_with(&conn, &tools).is_err());
        assert!(matches!(
            desktop::startup(&conn).unwrap(),
            desktop::Startup::Environment { .. }
        ));
        assert_eq!(access(&conn).unwrap(), None);
        conn.execute_batch("DROP TRIGGER fail_welcome").unwrap();
        desktop::finish_with(&conn, &tools).unwrap();
        assert_eq!(db::group_state(&conn, GROUP).unwrap().members.len(), 2);
    }
}
