//! Durable ownership of a run by its project's version. A shared workspace
//! and the current board are never proof that a historical run belonged to it.
use crate::{
    db::{self, AppResult},
    models::TaskRun,
    workflow::versions,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;

// ?1 is the group. Count before discarding invalid references. A missing
// row is legacy work, a NULL version is an ambiguous or broken binding.
pub(crate) const SCOPES: &str = "
    SELECT b.run_id, CASE WHEN COUNT(*)=1 THEN MAX(v.id) END AS version
    FROM run_events b JOIN task_runs t ON t.id=b.run_id AND t.group_id=?1
    LEFT JOIN project_versions v ON v.group_id=t.group_id AND v.id=
        CASE WHEN json_valid(b.payload) THEN json_extract(b.payload,'$.versionId') END
    WHERE b.kind='version_binding' GROUP BY b.run_id";

// The caller holds the same write transaction that enqueued the task.
// Both the retry and its parent may pass through this boundary.
pub(crate) fn bind(conn: &Connection, run_id: &str, version_id: &str) -> AppResult<()> {
    let version = versions::require_current(conn, version_id)?;
    let eligible: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task_runs t
           JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
           JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
           WHERE t.id=?1 AND t.group_id=?2)",
            params![run_id, version.group_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !eligible {
        return Err("任务与版本不属于同一项目群。".into());
    }
    match super::conversation::version(conn, &version.group_id, run_id)? {
        Some(id) if id == version_id => Ok(()),
        Some(_) => Err("任务已关联其他版本，不能重新分配。".into()),
        None => {
            db::insert_run_event(
                conn,
                run_id,
                "version_binding",
                &serde_json::json!({"versionId":version_id}).to_string(),
            )?;
            if super::conversation::version(conn, &version.group_id, run_id)?.as_deref()
                != Some(version_id)
            {
                return Err("未能保存任务的版本归属。".into());
            }
            Ok(())
        }
    }
}

// Legacy and background tasks have no recorded version. Preserve that
// distinction instead of assigning the project's current version to them.
pub(crate) fn inherit(conn: &Connection, source: &str, target: &str) -> AppResult<()> {
    let group: String = conn
        .query_row(
            "SELECT s.group_id FROM task_runs s JOIN task_runs t ON t.group_id=s.group_id
         WHERE s.id=?1 AND t.id=?2 AND s.rowid<t.rowid",
            params![source, target],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("来源任务不存在或不属于当前群。")?;
    if let Some(id) = super::conversation::version(conn, &group, source)? {
        bind(conn, target, &id)?;
    }
    Ok(())
}

pub(crate) fn ensure_settled(conn: &Connection, version_id: &str) -> AppResult<()> {
    super::git_actions::ensure_settled(conn, version_id)?;
    // Non-binding events can contain plain text, including restart reasons.
    // A broken binding must block publication only in the affected group.
    let group: String = conn
        .query_row(
            "SELECT group_id FROM project_versions WHERE id=?1",
            [version_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let sql = format!("SELECT b.version IS NULL
         FROM ({SCOPES}) b JOIN task_runs t ON t.id=b.run_id
         WHERE b.version IS NULL OR (b.version=?2 AND (
             t.status IN ('queued','running','awaiting_review') OR t.review_status='pending'
             OR (t.status IN ('failed','cancelled','interrupted')
                 AND EXISTS(SELECT 1 FROM run_events e WHERE e.run_id=t.id AND e.kind='queue_pending')
                 AND NOT EXISTS(SELECT 1 FROM run_events e WHERE e.run_id=t.id
                                AND e.kind IN ('queue_resolved','queue_terminated')))
         )) ORDER BY b.version IS NULL DESC LIMIT 1");
    let damaged = conn
        .query_row(&sql, params![group, version_id], |row| row.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    match damaged {
        None => Ok(()),
        Some(true) => Err("此项目存在任务与版本关联异常，请先检查关联记录。".into()),
        Some(false) => Err("当前版本仍有排队、执行中、待审或待处理的任务，请处理后再发布。".into()),
    }
}

pub(crate) fn bindings(
    conn: &Connection,
    group_id: &str,
    runs: &[TaskRun],
) -> AppResult<HashMap<String, String>> {
    let ids: Vec<_> = runs
        .iter()
        .filter(|run| run.group_id == group_id)
        .map(|run| &run.id)
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let sql = format!(
        "SELECT run_id,version FROM ({SCOPES})
         WHERE version IS NOT NULL AND run_id IN (SELECT value FROM json_each(?2))"
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(
            params![
                group_id,
                serde_json::to_string(&ids).map_err(|e| e.to_string())?
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<HashMap<_, _>, _>>()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db,
        groups::dispatch::{send, SendError},
    };
    use rusqlite::params;

    fn fixture() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES
                ('g','G','shared','u','a',1),('x','X','shared','v','z',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
                ('u','g','user','Owner','','',1),('guest','g','user','Guest','','',1),
                ('a','g','agent','A','','',1),('b','g','agent','B','','',1),
                ('v','x','user','V','','',1),('z','x','agent','Z','','',1);
             INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at) VALUES
                ('vg','g','v1','virtual','planning',1,1),('vx','x','v1','virtual','planning',1,1);
             INSERT INTO messages VALUES ('m','g','u',NULL,'original','completed',1),('n','x','v',NULL,'other','completed',1);"
        ).unwrap();
        (file, conn)
    }

    fn rows(conn: &Connection) -> (usize, usize, usize) {
        conn.query_row(
            "SELECT (SELECT count(*) FROM messages),(SELECT count(*) FROM mentions),
            (SELECT count(*) FROM task_runs)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
    }

    #[test]
    fn one_message_and_its_descendants_keep_their_version_after_reopen() {
        let (file, mut conn) = fixture();
        let sent = send(
            &mut conn,
            "g",
            "u",
            "defect".into(),
            &["b".into(), "a".into()],
            None,
        )
        .unwrap()
        .result;
        let source = &sent.run_ids[0];
        conn.execute(
            "INSERT INTO messages VALUES ('reply','g','b',?1,'result','completed',2)",
            [source],
        )
        .unwrap();
        conn.execute(
            "UPDATE task_runs SET status='completed',output_message_id='reply' WHERE id=?1",
            [source],
        )
        .unwrap();
        let child = db::create_task_run(&conn, "g", "reply", "a", Some(source), 1).unwrap();
        db::insert_run_event(&conn, &child, "review_request", "{}").unwrap();
        let (retry, _) = db::retry_run(&conn, &child).unwrap().unwrap();
        let (rework, _) = db::retry_run(&conn, source).unwrap().unwrap();
        let other = send(&mut conn, "x", "v", "feature".into(), &[], None)
            .unwrap()
            .result
            .run_ids
            .remove(0);
        drop(conn);
        let conn = db::open_db(file.path()).unwrap();
        let mut runs = db::get_runs(&conn, "g").unwrap();
        runs.extend(db::get_runs(&conn, "x").unwrap());
        let map = bindings(&conn, "g", &runs).unwrap();
        assert_eq!(map.len(), 5);
        for id in [&sent.run_ids[0], &sent.run_ids[1], &child, &retry, &rework] {
            assert_eq!(map[id], "vg");
            bind(&conn, id, "vg").unwrap();
            assert_eq!(
                conn.query_row(
                    "SELECT count(*) FROM run_events WHERE kind='version_binding' AND run_id=?1",
                    [id],
                    |r| r.get::<_, u32>(0)
                )
                .unwrap(),
                1
            );
        }
        assert_eq!(
            bindings(&conn, "x", &runs).unwrap(),
            HashMap::from([(other, "vx".into())])
        );
        assert!(bindings(&conn, "g", &[]).unwrap().is_empty());
    }

    #[test]
    fn published_or_ambiguous_versions_reject_only_executable_messages() {
        let (_file, mut conn) = fixture();
        conn.execute(
            "UPDATE project_versions SET status='released',released_at=2 WHERE id='vg'",
            [],
        )
        .unwrap();
        let chat = send(
            &mut conn,
            "g",
            "u",
            "@guest".into(),
            &["guest".into()],
            None,
        )
        .unwrap();
        assert!(chat.result.run_ids.is_empty());
        let before = rows(&conn);
        for expected in ["创建", "选择"] {
            let result = send(&mut conn, "g", "u", "urgent".into(), &["a".into()], None);
            assert!(
                matches!(result,Err(SendError::Invalid(ref text)) if text.contains(expected)),
                "{result:?}"
            );
            assert_eq!(rows(&conn), before);
            if expected == "创建" {
                conn.execute_batch("INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
                    VALUES ('one','g','one','virtual','planning',2,2),('two','g','two','virtual','ready',3,3)").unwrap();
            }
        }
    }

    #[test]
    fn original_project_initializes_once_but_system_chat_and_background_are_unchanged() {
        let (_file, mut conn) = fixture();
        conn.execute("DELETE FROM project_versions", []).unwrap();
        for (kind, system) in [("chat", false), ("project", true)] {
            conn.execute(
                "UPDATE groups SET group_kind=?1,is_system=?2 WHERE id='g'",
                params![kind, system],
            )
            .unwrap();
            assert_eq!(
                send(&mut conn, "g", "u", "question".into(), &[], None)
                    .unwrap()
                    .result
                    .run_ids
                    .len(),
                1
            );
        }
        conn.execute("UPDATE groups SET is_system=0 WHERE id='g'", [])
            .unwrap();
        db::create_task_run(&conn, "g", "m", "a", None, 0).unwrap();
        assert_eq!(
            conn.query_row("SELECT count(*) FROM project_versions", [], |r| r
                .get::<_, usize>(0))
                .unwrap(),
            0
        );
        for _ in 0..2 {
            send(&mut conn, "g", "u", "work".into(), &[], None).unwrap();
        }
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM project_versions WHERE group_id='g'",
                [],
                |r| r.get::<_, usize>(0)
            )
            .unwrap(),
            1
        );
        assert_eq!(
            bindings(&conn, "g", &db::get_runs(&conn, "g").unwrap())
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn release_waits_for_active_runs_and_every_unresolved_failure() {
        let (_file, conn) = fixture();
        let run = db::create_task_run(&conn, "g", "m", "a", None, 0).unwrap();
        bind(&conn, &run, "vg").unwrap();
        for status in ["queued", "running", "awaiting_review"] {
            conn.execute(
                "UPDATE task_runs SET status=?1 WHERE id=?2",
                params![status, run],
            )
            .unwrap();
            assert!(ensure_settled(&conn, "vg").is_err(), "{status}");
            ensure_settled(&conn, "vx").unwrap();
        }
        conn.execute("UPDATE task_runs SET status='failed' WHERE id=?1", [&run])
            .unwrap();
        db::insert_run_event(&conn, &run, "queue_pending", "{}").unwrap();
        assert!(ensure_settled(&conn, "vg").is_err());
        db::insert_run_event(&conn, &run, "queue_resolved", "{}").unwrap();
        ensure_settled(&conn, "vg").unwrap();
        conn.execute(
            "UPDATE project_versions SET status='released',released_at=3 WHERE id='vg'",
            [],
        )
        .unwrap();
        let before = rows(&conn);
        assert!(db::retry_run(&conn, &run).is_err());
        assert_eq!(rows(&conn), before);
        let runs = db::get_runs(&conn, "g").unwrap();
        assert_eq!(bindings(&conn, "g", &runs).unwrap()[&run], "vg");
    }

    #[test]
    fn unrelated_text_events_are_ignored_but_damaged_bindings_block_publication() {
        let (_file, conn) = fixture();
        let run = db::create_task_run(&conn, "g", "m", "a", None, 0).unwrap();
        db::insert_run_event(&conn, &run, "interrupted", "service stopped").unwrap();
        bind(&conn, &run, "vg").unwrap();
        conn.execute(
            "UPDATE task_runs SET status='completed' WHERE id=?1",
            [&run],
        )
        .unwrap();
        ensure_settled(&conn, "vg").unwrap();
        for payload in [
            "invalid json",
            "{}",
            r#"{"versionId":"vx"}"#,
            r#"{"versionId":"unknown"}"#,
        ] {
            conn.execute(
                "UPDATE run_events SET payload=?1 WHERE run_id=?2 AND kind='version_binding'",
                params![payload, run],
            )
            .unwrap();
            ensure_settled(&conn, "vx").unwrap();
            let reason = ensure_settled(&conn, "vg").unwrap_err();
            assert!(reason.contains("关联异常"), "{payload} {reason}");
            assert!(db::retry_run(&conn, &run).is_err(), "{payload}");
            let runs = db::get_runs(&conn, "g").unwrap();
            assert_eq!(runs.len(), 1);
            assert!(bindings(&conn, "g", &runs).unwrap().is_empty());
        }
    }

    #[test]
    fn duplicate_bindings_cannot_select_a_version_for_display_retry_or_release() {
        for extra in [
            r#"{"versionId":"vg"}"#,
            r#"{"versionId":"past"}"#,
            "invalid",
        ] {
            let (_file, c) = fixture();
            c.execute_batch(
                "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
                VALUES('past','g','prior','draft','released',0,0);",
            )
            .unwrap();
            let id = db::create_task_run(&c, "g", "m", "a", None, 0).unwrap();
            bind(&c, &id, "vg").unwrap();
            c.execute("UPDATE task_runs SET status='completed' WHERE id=?1", [&id])
                .unwrap();
            db::insert_run_event(&c, &id, "version_binding", extra).unwrap();
            let runs = db::get_runs(&c, "g").unwrap();
            let visible = bindings(&c, "g", &runs).unwrap();
            let allowed = ensure_settled(&c, "vg").is_ok();
            let repeated = bind(&c, &id, "vg").is_ok();
            let retried = db::retry_run(&c, &id).is_ok();
            assert_eq!(
                (visible.get(&id), allowed, repeated, retried),
                (None, false, false, false),
                "{extra}"
            );
            assert_eq!(rows(&c).2, 1);
            ensure_settled(&c, "vx").unwrap();
        }
    }

    #[test]
    fn ignored_binding_cannot_leave_an_unversioned_user_dispatch() {
        let (_file, mut c) = fixture();
        c.execute_batch("CREATE TRIGGER skip_binding BEFORE INSERT ON run_events WHEN NEW.kind='version_binding'
          BEGIN SELECT RAISE(IGNORE); END;").unwrap();
        let before = rows(&c);
        assert!(send(
            &mut c,
            "g",
            "u",
            "urgent".into(),
            &["a".into(), "b".into()],
            None
        )
        .is_err());
        assert_eq!(rows(&c), before);
    }

    #[test]
    fn a_foreign_source_or_binding_write_failure_leaves_no_orphans() {
        let (_file, mut conn) = fixture();
        let run = db::create_task_run(&conn, "g", "m", "a", None, 0).unwrap();
        assert!(bind(&conn, &run, "vx").is_err());
        bind(&conn, &run, "vg").unwrap();
        let before = rows(&conn);
        assert!(db::create_task_run(&conn, "x", "n", "z", Some(&run), 1).is_err());
        assert_eq!(rows(&conn), before);
        conn.execute_batch("CREATE TRIGGER fail_binding BEFORE INSERT ON run_events WHEN NEW.kind='version_binding'
            BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
        assert!(send(&mut conn, "g", "u", "defect".into(), &["b".into()], None).is_err());
        assert_eq!(rows(&conn), before);
        assert!(db::create_task_run(&conn, "g", "m", "a", Some(&run), 1).is_err());
        assert_eq!(rows(&conn), before);
    }
}
