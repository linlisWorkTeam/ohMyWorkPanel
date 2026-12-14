//! A project must keep an active CLI administrator. A chat can have an
//! optional default responder, stored in the same column.
mod report;
pub(crate) mod transfer;
use super::{guide_access, team};
use crate::adapters::AdapterKind;
use crate::db::{self, AppResult};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

/// A legacy default responder may point at a ChatBot. That reference
/// authorizes ordinary conversation only. Keep runtime availability separate
/// so an already claimed task can finish after a failed installation check.
pub(crate) fn manager_identity(c: &Connection, group: &str, member: &str) -> AppResult<bool> {
    let current:bool=c.query_row(
        "SELECT EXISTS(SELECT 1 FROM groups g JOIN members m ON m.group_id=g.id AND m.id=g.admin_member_id
         WHERE g.id=?1 AND m.id=?2 AND m.kind='agent' AND g.archived=0 AND g.is_system=0)",
        params![group,member],|r|r.get(0)).map_err(|e|e.to_string())?;
    if !current || !super::rules::available(c, group, member)? {
        return Ok(false);
    }
    match db::require_supported_executor(c, member) {
        Ok(()) => Ok(true),
        Err(e) if e == crate::adapters::RETIRED => Ok(false),
        Err(e) => Err(e),
    }
}

fn writable_member_kind(
    conn: &Connection,
    group: &str,
    member: &str,
    active: bool,
) -> AppResult<String> {
    let kind = conn
        .query_row(
            "SELECT kind FROM members WHERE id=?1 AND group_id=?2 AND COALESCE(roster_hidden,0)=0
         AND (?3=0 OR is_active=1)",
            params![member, group, active],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "找不到成员。".to_string())?;
    db::assert_member_mutable(conn, member)?;
    Ok(kind)
}

pub(crate) fn require_open(tx: &Transaction<'_>, group_id: &str) -> AppResult<()> {
    guide_access::require_mutable(tx, group_id)?;
    db::require_config_writable(tx, group_id)
}

#[cfg(any(feature = "gui", test))]
pub(crate) fn set(conn: &Connection, group_id: &str, member_id: Option<&str>) -> AppResult<()> {
    let tx = Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    assign(&tx, group_id, member_id)?;
    tx.commit().map_err(|e| e.to_string())
}

pub(crate) fn assign(
    tx: &Transaction<'_>,
    group_id: &str,
    member_id: Option<&str>,
) -> AppResult<()> {
    require_open(tx, group_id)?;
    let group = db::get_group(tx, group_id)?;
    let project = group.group_kind == "project";
    let mut warm_agent = None;
    if let Some(id) = member_id {
        let kind = writable_member_kind(tx, group_id, id, true)?;
        // Legacy remote bindings can coexist with a local-looking adapter name.
        db::require_supported_executor(tx, id)?;
        if project {
            let adapter = tx
                .query_row(
                    "SELECT adapter FROM agent_profiles WHERE member_id=?1",
                    [id],
                    |r| r.get::<_, String>(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if kind != "agent"
                || !adapter
                    .as_deref()
                    .and_then(|name| AdapterKind::parse(name).ok())
                    .is_some_and(team::is_project_cli)
            {
                return Err("项目群管理员必须是本群活跃的 CLI Agent。".into());
            }
        } else if kind != "agent" && kind != "chatbot" {
            return Err("默认响应者必须是本群活跃的 Agent 或聊天机器人。".into());
        }
        if kind == "agent" {
            warm_agent = Some(id);
        }
    } else if project {
        return Err("项目群必须指定管理员 Agent。".into());
    }
    if project && group.admin_member_id.as_deref() == member_id {
        return Ok(());
    }
    if group.admin_member_id.as_deref() != member_id {
        if project {
            if let (Some(from), Some(to)) = (group.admin_member_id.as_deref(), member_id) {
                transfer::record(tx, group_id, from, to)?;
            } else {
                transfer::clear_current(tx, group_id)?;
            }
            crate::workflow::ask::manager_changed(tx, group_id)?;
        }
        // Chat admins decide A2A disclosures. Reassignment must not
        // resurrect an authorization from the same person's earlier term.
        crate::workflow::approval::manager_changed(tx, group_id)?;
    }
    tx.execute(
        "UPDATE groups SET admin_member_id=?1 WHERE id=?2",
        params![member_id, group_id],
    )
    .map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE agent_profiles SET keep_alive=0, updated_at=?1
         WHERE member_id IN (SELECT id FROM members WHERE group_id=?2 AND kind='agent')",
        params![db::now(), group_id],
    )
    .map_err(|e| e.to_string())?;
    if let Some(id) = warm_agent {
        let activated = tx
            .execute(
                "UPDATE agent_profiles SET keep_alive=1, warm_status='warming', updated_at=?1
             WHERE member_id=?2",
                params![db::now(), id],
            )
            .map_err(|e| e.to_string())?;
        if project && activated != 1 {
            return Err("未能启用新管理员。".into());
        }
    }
    if db::get_group(tx, group_id)?.admin_member_id.as_deref() != member_id {
        return Err("未能更新管理员。".into());
    }
    Ok(())
}

/// Validate both deletion paths before touching membership, tasks, or invites.
/// The caller performs the actual removal in this same transaction.
pub(crate) fn prepare_removal(
    tx: &Transaction<'_>,
    group_id: &str,
    member_id: &str,
) -> AppResult<String> {
    guide_access::require_mutable(tx, group_id)?;
    let group = db::get_group(tx, group_id)?;
    if group.owner_member_id == member_id {
        return Err("不能移除群主。".into());
    }
    let kind = writable_member_kind(tx, group_id, member_id, false)?;
    // Archiving preserves the roster, but an administrator must still be able
    // to revoke real human access. Unbound slots use explicit invite revocation.
    if group.archived {
        let bound: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM members WHERE id=?1 AND group_id=?2 AND kind='user'
                 AND is_active=1 AND COALESCE(auth_user_id,'')<>'')",
                params![member_id, group_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !bound {
            return Err(db::ARCHIVED_CONFIG.into());
        }
    }
    if group.admin_member_id.as_deref() == Some(member_id) {
        if group.group_kind == "project" {
            return Err("请先改派项目群管理员，再移除该成员。".into());
        }
        tx.execute(
            "UPDATE groups SET admin_member_id=NULL WHERE id=?1",
            [group_id],
        )
        .map_err(|e| e.to_string())?;
    }
    if kind == "user" {
        super::queue::withdrawal::cancel_member(tx, group_id, member_id)?;
        super::waiting::forget(tx, member_id)?;
    } else {
        super::conversation::session::forget_member(tx, group_id, member_id)?;
    }
    Ok(kind)
}

pub(crate) fn deactivate(
    tx: &Transaction<'_>,
    group_id: &str,
    member_id: &str,
) -> AppResult<String> {
    let kind = prepare_removal(tx, group_id, member_id)?;
    if kind != "user" && super::retirement::defer(tx, group_id, member_id, false)? {
        return Ok(kind);
    }
    let updated = tx
        .execute(
            "UPDATE members SET is_active=0 WHERE id=?1 AND group_id=?2",
            params![member_id, group_id],
        )
        .map_err(|e| e.to_string())?;
    if updated != 1 || db::get_member(tx, member_id)?.is_active {
        return Err("未能移出成员。".into());
    }
    Ok(kind)
}

#[cfg(test)]
mod tests {
    use crate::db;
    use rusqlite::{params, Connection};

    fn setup() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
             VALUES('project','P','.','owner','a',1,'project'),('chat','C','','other',NULL,2,'chat');"
        ).unwrap();
        for (id, group, kind, adapter) in [
            ("owner", "project", "user", None),
            ("a", "project", "agent", Some("codex")),
            ("b", "project", "agent", Some("claude-code")),
            ("locked", "project", "agent", Some("dsh")),
            ("inactive", "project", "agent", Some("cursor")),
            ("hidden", "project", "agent", Some("opencode")),
            ("bot", "project", "chatbot", Some("chatbot-deepseek")),
            ("foreign", "chat", "agent", Some("codex")),
            ("chat-bot", "chat", "chatbot", Some("chatbot-deepseek")),
        ] {
            conn.execute(
                "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,
                 is_active,roster_hidden,created_at) VALUES(?1,?2,?3,?1,'','',?4,?5,1)",
                params![id, group, kind, id != "inactive", id == "hidden"],
            )
            .unwrap();
            if let Some(adapter) = adapter {
                conn.execute(
                    "INSERT INTO agent_profiles(member_id,adapter,updated_at,system_locked)
                     VALUES(?1,?2,1,?3)",
                    params![id, adapter, id == "locked"],
                )
                .unwrap();
            }
        }
        (file, conn)
    }

    #[test]
    fn archived_project_and_chat_block_desktop_assignment_and_member_changes() {
        let (_file, mut conn) = setup();
        for (group, candidate) in [("project", "b"), ("chat", "chat-bot")] {
            db::set_group_archived(&conn, group, true).unwrap();
            assert!(super::set(&conn, group, Some(candidate)).is_err());
            let tx = conn.transaction().unwrap();
            assert!(super::require_open(&tx, group).is_err());
            assert!(super::deactivate(&tx, group, candidate).is_err());
            drop(tx);
            assert!(db::get_member(&conn, candidate).unwrap().is_active);
            db::set_group_archived(&conn, group, false).unwrap();
            super::set(&conn, group, Some(candidate)).unwrap();
        }
    }

    #[test]
    fn purge_cannot_clear_the_project_administrator() {
        let (_file, conn) = setup();
        assert!(
            db::hard_delete_member(&conn, "project", "a").is_err(),
            "BR-274: current project administrator was purged before reassignment"
        );
        assert!(db::get_member(&conn, "a").unwrap().is_active);
        assert_eq!(
            db::get_group(&conn, "project")
                .unwrap()
                .admin_member_id
                .as_deref(),
            Some("a")
        );
    }

    #[test]
    fn project_lead_must_be_an_active_cli_in_this_group() {
        let (_file, mut conn) = setup();
        for invalid in [
            None,
            Some("owner"),
            Some("bot"),
            Some("locked"),
            Some("inactive"),
            Some("hidden"),
            Some("foreign"),
        ] {
            assert!(super::set(&conn, "project", invalid).is_err());
        }
        let tx = conn.transaction().unwrap();
        assert!(super::deactivate(&tx, "project", "a").is_err());
        assert!(super::deactivate(&tx, "chat", "a").is_err());
        tx.commit().unwrap();
        assert_eq!(
            db::get_group(&conn, "project")
                .unwrap()
                .admin_member_id
                .as_deref(),
            Some("a")
        );
        assert!(db::get_member(&conn, "a").unwrap().is_active);
        super::set(&conn, "project", Some("b")).unwrap();
        assert_eq!(
            db::get_group(&conn, "project")
                .unwrap()
                .admin_member_id
                .as_deref(),
            Some("b")
        );
        assert!(db::get_member(&conn, "b").unwrap().keep_alive);
        let tx = conn.transaction().unwrap();
        super::deactivate(&tx, "project", "a").unwrap();
        tx.commit().unwrap();
        assert!(!db::get_member(&conn, "a").unwrap().is_active);
        db::hard_delete_member(&conn, "project", "a").unwrap();
        // The old administrator now owns the handoff message. Hard removal
        // hides the member while preserving the author, just like other history.
        assert!(!db::get_member(&conn, "a").unwrap().is_active);
        assert!(!db::get_members(&conn, "project")
            .unwrap()
            .iter()
            .any(|m| m.id == "a"));
        assert_eq!(db::group_state(&conn, "project").unwrap().handoffs.len(), 1);
        db::hard_delete_member(&conn, "project", "inactive").unwrap();
        assert!(db::get_member(&conn, "inactive").is_err());
    }

    #[test]
    fn reassignment_rolls_back_if_activation_fails() {
        let (_file, conn) = setup();
        conn.execute_batch(
            "CREATE TRIGGER fail_activation BEFORE UPDATE OF keep_alive ON agent_profiles
            WHEN NEW.member_id='b' AND NEW.keep_alive=1 BEGIN SELECT RAISE(ABORT,'fail'); END;",
        )
        .unwrap();
        assert!(super::set(&conn, "project", Some("b")).is_err());
        assert_eq!(
            db::get_group(&conn, "project")
                .unwrap()
                .admin_member_id
                .as_deref(),
            Some("a")
        );
    }

    #[test]
    fn chat_responder_remains_optional() {
        let (_file, conn) = setup();
        super::set(&conn, "chat", Some("chat-bot")).unwrap();
        assert_eq!(
            db::get_group(&conn, "chat")
                .unwrap()
                .admin_member_id
                .as_deref(),
            Some("chat-bot")
        );
        super::set(&conn, "chat", None).unwrap();
        assert!(db::get_group(&conn, "chat")
            .unwrap()
            .admin_member_id
            .is_none());
    }

    #[test]
    fn a_project_change_records_one_public_transfer_per_term_even_after_restart() {
        let (file, c) = setup();
        let group = || db::group_state(&c, "project").unwrap();
        super::set(&c, "project", Some("a")).unwrap();
        assert!(group().handoffs.is_empty());
        super::set(&c, "project", Some("b")).unwrap();
        super::set(&c, "project", Some("b")).unwrap();
        let state = group();
        assert_eq!(state.handoffs.len(), 1);
        let card = &state.handoffs[0];
        assert_eq!(card.source_member_id, "a");
        assert_eq!(card.target_member_id, "b");
        assert_eq!(card.status, "delivered");
        assert_eq!(card.fields.as_ref().unwrap().objective, "项目管理员交接");
        assert_eq!(state.messages.len(), 1);
        assert_eq!(card.source_message_id, state.messages[0].id);
        assert!(db::get_runs(&c, "project").unwrap().is_empty());
        assert!(db::group_state(&c, "chat").unwrap().handoffs.is_empty());
        drop(c);
        let c = db::open_db(file.path()).unwrap();
        super::set(&c, "project", Some("a")).unwrap();
        assert_eq!(db::group_state(&c, "project").unwrap().handoffs.len(), 2);
        c.execute("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
          SELECT 'fake',group_id,sender_member_id,content,status,created_at FROM messages WHERE id=?1",
          [&card.source_message_id]).unwrap();
        assert_eq!(db::group_state(&c, "project").unwrap().handoffs.len(), 2);
    }

    #[test]
    fn historical_remote_records_cannot_take_over_as_local_responders() {
        for (group, candidate) in [("project", "b"), ("chat", "foreign"), ("chat", "chat-bot")] {
            let (file, c) = setup();
            c.execute("INSERT INTO connecter_provider_profiles VALUES (?1,'offline','unused','g','subject','env',1,1)",[candidate]).unwrap();
            assert!(db::require_supported_executor(&c, candidate).is_err());
            let before = db::get_group(&c, group).unwrap().admin_member_id;
            assert!(
                super::set(&c, group, Some(candidate)).is_err(),
                "{candidate} accepted"
            );
            drop(c);
            let c = db::open_db(file.path()).unwrap();
            let state = db::group_state(&c, group).unwrap();
            assert_eq!(state.group.admin_member_id, before);
            assert!(state.messages.is_empty() && state.handoffs.is_empty());
            let row = state.members.iter().find(|m| m.id == candidate).unwrap();
            assert_eq!(row.adapter.as_deref(), Some("connecter-remote"));
            assert!(!row.keep_alive);
            // A stale incumbent must remain replaceable without forging a handoff.
            c.execute(
                "UPDATE groups SET admin_member_id=?1 WHERE id=?2",
                params![candidate, group],
            )
            .unwrap();
            super::set(&c, group, before.as_deref()).unwrap();
            let repaired = db::group_state(&c, group).unwrap();
            assert_eq!(repaired.group.admin_member_id, before);
            assert!(repaired.messages.is_empty() && repaired.handoffs.is_empty());
            assert!(db::require_supported_executor(&c, candidate).is_err());
        }
    }

    #[test]
    fn a_silent_handoff_failure_leaves_the_current_admin_in_office() {
        for sql in [
          "CREATE TRIGGER refuse BEFORE UPDATE OF keep_alive ON agent_profiles WHEN NEW.keep_alive=1 BEGIN SELECT RAISE(IGNORE); END;",
          "CREATE TRIGGER refuse BEFORE INSERT ON messages BEGIN SELECT RAISE(IGNORE); END;",
          "CREATE TRIGGER refuse BEFORE INSERT ON app_settings WHEN NEW.key GLOB 'manager.a2a.*' BEGIN SELECT RAISE(IGNORE); END;",
          "CREATE TRIGGER refuse BEFORE UPDATE OF admin_member_id ON groups BEGIN SELECT RAISE(IGNORE); END;",
        ] {
            let (_file,c)=setup();
            c.execute_batch(sql).unwrap();
            assert!(super::set(&c,"project",Some("b")).is_err(),"{sql}");
            let state=db::group_state(&c,"project").unwrap();
            assert_eq!(state.group.admin_member_id.as_deref(),Some("a"));
            assert!(state.handoffs.is_empty());
            assert!(state.messages.is_empty());
        }
    }
}
