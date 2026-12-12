//! Server-side eligibility for project roles. The UI sends ordered names only.
use super::guide;
use crate::adapters::{manifest, runner, AdapterKind};
use crate::db::{self, AppResult};
use crate::models::PresetRole;
use rusqlite::{params, Connection};

pub(crate) fn available(conn: &Connection, web: bool) -> AppResult<Vec<PresetRole>> {
    available_with(conn, web, |kind| {
        if web {
            manifest::candidates(kind.as_str()).is_ok_and(|names| runner::has_tool(&names))
        } else {
            kind.candidate_executables()
                .iter()
                .any(|name| crate::adapters::find_executable_on_path(name).is_some())
        }
    })
}

pub(crate) fn is_project_cli(kind: AdapterKind) -> bool {
    matches!(
        kind,
        AdapterKind::Codex
            | AdapterKind::ClaudeCode
            | AdapterKind::Cursor
            | AdapterKind::OpenCode
            | AdapterKind::Dsh
    )
}

fn available_with(
    conn: &Connection,
    web: bool,
    installed: impl Fn(AdapterKind) -> bool,
) -> AppResult<Vec<PresetRole>> {
    let guided = !web && guide::access(conn)?.is_some();
    let mut roles = Vec::new();
    for role in db::get_preset_roles(conn)? {
        let Ok(kind) = AdapterKind::parse(&role.adapter) else {
            continue;
        };
        if !is_project_cli(kind) || !installed(kind) {
            continue;
        }
        if guided && !conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM members m JOIN agent_profiles p ON p.member_id=m.id
             WHERE m.group_id=?1 AND m.kind='agent' AND m.is_active=1 AND m.roster_hidden=0
             AND p.system_locked=0 AND p.adapter=?2)",
            params![guide::GROUP,role.adapter],|row|row.get::<_,bool>(0)
        ).map_err(|e|e.to_string())? {continue;}
        roles.push(role);
    }
    Ok(roles)
}

/// Only inherit an explicitly configured desktop Codex profile. Never share
/// unrelated groups' credentials, executable paths, sessions or workspaces.
pub(crate) fn copy_desktop_config(
    conn: &Connection,
    adapter: &str,
    member_id: &str,
) -> AppResult<()> {
    if adapter != "codex" || guide::access(conn)? != Some(guide::Access::Project) {
        return Ok(());
    }
    let saved=conn.execute(
        "UPDATE agent_profiles SET (api_key,api_url,model)=
         (SELECT api_key,api_url,model FROM agent_profiles WHERE member_id='seed-member-codex' AND adapter='codex')
         WHERE member_id=?1 AND adapter='codex' AND system_locked=0",
        [member_id],
    ).map_err(|e|e.to_string())?;
    if saved != 1 {
        return Err("无法关联桌面 Codex 配置。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::desktop;

    #[test]
    fn catalog_includes_all_five_cli_tools_and_no_system_role() {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        let roles = available_with(&conn, true, |_| true).unwrap();
        assert_eq!(
            roles.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            [
                "Codex",
                "Claude Code",
                "OpenCode",
                "Cursor Agent",
                "DeepSeek Harness"
            ]
        );
        assert!(available_with(&conn, true, |_| false).unwrap().is_empty());
    }

    #[test]
    fn new_desktop_uses_confirmed_installed_intersection_and_preserves_codex_settings() {
        let file = tempfile::NamedTempFile::new().unwrap();
        desktop::initialize(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        desktop::create_admin(&mut conn, "alice", "test-local-passphrase").unwrap();
        let detected = ["codex".into(), "claude".into(), "cursor".into()];
        guide::set_confirmed(&mut conn, "claude", true, &detected).unwrap();
        db::set_member_model(&conn, "seed-member-codex", Some("test-model")).unwrap();
        db::set_member_api_url(
            &conn,
            "seed-member-codex",
            Some("https://example.invalid/v1"),
        )
        .unwrap();
        db::set_member_api_key(&conn, "seed-member-codex", Some("synthetic-key")).unwrap();
        desktop::finish_with(&conn, &detected).unwrap();
        let roles = available_with(&conn, false, |_| true).unwrap();
        assert_eq!(
            roles.iter().map(|r| r.adapter.as_str()).collect::<Vec<_>>(),
            ["codex", "claude-code"]
        );
        assert_eq!(
            available_with(&conn, false, |kind| kind != AdapterKind::Codex).unwrap()[0].name,
            "Claude Code"
        );
        conn.execute_batch("INSERT INTO groups(id,name,owner_member_id,workspace_path,created_at) VALUES('p','Project','u','/test',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES('a','p','agent','Codex','','',1);
        INSERT INTO agent_profiles(member_id,adapter,updated_at) VALUES('a','codex',1);").unwrap();
        copy_desktop_config(&conn, "codex", "a").unwrap();
        assert_eq!(
            db::get_agent_api_key(&conn, "a").unwrap().as_deref(),
            Some("synthetic-key")
        );
        assert_eq!(
            db::get_agent_api_url(&conn, "a").unwrap().as_deref(),
            Some("https://example.invalid/v1")
        );
        assert_eq!(
            db::get_member(&conn, "a").unwrap().model.as_deref(),
            Some("test-model")
        );
    }
}
