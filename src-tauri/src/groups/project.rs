//! Shared desktop and Web creation. Resolve requested names against the live
//! server-side catalog, never against caller-supplied executables or member IDs.
use super::team;
use crate::db::{self, AppResult};
use crate::models::{CreateGroupInput, GroupState, PresetRole};
use rusqlite::{params, Connection, TransactionBehavior};
use std::collections::HashSet;

#[derive(Debug)]
pub(crate) enum CreateError {
    Invalid(String),
    Denied(String),
    Storage(String),
}

impl From<rusqlite::Error> for CreateError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

pub(crate) fn create(
    conn: &mut Connection,
    input: CreateGroupInput,
    web_user: Option<&str>,
) -> Result<GroupState, CreateError> {
    create_with(conn, input, web_user, team::available)
}

fn create_with(
    conn: &mut Connection,
    input: CreateGroupInput,
    web_user: Option<&str>,
    available: impl FnOnce(&Connection, bool) -> AppResult<Vec<PresetRole>>,
) -> Result<GroupState, CreateError> {
    use CreateError::{Denied, Invalid, Storage};
    let chat = input.group_kind.as_deref().map(str::trim) == Some("chat");
    let kind = if chat { "chat" } else { "project" };
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some(user) = web_user {
        db::require_admin(&tx, user).map_err(Denied)?;
    }
    #[cfg(any(feature = "gui", test))]
    if web_user.is_none() {
        super::guide_access::require_create(&tx, kind).map_err(Denied)?;
    }

    let name = input.name.trim();
    let owner_name = input.owner_name.trim();
    if name.is_empty() || owner_name.is_empty() {
        return Err(Invalid("群名称和群主名称不能为空。".into()));
    }
    let workspace = if chat {
        String::new()
    } else {
        crate::fs_browse::resolve_server_dir(&input.workspace_path)
            .map_err(Invalid)?
            .to_string_lossy()
            .into_owned()
    };

    let selected = input.preset_roles.unwrap_or_default();
    if !chat && selected.is_empty() {
        return Err(Invalid(
            "项目群至少需要一位可用的 CLI Agent 担任管理员。".into(),
        ));
    }
    let roles = if selected.is_empty() {
        Vec::new()
    } else {
        available(&tx, web_user.is_some()).map_err(Storage)?
    };
    let mut seen = HashSet::new();
    let mut members = Vec::new();
    for requested in &selected {
        let label = requested.trim();
        if !seen.insert(label) {
            return Err(Invalid("不能重复选择同一个 Agent。".into()));
        }
        let role = roles
            .iter()
            .find(|r| r.name == label)
            .ok_or_else(|| Invalid("所选 Agent 不可用，请重新选择团队。".into()))?;
        members.push((db::id(), role));
    }

    // The locked bootstrap profile is created separately and can never be the
    // project's first administrator. Ordinary chats have no default responder.
    let admin = if chat {
        None
    } else {
        members.first().map(|(id, _)| id.as_str())
    };
    let group_id = db::id();
    let owner_id = db::id();
    let created_at = db::now();
    tx.execute(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind,archived)
         VALUES(?1,?2,?3,?4,?5,?6,?7,0)",
        params![group_id, name, workspace, owner_id, admin, created_at, kind],
    )?;
    tx.execute(
        "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,auth_user_id)
         VALUES(?1,?2,'user',?3,'#5167f6','群主',1,?4,?5)",
        params![owner_id, group_id, owner_name, created_at, web_user.unwrap_or("seed-user-root")],
    )?;

    // get_members uses insertion order to break ties at the same millisecond.
    for (member_id, role) in members {
        tx.execute(
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
             VALUES(?1,?2,'agent',?3,?4,?5,1,?6)",
            params![member_id, group_id, role.name, role.avatar_color, role.role_description, created_at],
        )?;
        tx.execute(
            "INSERT INTO agent_profiles(member_id,adapter,executable_path,runtime_status,updated_at)
             VALUES(?1,?2,NULL,'unknown',?3)",
            params![member_id, role.adapter, created_at],
        )?;
        if web_user.is_none() {
            team::copy_desktop_config(&tx, &role.adapter, &member_id).map_err(Storage)?;
        }
    }
    // Guided desktop teams show only the user's selections. The locked
    // governance account remains in the database, outside the chat roster.
    let guided = web_user.is_none() && super::guide::access(&tx).map_err(Storage)?.is_some();
    db::ensure_minimal_bootstrap_dsh(&tx, &group_id, kind, guided).map_err(Storage)?;
    if !chat {
        crate::workflow::versions::ensure_initial(&tx, &group_id).map_err(Storage)?;
    }
    let state = db::group_state(&tx, &group_id).map_err(Storage)?;
    tx.commit()?;
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn setup() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        (file, conn)
    }

    fn project(dir: &Path, names: &[&str]) -> CreateGroupInput {
        CreateGroupInput {
            name: "Project".into(),
            workspace_path: dir.to_string_lossy().into_owned(),
            owner_name: "Owner".into(),
            preset_roles: Some(names.iter().map(|s| s.to_string()).collect()),
            group_kind: None, // Legacy clients omit the project discriminator.
        }
    }

    // Availability is the only external dependency under test. Read the same
    // built-in role data as production without inspecting CI's executable paths.
    fn catalog(conn: &Connection, _web: bool) -> AppResult<Vec<PresetRole>> {
        db::get_preset_roles(conn)
    }

    #[test]
    fn guided_desktop_restart_keeps_only_selected_agents_in_the_roster() {
        use crate::accounts::desktop;
        use crate::groups::guide;

        let file = tempfile::NamedTempFile::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        desktop::initialize(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        desktop::create_admin(&mut conn, "alice", "test-local-passphrase").unwrap();
        let installed = ["codex".to_string(), "dsh".to_string()];
        for cli in &installed {
            guide::set_confirmed(&mut conn, cli, true, &installed).unwrap();
        }
        desktop::finish_with(&conn, &installed).unwrap();
        let created =
            create_with(&mut conn, project(dir.path(), &["Codex"]), None, catalog).unwrap();
        drop(conn);

        desktop::initialize(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        let group_id = &created.group.id;
        let reopened = db::group_state(&conn, group_id).unwrap();
        for state in [&reopened, &created] {
            let team: Vec<_> = state.members.iter().filter(|m| m.kind == "agent").collect();
            assert_eq!(
                team.iter()
                    .map(|m| m.display_name.as_str())
                    .collect::<Vec<_>>(),
                ["Codex"]
            );
            assert_eq!(state.group.admin_member_id.as_ref(), Some(&team[0].id));
        }
        let bootstrap: String = conn
            .query_row(
                "SELECT m.id FROM members m JOIN agent_profiles p ON p.member_id=m.id
                 WHERE m.group_id=?1 AND m.roster_hidden=1 AND m.is_active=1
                   AND p.system_locked=1 AND p.adapter='dsh'",
                [group_id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!db::member_is_default_responder_candidate(&conn, group_id, &bootstrap).unwrap());
        assert!(db::resolve_target_agent_ids(
            &conn,
            group_id,
            created.group.admin_member_id.as_deref(),
            &[bootstrap],
        )
        .unwrap()
        .is_empty());
    }

    #[test]
    fn projects_share_a_directory_but_keep_separate_teams_and_order_after_reopen() {
        let (file, mut conn) = setup();
        let dir = tempfile::tempdir().unwrap();
        let legacy = create_with(
            &mut conn,
            project(dir.path(), &["OpenCode", "Codex"]),
            None,
            catalog,
        )
        .unwrap();
        db::set_setting_str(&conn, "desktop_guide_access", "project").unwrap();
        db::set_member_model(&conn, "seed-member-codex", Some("test-model")).unwrap();
        let first = create_with(
            &mut conn,
            project(dir.path(), &["OpenCode", "Codex"]),
            None,
            catalog,
        )
        .unwrap();
        let second = create_with(
            &mut conn,
            project(dir.path(), &["Codex", "Claude Code"]),
            Some("seed-user-root"),
            catalog,
        )
        .unwrap();
        assert_ne!(first.group.id, second.group.id);
        drop(conn);
        let conn = db::open_db(file.path()).unwrap();
        for (id, expected, model, visible_bootstrap) in [
            (legacy.group.id, ["OpenCode", "Codex"], None, 1),
            (first.group.id, ["OpenCode", "Codex"], Some("test-model"), 0),
            (second.group.id, ["Codex", "Claude Code"], None, 1),
        ] {
            let state = db::group_state(&conn, &id).unwrap();
            assert_eq!(state.group.group_kind, "project");
            let versions = crate::workflow::list_versions(&conn, &id).unwrap();
            assert_eq!(versions.len(), 1);
            let version = &versions[0];
            assert_eq!(version.name, "v0.1.0");
            assert_eq!(version.status, "planning");
            assert_eq!(version.kind, "draft");
            assert_eq!(
                version.requester_member_id.as_ref(),
                Some(&state.group.owner_member_id)
            );
            assert!(version.git_tag.is_none() && version.git_sha.is_none());
            assert_eq!(Path::new(&state.group.workspace_path), dir.path());
            assert!(state.messages.is_empty() && state.runs.is_empty());
            let users: Vec<_> = state.members.iter().filter(|m| m.kind == "user").collect();
            assert_eq!(users.len(), 1);
            assert_eq!(users[0].id, state.group.owner_member_id);
            assert_eq!(users[0].auth_user_id.as_deref(), Some("seed-user-root"));
            let team: Vec<_> = state
                .members
                .iter()
                .filter(|m| m.kind == "agent" && !m.system_locked)
                .collect();
            assert_eq!(
                team.iter()
                    .map(|m| m.display_name.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
            assert_eq!(
                state.group.admin_member_id.as_deref(),
                Some(team[0].id.as_str())
            );
            let codex = team.iter().find(|m| m.display_name == "Codex").unwrap();
            assert_eq!(codex.model.as_deref(), model);
            assert_eq!(
                state.members.iter().filter(|m| m.system_locked).count(),
                visible_bootstrap
            );
        }
    }

    #[test]
    fn invalid_directory_or_team_never_creates_a_partial_project() {
        let (file, mut conn) = setup();
        let dir = tempfile::tempdir().unwrap();
        let initial = db::get_groups(&conn).unwrap().len();
        for path in [
            Path::new(""),
            Path::new("."),
            file.path(),
            &dir.path().join("missing"),
        ] {
            assert!(matches!(
                create_with(&mut conn, project(path, &["Codex"]), None, catalog),
                Err(CreateError::Invalid(_))
            ));
        }
        for names in [
            &[][..],
            &["Codex", "Codex"],
            &["Codex", "unknown"],
            &["linlis-super-harness"],
            &["chatbot-deepseek"],
        ] {
            assert!(matches!(
                create_with(&mut conn, project(dir.path(), names), None, catalog),
                Err(CreateError::Invalid(_))
            ));
        }
        assert!(matches!(
            create_with(&mut conn, project(dir.path(), &["Codex"]), None, |_, _| Ok(
                vec![]
            )),
            Err(CreateError::Invalid(_))
        ));
        assert_eq!(db::get_groups(&conn).unwrap().len(), initial);
    }

    #[test]
    fn desktop_requires_cli_access_but_chatbot_users_can_create_a_chat() {
        let (_file, mut conn) = setup();
        let dir = tempfile::tempdir().unwrap();
        for value in ["empty", "chat"] {
            db::set_setting_str(&conn, "desktop_guide_access", value).unwrap();
            assert!(matches!(
                create_with(&mut conn, project(dir.path(), &["Codex"]), None, catalog),
                Err(CreateError::Denied(_))
            ));
        }
        let mut chat = project(Path::new(""), &[]);
        chat.group_kind = Some("chat".into());
        let state = create_with(&mut conn, chat, None, |_, _| {
            panic!("a plain chat must not require CLI discovery")
        })
        .unwrap();
        assert!(state.group.workspace_path.is_empty());
        assert!(crate::workflow::list_versions(&conn, &state.group.id)
            .unwrap()
            .is_empty());
        assert!(state.group.admin_member_id.is_none());
        assert_eq!(state.members.len(), 1);
        assert!(state.runs.is_empty());
    }

    #[test]
    fn initial_version_failure_rolls_back_the_project() {
        let (_file, mut conn) = setup();
        let dir = tempfile::tempdir().unwrap();
        conn.execute_batch(
            "CREATE TRIGGER refuse_initial BEFORE INSERT ON project_versions
           BEGIN SELECT RAISE(ABORT, 'no version'); END;",
        )
        .unwrap();
        assert!(create_with(&mut conn, project(dir.path(), &["Codex"]), None, catalog).is_err());
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM groups WHERE workspace_path=?1",
                [dir.path().to_str().unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn second_profile_failure_rolls_back_owner_admin_and_first_profile() {
        let (_file, mut conn) = setup();
        let dir = tempfile::tempdir().unwrap();
        let counts = |db: &Connection| {
            db.query_row(
                "SELECT (SELECT COUNT(*) FROM groups), (SELECT COUNT(*) FROM members),
             (SELECT COUNT(*) FROM agent_profiles)",
                [],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .unwrap()
        };
        let initial = counts(&conn);
        conn.execute_batch(
            "CREATE TRIGGER reject_second BEFORE INSERT ON agent_profiles
             WHEN NEW.adapter='opencode' BEGIN SELECT RAISE(ABORT,'test second profile'); END;",
        )
        .unwrap();
        let result = create_with(
            &mut conn,
            project(dir.path(), &["Codex", "OpenCode"]),
            None,
            catalog,
        );
        assert!(
            matches!(result, Err(CreateError::Storage(e)) if e.contains("test second profile"))
        );
        assert_eq!(counts(&conn), initial);
    }
}
