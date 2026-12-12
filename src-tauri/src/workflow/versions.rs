//! Each formal project has at most one writable version. Existing conflicts
//! are resolved explicitly, without rewriting the archived candidates' plans.
use super::{get_version, AppResult, ProjectVersion};
use crate::db;
use rusqlite::{params, Connection, Transaction, TransactionBehavior};

/// IPC and slash commands can already own the write transaction. Standalone
/// service calls take the same lock before reading any mutable state.
pub(super) fn write<T>(
    conn: &Connection,
    change: impl FnOnce(&Connection) -> AppResult<T>,
) -> AppResult<T> {
    if !conn.is_autocommit() {
        return change(conn);
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let value = change(&tx)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(value)
}

pub(crate) fn ensure_initial(conn: &Connection, group_id: &str) -> AppResult<()> {
    // Any prior version, including a release, permanently ends auto-creation.
    conn.execute(
        "INSERT INTO project_versions(id,group_id,name,kind,status,requester_member_id,created_at,updated_at)
         SELECT ?1,g.id,'v0.1.0','draft','planning',g.owner_member_id,?2,?2
         FROM groups g WHERE g.id=?3 AND g.group_kind='project' AND g.is_system=0 AND g.archived=0
           AND NOT EXISTS (SELECT 1 FROM project_versions v WHERE v.group_id=g.id)",
        params![db::id(),db::now(),group_id],
    ).map_err(|e|e.to_string())?;
    Ok(())
}

pub(crate) fn backfill(conn: &Connection) -> AppResult<()> {
    write(conn, |conn| {
        let mut stmt = conn
            .prepare(
                "SELECT id FROM groups g WHERE group_kind='project' AND is_system=0 AND archived=0
               AND NOT EXISTS (SELECT 1 FROM project_versions v WHERE v.group_id=g.id)",
            )
            .map_err(|e| e.to_string())?;
        let groups = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        for id in groups {
            ensure_initial(conn, &id)?
        }
        Ok(())
    })
}

pub(super) fn candidates(conn: &Connection, group_id: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT v.id FROM project_versions v JOIN groups g ON g.id=v.group_id
         WHERE g.id=?1 AND g.group_kind='project' AND g.is_system=0 AND g.archived=0
           AND v.status<>'released' AND v.released_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM app_settings
             WHERE key='version.readonly.'||v.id AND value=v.group_id)
         ORDER BY v.created_at DESC,v.rowid DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([group_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub(crate) fn current(conn: &Connection, group_id: &str) -> AppResult<Option<String>> {
    let mut ids = candidates(conn, group_id)?;
    if ids.len() > 1 {
        return Err("当前项目存在多个未发布版本，请先选择一个当前版本。".into());
    }
    Ok(ids.pop())
}

pub(crate) fn select(conn: &Connection, group_id: &str, version_id: &str) -> AppResult<()> {
    write(conn, |conn| {
        let ids = candidates(conn, group_id)?;
        if ids.len() < 2 || !ids.iter().any(|id| id == version_id) {
            return Err("候选版本已变化，请刷新后重新选择。".into());
        }
        for id in ids.iter().filter(|id| *id != version_id) {
            crate::groups::version_binding::ensure_settled(conn, id)?;
            db::set_setting_str(conn, &format!("version.readonly.{id}"), group_id)?;
        }
        Ok(())
    })
}

pub(crate) fn require_current(conn: &Connection, version_id: &str) -> AppResult<ProjectVersion> {
    let version = get_version(conn, version_id)?;
    if version.status == "released" || version.released_at.is_some() {
        return Err("已发布版本永久锁定。".into());
    }
    if current(conn, &version.group_id)?.as_deref() != Some(version_id) {
        return Err("仅允许修改当前版本，其他历史版本只读。".into());
    }
    let mixed: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM waves WHERE version_id=?1 AND group_id<>?2)",
            params![version.id, version.group_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if mixed {
        return Err("Wave 与版本所属项目不一致。".into());
    }
    Ok(version)
}

pub(super) fn require_wave(conn: &Connection, id: &str) -> AppResult<super::Wave> {
    let wave = super::get_wave(conn, id)?;
    let version = require_current(conn, &wave.version_id)?;
    if version.group_id != wave.group_id {
        return Err("Wave 不属于该版本所在群。".into());
    }
    Ok(wave)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, workflow as wf};
    use rusqlite::params;

    fn fixture() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,group_kind,is_system,created_at)
             VALUES ('g','G','','owner','admin','project',0,1),('h','H','','peer','admin2','project',0,1),
                    ('chat','Chat','','u',NULL,'chat',0,1),('system','System','','u',NULL,'project',1,1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
             VALUES ('owner','g','user','Owner','','',1,'seed-user-root'),
                    ('admin','g','agent','Admin','','',1,NULL),
                    ('guest','g','user','Guest','','',1,NULL);"
        ).unwrap();
        (file, conn)
    }

    fn version(conn: &Connection, id: &str, status: &str) {
        conn.execute(
            "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
             VALUES(?1,'g',?1,'draft',?2,1,1)",
            params![id, status],
        )
        .unwrap();
    }
    fn create(conn: &Connection, mode: &str) -> AppResult<ProjectVersion> {
        wf::create_version(
            conn,
            &db::get_group(conn, "g")?,
            &wf::CreateVersionInput {
                group_id: "g".into(),
                name: Some("new".into()),
                mode: Some(mode.into()),
                what: None,
                who: None,
                how: None,
                one_liner: None,
                requester_member_id: Some("owner".into()),
            },
        )
    }

    #[test]
    fn backfill_is_idempotent_and_never_reopens_released_projects() {
        let (_file, conn) = fixture();
        version(&conn, "old", "released");
        version(&conn, "inconsistent", "planning");
        conn.execute(
            "UPDATE project_versions SET released_at=2 WHERE id='inconsistent'",
            [],
        )
        .unwrap();
        for _ in 0..2 {
            backfill(&conn).unwrap();
            assert_eq!(current(&conn, "g").unwrap(), None);
            assert!(require_current(&conn, "inconsistent").is_err());
            assert_eq!(wf::list_versions(&conn, "g").unwrap().len(), 2);
            assert_eq!(wf::list_versions(&conn, "h").unwrap().len(), 1);
            assert!(wf::list_versions(&conn, "chat").unwrap().is_empty());
            assert!(wf::list_versions(&conn, "system").unwrap().is_empty());
        }
    }

    #[test]
    fn old_candidates_require_an_explicit_choice_and_history_stays_read_only() {
        let (file, conn) = fixture();
        version(&conn, "one", "asking");
        version(&conn, "two", "awaiting_release");
        backfill(&conn).unwrap();
        assert!(current(&conn, "g").is_err());
        let board = wf::board_for_group(file.path(), &db::get_group(&conn, "g").unwrap()).unwrap();
        assert_eq!(board.active_version_id, None);
        assert_eq!(board.conflict_version_ids.len(), 2);
        assert_eq!(board.asking_version_id, None);
        assert!(select(&conn, "h", "two").is_err());
        assert!(create(&conn, "create").is_err());
        select(&conn, "g", "two").unwrap();
        assert!(select(&conn, "g", "one").is_err());
        assert!(wf::cancel_ask(&conn, "one").is_err());
        assert_eq!(wf::get_version(&conn, "one").unwrap().status, "asking");
        assert!(wf::asking_version_id(&conn, "g").unwrap().is_none());
        wf::mark_released(&conn, "two", None).unwrap();
        drop(conn);
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        assert_eq!(current(&conn, "g").unwrap(), None);
        let next = create(&conn, "create").unwrap();
        assert_eq!(current(&conn, "g").unwrap(), Some(next.id));
        assert_eq!(wf::list_versions(&conn, "g").unwrap().len(), 3);
    }

    #[test]
    fn concurrent_create_and_import_cannot_both_win() {
        let (file, initial) = fixture();
        let folder = tempfile::tempdir().unwrap();
        assert!(std::process::Command::new("git")
            .current_dir(folder.path())
            .args(["init", "-q"])
            .status()
            .unwrap()
            .success());
        initial
            .execute(
                "UPDATE groups SET workspace_path=?1 WHERE id='g'",
                [folder.path().to_str().unwrap()],
            )
            .unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let jobs = ["create", "import"].map(|mode| {
            let conn = db::open_db(file.path()).unwrap();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                create(&conn, mode)
            })
        });
        let results = jobs.map(|job| job.join().unwrap());
        assert_eq!(
            results.iter().filter(|r| r.is_ok()).count(),
            1,
            "{results:?}"
        );
        let conn = db::open_db(file.path()).unwrap();
        assert_eq!(wf::list_versions(&conn, "g").unwrap().len(), 1);
        assert!(create(&conn, "create").is_err());
        assert!(create(&conn, "import").is_err());
    }

    fn waves() -> wf::ApproveWavesInput {
        wf::ApproveWavesInput {
            waves: vec![wf::ApproveWaveItem {
                title: "wave".into(),
            }],
        }
    }

    #[test]
    fn released_version_and_its_waves_cannot_be_reopened() {
        let (_file, conn) = fixture();
        let group = db::get_group(&conn, "g").unwrap();
        version(&conn, "old", "planning");
        assert!(wf::mark_released(&conn, "old", None).is_err());
        assert!(wf::play_version_roadmap(&conn, "old").is_err());
        let (_, list) = wf::approve_waves(&conn, "old", &waves()).unwrap();
        let wave = &list[0].id;
        wf::play_wave(&conn, wave).unwrap();
        for _ in wf::WAVE_PHASES {
            wf::advance_wave_phase(&conn, wave).unwrap();
        }
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
            VALUES('request','g','owner','urgent fix','completed',3)",
            [],
        )
        .unwrap();
        let run = db::create_task_run(&conn, "g", "request", "admin", None, 0).unwrap();
        crate::groups::version_binding::bind(&conn, &run, "old").unwrap();
        assert!(wf::mark_released(&conn, "old", None).is_err());
        db::cancel_run_in_tx(&conn, &run).unwrap();
        wf::mark_released(&conn, "old", None).unwrap();
        for cmd in ["/wave next", "/approve"] {
            wf::try_slash_command(&conn, "g", "project", "user", cmd, "owner", None).unwrap();
        }
        let change = wf::UpdateRoadmapInput {
            name: Some("renamed".into()),
            what: None,
            who: None,
            how: None,
            one_liner: None,
            requester_member_id: None,
        };
        assert!(wf::update_roadmap(&conn, "old", &change).is_err());
        assert!(wf::start_ask(&conn, &group, "old").is_err());
        assert!(wf::cancel_ask(&conn, "old").is_err());
        assert!(wf::approve_waves(&conn, "old", &waves()).is_err());
        assert!(wf::play_version_roadmap(&conn, "old").is_err());
        assert!(wf::pause_version_roadmap(&conn, "old").is_err());
        assert!(wf::play_wave(&conn, wave).is_err());
        assert!(wf::pause_wave(&conn, wave).is_err());
        assert!(wf::advance_wave_phase(&conn, wave).is_err());
        assert!(wf::mark_released(&conn, "old", Some("other".into())).is_err());
        assert_eq!(wf::list_waves(&conn, "old").unwrap()[0].id, *wave);
        assert_eq!(current(&conn, "g").unwrap(), None);
    }

    #[test]
    fn slash_writes_check_human_authority_and_wave_replacement_is_atomic() {
        let (_file, conn) = fixture();
        version(&conn, "v", "asking");
        for cmd in ["/wave changed", "/approve"] {
            assert!(
                wf::try_slash_command(&conn, "g", "project", "user", cmd, "guest", None).is_err()
            );
        }
        assert!(wf::list_waves(&conn, "v").unwrap().is_empty());
        let (_, list) = wf::approve_waves(&conn, "v", &waves()).unwrap();
        conn.execute_batch(
            "CREATE TRIGGER broken BEFORE INSERT ON waves BEGIN SELECT RAISE(ABORT,'no'); END;",
        )
        .unwrap();
        assert!(wf::approve_waves(&conn, "v", &waves()).is_err());
        assert_eq!(wf::list_waves(&conn, "v").unwrap()[0].id, list[0].id);
    }

    #[test]
    fn selecting_a_current_version_cannot_partially_retire_other_candidates() {
        let (_file, conn) = fixture();
        for id in ["one", "two", "three"] {
            version(&conn, id, "planning");
        }
        conn.execute_batch(
            "CREATE TRIGGER broken BEFORE INSERT ON app_settings
            WHEN NEW.key='version.readonly.one' BEGIN SELECT RAISE(ABORT,'failed'); END;",
        )
        .unwrap();
        assert!(select(&conn, "g", "three").is_err());
        assert_eq!(candidates(&conn, "g").unwrap().len(), 3);
    }

    #[test]
    fn a_mismatched_wave_cannot_change_another_group_version() {
        let (_file, conn) = fixture();
        version(&conn, "v", "planning");
        let (_, list) = wf::approve_waves(&conn, "v", &waves()).unwrap();
        conn.execute("UPDATE waves SET group_id='h' WHERE version_id='v'", [])
            .unwrap();
        assert!(wf::play_wave(&conn, &list[0].id).is_err());
        assert!(wf::approve_waves(&conn, "v", &waves()).is_err());
        assert_eq!(wf::get_wave(&conn, &list[0].id).unwrap().group_id, "h");
        assert_eq!(wf::get_version(&conn, "v").unwrap().status, "ready");
    }
}
