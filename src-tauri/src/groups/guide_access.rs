//! Only first-run desktop guides have these restrictions. Older desktops and
//! Web installations have a development group with exactly the same seed ID.
use super::guide::{access, Access, GROUP};
use crate::db::AppResult;
use rusqlite::{Connection, OptionalExtension};

// The desktop reserves its first-run marker before seeding. Until the wizard
// commits a roster, no interactive request may access development seed data.
fn interactive_access(conn: &Connection) -> AppResult<Option<Access>> {
    if matches!(
        crate::db::get_setting_str(conn, "desktop_setup_step")?.as_deref(),
        Some("admin" | "environment")
    ) {
        return Ok(Some(Access::Empty));
    }
    access(conn)
}

pub(crate) fn require_visible(conn: &Connection, group_id: &str) -> AppResult<()> {
    if group_id == GROUP && interactive_access(conn)? == Some(Access::Empty) {
        return Err("请先在初始化向导中配置可用的 Agent 或 ChatBot。".into());
    }
    Ok(())
}

pub(crate) fn require_mutable(conn: &Connection, group_id: &str) -> AppResult<()> {
    if group_id == GROUP && interactive_access(conn)?.is_some() {
        return Err("默认引导群由系统维护，无法修改群设置或成员。".into());
    }
    Ok(())
}

// These commands only receive an object ID. Resolve ownership directly without
// calling back into guarded database helpers. Missing IDs retain their existing
// command-specific errors (or idempotent no-op for cancellation).
fn owner(conn: &Connection, query: &str, id: &str) -> AppResult<Option<String>> {
    conn.query_row(query, [id], |row| row.get(0))
        .optional()
        .map_err(|e| e.to_string())
}

pub(crate) fn require_member_mutable(conn: &Connection, member_id: &str) -> AppResult<()> {
    super::retirement::writable(conn, member_id)?;
    if let Some(group) = owner(conn, "SELECT group_id FROM members WHERE id=?1", member_id)? {
        require_mutable(conn, &group)?;
    }
    Ok(())
}

#[cfg(any(feature = "gui", test))]
pub(crate) fn require_run_visible(conn: &Connection, run_id: &str) -> AppResult<()> {
    if let Some(group) = owner(conn, "SELECT group_id FROM task_runs WHERE id=?1", run_id)? {
        require_visible(conn, &group)?;
    }
    Ok(())
}

#[cfg(any(feature = "gui", test))]
pub(crate) fn require_message_visible(conn: &Connection, message_id: &str) -> AppResult<()> {
    if let Some(group) = owner(
        conn,
        "SELECT group_id FROM messages WHERE id=?1",
        message_id,
    )? {
        require_visible(conn, &group)?;
    }
    Ok(())
}

#[cfg(any(feature = "gui", test))]
pub(crate) fn require_create(conn: &Connection, group_kind: &str) -> AppResult<()> {
    match interactive_access(conn)? {
        Some(Access::Empty) => Err("请先配置可用的 Agent 或 ChatBot，再创建群。".into()),
        Some(Access::Chat) if group_kind != "chat" => {
            Err("创建项目群需要至少一个可用的 CLI Agent。".into())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    #[test]
    fn direct_requests_cannot_bypass_first_run() {
        let file = tempfile::NamedTempFile::new().unwrap();
        crate::accounts::desktop::initialize(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        for step in ["admin", "environment"] {
            if step == "environment" {
                crate::accounts::desktop::create_admin(&mut conn, "alice", "test-local-passphrase")
                    .unwrap();
            }
            assert!(
                db::group_state(&conn, GROUP).is_err(),
                "{step} exposed development group"
            );
            assert!(require_member_mutable(&conn, "seed-member-codex").is_err());
            assert!(require_create(&conn, "project").is_err());
            assert!(require_create(&conn, "chat").is_err());
        }
    }

    #[test]
    fn guide_protection_applies_only_to_marked_desktop_databases() {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        let owner = db::get_group(&conn, GROUP).unwrap().owner_member_id;
        db::assert_member_mutable(&conn, &owner).unwrap();
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
             VALUES('history',?1,?2,'message','completed',1)",
            [GROUP, &owner],
        )
        .unwrap();
        let run_id =
            db::create_task_run(&conn, GROUP, "history", "seed-member-codex", None, 0).unwrap();
        for access in ["empty", "chat", "project"] {
            db::set_setting_str(&conn, "desktop_guide_access", access).unwrap();
            assert_eq!(
                require_run_visible(&conn, &run_id).is_ok(),
                access != "empty"
            );
            assert_eq!(
                require_message_visible(&conn, "history").is_ok(),
                access != "empty"
            );
            assert!(
                db::assert_member_mutable(&conn, &owner).is_err(),
                "BR-024: guide member modification allowed for {access}"
            );
        }
    }

    #[test]
    fn guide_visibility_and_group_creation_have_separate_requirements() {
        let conn = Connection::open_in_memory().unwrap();
        db::ensure_settings_table(&conn).unwrap();
        for (access, chat, project) in [
            (None, true, true),
            (Some("empty"), false, false),
            (Some("chat"), true, false),
            (Some("project"), true, true),
        ] {
            if let Some(value) = access {
                db::set_setting_str(&conn, "desktop_guide_access", value).unwrap();
            }
            assert_eq!(require_visible(&conn, GROUP).is_ok(), chat);
            assert_eq!(require_mutable(&conn, GROUP).is_ok(), access.is_none());
            assert_eq!(require_create(&conn, "chat").is_ok(), chat);
            assert_eq!(require_create(&conn, "project").is_ok(), project);
            require_visible(&conn, "ordinary").unwrap();
            require_mutable(&conn, "ordinary").unwrap();
        }
    }
}
