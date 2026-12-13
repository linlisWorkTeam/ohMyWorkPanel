//! Live controls share the queue transaction and follow the original requester.
//! Only output and an explicit "continue waiting" reset the silence timer.
use crate::db::{self, AppResult};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

const SILENCE_MS: i64 = 5 * 60 * 1000;

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Running {
    pub run_id: String,
    pub agent_member_id: String,
    pub requester_member_id: String,
    pub appended: Vec<String>,
    pub warning_id: Option<String>,
}

struct Activity {
    agent_member_id: String,
    since: i64,
    warning_id: Option<String>,
}

// Insertion order decides whether a delta superseded a warning, including
// when both events have the same millisecond timestamp.
fn activity(conn: &Connection, id: &str) -> AppResult<Option<Activity>> {
    let row = conn
        .query_row(
            "SELECT COALESCE(e.created_at,t.started_at,t.created_at),
                CASE WHEN e.kind='silence_warning' THEN e.id END, t.agent_member_id
         FROM task_runs t LEFT JOIN run_events e ON e.rowid=(
            SELECT rowid FROM run_events WHERE run_id=t.id
              AND kind IN ('delta','continue_waiting','silence_warning')
            ORDER BY rowid DESC LIMIT 1
         )
         WHERE t.id=?1 AND t.status='running'
           AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id
                          AND kind IN ('queue_terminated','queue_resolved'))",
            [id],
            |r| {
                Ok(Activity {
                    since: r.get(0)?,
                    warning_id: r.get(1)?,
                    agent_member_id: r.get(2)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if row.is_some() && !db::is_ordinary_run(conn, id)? {
        return Ok(None);
    }
    Ok(row)
}

pub(crate) fn warning_id(conn: &Connection, id: &str) -> AppResult<Option<String>> {
    Ok(activity(conn, id)?.and_then(|a| a.warning_id))
}

pub(crate) fn check_silence(conn: &mut Connection, id: &str, now_ms: i64) -> AppResult<bool> {
    let due = |db: &Connection| -> AppResult<bool> {
        let silent = activity(db, id)?.is_some_and(|a| {
            a.warning_id.is_none() && now_ms.saturating_sub(a.since) >= SILENCE_MS
        });
        Ok(silent && !db::run_archived(db, id)?)
    };
    // Poll without taking the writer lock. Recheck under that lock so concurrent
    // workers, a new delta or a late stop cannot create a stale warning.
    if !due(conn)? {
        return Ok(false);
    }
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if !due(&tx)? {
        return Ok(false);
    }
    db::insert_run_event(&tx, id, "silence_warning", "{}")?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(true)
}

pub(crate) fn appended(conn: &Connection, id: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT CASE WHEN json_valid(payload) THEN json_extract(payload,'$.instruction') END FROM run_events
         WHERE run_id=?1 AND kind='run_append' ORDER BY rowid",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub(crate) fn running(conn: &Connection, group: &str) -> AppResult<Option<Running>> {
    let active: Option<(String, String)> = conn
        .query_row(
            "SELECT id,agent_member_id FROM task_runs WHERE group_id=?1 AND status='running'",
            [group],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((run_id, agent_member_id)) = active else {
        return Ok(None);
    };
    let Some(state) = activity(conn, &run_id)? else {
        return Ok(None);
    };
    Ok(Some(Running {
        requester_member_id: super::queue::requester(conn, &run_id)?,
        appended: appended(conn, &run_id)?,
        run_id,
        agent_member_id,
        warning_id: state.warning_id,
    }))
}

// Called only after the transport checks group and requester in this write
// transaction. The worker's cancellation token is signalled after commit.
pub(super) fn apply(conn: &Connection, input: &super::queue::QueueAction) -> AppResult<()> {
    let id = input.run_id.as_deref().ok_or("缺少运行任务。")?;
    if db::run_archived(conn, id)? {
        return Err(db::ARCHIVED_WORK.into());
    }
    let active = activity(conn, id)?.ok_or("任务已不在运行中，请刷新。")?;
    if input.action != "continue_waiting" && super::knowledge::marked(conn, id)? {
        return Err("项目知识请求不能暂停或追加指令，请停止后重新发送。".into());
    }
    if input.action != "continue_waiting" && db::is_review_decision(conn, id)? {
        return Err("管理员决策不能暂停或追加指令，停止后将转交人工审查。".into());
    }
    match input.action.as_str() {
        "append" => {
            super::retirement::writable(conn, &active.agent_member_id)?;
            db::require_available_executor(conn, &active.agent_member_id)?;
            let text = input.instruction.as_deref().unwrap_or_default();
            if text.trim().is_empty() || text.contains('\0') || text.chars().count() > 2000 {
                return Err("追加指令需为 1 至 2000 个字符，不能仅含空白或包含空字符。".into());
            }
            db::insert_run_event(
                conn,
                id,
                "run_append",
                &serde_json::json!({"instruction":text.trim()}).to_string(),
            )
        }
        "continue_waiting" => {
            let warning = active
                .warning_id
                .filter(|id| Some(id) == input.warning_id.as_ref())
                .ok_or("静默提醒已失效，请刷新。")?;
            db::insert_run_event(
                conn,
                id,
                "continue_waiting",
                &serde_json::json!({"warningId":warning}).to_string(),
            )
        }
        "pause" => {
            let reason = "用户已暂停任务，本轮执行已中断，已保留当前输出。";
            let changed = conn.execute(
                "UPDATE task_runs SET status='interrupted',phase='interrupted',phase_updated_at=?1,
                 completed_at=?1,error_message=?4 WHERE id=?2 AND group_id=?3 AND status='running'",
                params![db::now(), id, input.group_id, reason],
            ).map_err(|e| e.to_string())?;
            if changed != 1 {
                return Err("该任务已无法暂停。".into());
            }
            conn.execute(
                "UPDATE messages SET status='interrupted' WHERE group_id=?1 AND parent_run_id=?2
                 AND status='streaming' AND id=(SELECT output_message_id FROM task_runs WHERE id=?2)",
                params![input.group_id, id],
            ).map_err(|e| e.to_string())?;
            super::review_context::discard(conn, id)?;
            db::insert_run_event(conn, id, "interrupted", r#"{"reason":"pause"}"#)?;
            db::insert_run_event(conn, id, "queue_pending", r#"{"action":"pause"}"#)?;
            super::retirement::settle(conn, &input.group_id)
        }
        _ => Err("未知的运行操作。".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::{queue::QueueAction, queue_access};

    mod retirement_tests;

    fn fixture() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES('g','G','','u',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
              ('u','g','user','User','','',1),('a','g','agent','Agent','','',1);
             INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES
              ('m','g','u',NULL,'help','completed',1),('out','g','a','job','partial work','streaming',1);
             INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,output_message_id,created_at,started_at)
              VALUES('job','g','m','a',0,'running','out',1,10);"
        ).unwrap();
        db::insert_run_event(&conn, "job", "user_dispatch", "{}").unwrap();
        (file, conn)
    }

    fn action(kind: &str) -> QueueAction {
        QueueAction {
            action: kind.into(),
            group_id: "g".into(),
            run_id: Some("job".into()),
            ..Default::default()
        }
    }

    #[test]
    fn silence_deadline_ignores_heartbeats_and_rejects_superseded_warnings() {
        let (_file, mut conn) = fixture();
        db::insert_run_event(&conn, "job", "phase", "{}").unwrap();
        assert!(!check_silence(&mut conn, "job", 10 + SILENCE_MS - 1).unwrap());
        assert!(check_silence(&mut conn, "job", 10 + SILENCE_MS).unwrap());
        assert!(!check_silence(&mut conn, "job", 10 + 2 * SILENCE_MS).unwrap());
        let mut wait = action("continue_waiting");
        assert!(queue_access::act(&mut conn, None, &wait).is_err());
        wait.warning_id = running(&conn, "g").unwrap().unwrap().warning_id;
        assert!(wait.warning_id.is_some());
        db::insert_run_event(&conn, "job", "delta", r#"{"delta":"output"}"#).unwrap();
        assert!(running(&conn, "g").unwrap().unwrap().warning_id.is_none());
        assert!(queue_access::act(&mut conn, None, &wait).is_err());
        let last: i64 = conn
            .query_row(
                "SELECT created_at FROM run_events WHERE run_id='job' AND kind='delta'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!check_silence(&mut conn, "job", last + SILENCE_MS - 1).unwrap());
        assert!(check_silence(&mut conn, "job", last + SILENCE_MS).unwrap());
        assert!(queue_access::act(&mut conn, None, &wait).is_err());
        wait.warning_id = running(&conn, "g").unwrap().unwrap().warning_id;
        queue_access::act(&mut conn, None, &wait).unwrap();
        assert!(queue_access::act(&mut conn, None, &wait).is_err());
        let reset: i64 = conn
            .query_row(
                "SELECT created_at FROM run_events WHERE run_id='job' AND kind='continue_waiting'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!check_silence(&mut conn, "job", reset + SILENCE_MS - 1).unwrap());
        assert!(check_silence(&mut conn, "job", reset + SILENCE_MS).unwrap());
    }

    #[test]
    fn append_order_and_partial_output_survive_pause_and_restart() {
        let (file, mut conn) = fixture();
        let mut add = action("append");
        for invalid in [
            "   ".to_string(),
            "bad\0line".to_string(),
            "字".repeat(2001),
        ] {
            add.instruction = Some(invalid);
            assert!(queue_access::act(&mut conn, None, &add).is_err());
        }
        let expected = vec!["first".to_string(), "字".repeat(2000)];
        for note in &expected {
            add.instruction = Some(note.clone());
            queue_access::act(&mut conn, None, &add).unwrap();
        }
        let live = running(&conn, "g").unwrap().unwrap();
        assert_eq!(live.requester_member_id, "u");
        assert_eq!(live.appended, expected);
        queue_access::act(&mut conn, None, &action("pause")).unwrap();
        assert!(queue_access::act(&mut conn, None, &action("pause")).is_err());
        assert!(queue_access::act(&mut conn, None, &add).is_err());
        assert!(!check_silence(&mut conn, "job", i64::MAX).unwrap());
        drop(conn);
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        assert!(running(&conn, "g").unwrap().is_none());
        assert_eq!(appended(&conn, "job").unwrap(), expected);
        let status:(String,String,String,String)=conn.query_row(
            "SELECT t.status,t.phase,m.status,m.content FROM task_runs t JOIN messages m ON m.id=t.output_message_id WHERE t.id='job'",
            [],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))
        ).unwrap();
        assert_eq!(
            status,
            (
                "interrupted".into(),
                "interrupted".into(),
                "interrupted".into(),
                "partial work".into()
            )
        );
        let pending = crate::groups::queue::snapshot(&conn, "g").unwrap().pending;
        assert_eq!(pending.len(), 1);
        assert!(pending[0].error.as_deref().unwrap().contains("暂停"));
    }

    #[test]
    fn simultaneous_pollers_create_one_warning_and_ignore_background_runs() {
        let (file, conn) = fixture();
        let mut first = db::open_db(file.path()).unwrap();
        let mut second = db::open_db(file.path()).unwrap();
        let start = std::sync::Barrier::new(2);
        let check = |db: &mut Connection| {
            start.wait();
            check_silence(db, "job", 10 + SILENCE_MS).unwrap()
        };
        std::thread::scope(|scope| {
            let one = scope.spawn(|| check(&mut first));
            let two = scope.spawn(|| check(&mut second));
            assert_ne!(one.join().unwrap(), two.join().unwrap());
        });
        let count: i64 = conn
            .query_row(
                "SELECT count(*) FROM run_events WHERE kind='silence_warning'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        conn.execute("DELETE FROM run_events WHERE kind='user_dispatch'", [])
            .unwrap();
        assert!(running(&conn, "g").unwrap().is_none());
        assert!(warning_id(&conn, "job").unwrap().is_none());
        assert!(!check_silence(&mut first, "job", i64::MAX).unwrap());
    }
}
