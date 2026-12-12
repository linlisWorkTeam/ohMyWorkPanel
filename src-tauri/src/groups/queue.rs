//! Persistent project queue decisions. The caller owns the immediate transaction.
use crate::{
    db::{self, AppResult},
    message_content::extract_channel_text,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct QueueState {
    pub running: Option<super::run_control::Running>,
    #[serde(default)]
    pub append_history: HashMap<String, Vec<String>>,
    pub pending: Vec<QueueItem>,
    pub waiting: Vec<QueueItem>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub run_id: String,
    pub agent_member_id: String,
    pub requester_member_id: String,
    pub instruction: String,
    pub error: Option<String>,
    pub priority: bool,
    pub resumable: bool,
    #[serde(default)]
    pub conflict_keywords: Vec<String>,
    pub appended: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct QueueAction {
    pub group_id: String,
    pub action: String,
    pub run_id: Option<String>,
    pub instruction: Option<String>,
    pub agent_member_id: Option<String>,
    pub order: Option<Vec<String>>,
    pub warning_id: Option<String>,
}

// An output is a valid parent link only if its author, message and run
// agree on the group and run IDs. All siblings share the original user
// message, even when a review or delegate has a different immediate root.
const REQUESTS: &str = "
WITH RECURSIVE requests(id,root,sender,agent,output,depth) AS (
    SELECT t.id,m.id,u.id,t.agent_member_id,t.output_message_id,t.depth
    FROM task_runs t
    JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
    JOIN members u ON u.id=m.sender_member_id AND u.group_id=t.group_id
    WHERE t.group_id=?1 AND t.depth=0 AND t.parent_run_id IS NULL
      AND u.kind='user' AND m.parent_run_id IS NULL AND m.status='completed'
      AND t.id IN (SELECT run_id FROM run_events WHERE kind='user_dispatch')
    UNION ALL
    SELECT child.id,p.root,p.sender,child.agent_member_id,child.output_message_id,child.depth
    FROM requests p JOIN task_runs child ON child.parent_run_id=p.id
    JOIN messages m ON m.id=p.output AND m.parent_run_id=p.id AND m.sender_member_id=p.agent
    WHERE child.group_id=?1 AND child.depth=p.depth+1 AND child.root_message_id=m.id
      AND m.group_id=?1 AND m.status='completed'
      AND child.id IN (SELECT run_id FROM run_events
        WHERE kind IN ('delegated','delegation_summary','review_request'))
)";

pub(crate) fn requester(conn: &Connection, run_id: &str) -> AppResult<String> {
    let group: String = conn
        .query_row(
            "SELECT group_id FROM task_runs WHERE id=?1",
            [run_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    conn.query_row(
        &format!("{REQUESTS} SELECT sender FROM requests WHERE id=?2"),
        params![group, run_id],
        |r| r.get(0),
    )
    .map_err(|_| "找不到本群原始请求人。".into())
}

pub(crate) fn instruction(conn: &Connection, run_id: &str) -> AppResult<Option<String>> {
    conn.query_row(
        "SELECT json_extract(payload,'$.instruction') FROM run_events
         WHERE run_id=?1 AND kind='queue_instruction' ORDER BY rowid DESC LIMIT 1",
        [run_id],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

// Persist only run IDs. Old IDs are ignored as soon as a run leaves queued;
// new arrivals follow the saved ordering in the scheduler's FIFO order.
#[derive(Serialize, Deserialize, Default)]
struct Order {
    ids: Vec<String>,
    jumps: usize,
}

fn save_order(conn: &Connection, group: &str, items: &[QueueItem]) -> AppResult<()> {
    let order = Order {
        ids: items.iter().map(|i| i.run_id.clone()).collect(),
        jumps: items.iter().take_while(|i| i.priority).count(),
    };
    db::set_setting_str(
        conn,
        &format!("queue.order.{group}"),
        &serde_json::to_string(&order).map_err(|e| e.to_string())?,
    )
}

pub(crate) fn snapshot(conn: &Connection, group_id: &str) -> AppResult<QueueState> {
    let mut state = load(conn, group_id, true)?;
    state.running = super::run_control::running(conn, group_id)?;
    // Match the task window used in group_state, including retries whose
    // user message is older than the visible message window.
    let mut stmt = conn
        .prepare(
            "SELECT run_id,json_extract(payload,'$.instruction') FROM run_events
         WHERE kind='run_append' AND run_id IN (
           SELECT id FROM task_runs WHERE group_id=?1 ORDER BY created_at DESC,rowid DESC LIMIT ?2
         ) ORDER BY rowid",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id, db::HOT_RUN_LIMIT], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (id, note) = row.map_err(|e| e.to_string())?;
        state.append_history.entry(id).or_default().push(note);
    }
    Ok(state)
}

// Claims run under a write lock. Avoid materializing potentially large replies
// and instructions there; only the user-facing snapshot needs those bodies.
fn load(conn: &Connection, group_id: &str, with_text: bool) -> AppResult<QueueState> {
    let order: Order = db::get_setting_str(conn, &format!("queue.order.{group_id}"))?
        .map(|value| serde_json::from_str(&value))
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let ranks: HashMap<_, _> = order
        .ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let mut stmt = conn
        .prepare(&format!(
            "{REQUESTS},
        marks AS (
          SELECT run_id,
            MAX(CASE WHEN kind='queue_pending' THEN rowid ELSE 0 END) AS failure,
            MAX(kind IN ('queue_resolved','queue_terminated')) AS resolved,
            MAX(CASE WHEN kind='queue_instruction' THEN rowid END) AS edit
          FROM run_events
          WHERE kind IN ('queue_pending','queue_resolved','queue_terminated','queue_instruction')
          GROUP BY run_id
        )
        SELECT t.id,t.agent_member_id,r.sender,t.error_message,t.status='queued',
               CASE WHEN ?2 THEN m.content ELSE '' END,m.parent_run_id IS NOT NULL,
               CASE WHEN ?2 THEN json_extract(e.payload,'$.instruction') END,t.status='interrupted'
        FROM requests r JOIN task_runs t ON t.id=r.id
        JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
        LEFT JOIN marks ON marks.run_id=t.id LEFT JOIN run_events e ON marks.edit=e.rowid
        WHERE t.status='queued' OR (t.status IN ('failed','cancelled','interrupted')
          AND marks.failure>0 AND marks.resolved=0)
        ORDER BY CASE WHEN t.status<>'queued' THEN marks.failure END,t.created_at,t.rowid"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id, with_text], |r| {
            let id: String = r.get(0)?;
            let queued: bool = r.get(4)?;
            let content: String = r.get(5)?;
            let from_agent: bool = r.get(6)?;
            let edit: Option<String> = r.get(7)?;
            let instruction = edit.unwrap_or_else(|| {
                let text = extract_channel_text(&content, "final");
                if from_agent {
                    super::handoff::visible_text(&text)
                } else {
                    text
                }
            });
            Ok((
                queued,
                QueueItem {
                    priority: queued && ranks.get(id.as_str()).is_some_and(|&i| i < order.jumps),
                    run_id: id,
                    agent_member_id: r.get(1)?,
                    requester_member_id: r.get(2)?,
                    error: r.get(3)?,
                    resumable: r.get(8)?,
                    conflict_keywords: Vec::new(),
                    appended: vec![],
                    instruction,
                },
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut state = QueueState::default();
    for row in rows {
        let (queued, mut item) = row.map_err(|e| e.to_string())?;
        if with_text && !queued {
            if let Some(issue) = super::rule_conflicts::pending(conn, &item.run_id)? {
                item.instruction = issue.instruction;
                item.conflict_keywords = issue.keywords;
            } else {
                item.appended = super::run_control::appended(conn, &item.run_id)?;
            }
        }
        if queued {
            state.waiting.push(item);
        } else {
            state.pending.push(item);
        }
    }
    state.waiting.sort_by_key(|item| {
        ranks
            .get(item.run_id.as_str())
            .copied()
            .unwrap_or(usize::MAX)
    });
    Ok(state)
}

pub(crate) fn next(conn: &Connection, group_id: &str) -> AppResult<Option<(String, String)>> {
    let fifo: Option<(String, String)> = conn
        .query_row(
            "SELECT id,agent_member_id FROM task_runs WHERE group_id=?1 AND status='queued'
         ORDER BY created_at,rowid LIMIT 1",
            [group_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((id, agent)) = fifo else {
        return Ok(None);
    };
    let state = load(conn, group_id, false)?;
    let first = state.waiting.first();
    if !state.pending.is_empty() && !first.is_some_and(|item| item.priority) {
        return Ok(None);
    }
    if let Some(item) = first {
        // A manual jump supersedes every ordinary or background entry.
        if item.priority || state.waiting.iter().any(|w| w.run_id == id) {
            return Ok(Some((item.run_id.clone(), item.agent_member_id.clone())));
        }
    }
    Ok(Some((id, agent)))
}

pub(super) fn write_instruction(conn: &Connection, id: &str, text: &str) -> AppResult<()> {
    if text.trim().is_empty() || text.contains('\0') {
        return Err("任务指令不能为空或包含空字符。".into());
    }
    db::insert_run_event(
        conn,
        id,
        "queue_instruction",
        &serde_json::json!({"instruction":text}).to_string(),
    )
}

fn cancel_waiting(conn: &Connection, id: &str) -> AppResult<()> {
    db::cancel_run_in_tx(conn, id)?.ok_or("等待任务已发生变化。")?;
    Ok(())
}

fn resolve(conn: &Connection, id: &str, action: &str, new_id: Option<&str>) -> AppResult<()> {
    db::insert_run_event(
        conn,
        id,
        "queue_resolved",
        &serde_json::json!({"action":action,"runId":new_id}).to_string(),
    )
}

fn terminate(conn: &Connection, group: &str, id: &str, state: &QueueState) -> AppResult<()> {
    let mut stmt = conn
        .prepare(&format!(
            "{REQUESTS}
        SELECT id FROM requests WHERE root=(SELECT root FROM requests WHERE id=?2)"
        ))
        .map_err(|e| e.to_string())?;
    let branch = stmt
        .query_map(params![group, id], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for run_id in branch {
        if state.waiting.iter().any(|i| i.run_id == run_id) {
            cancel_waiting(conn, &run_id)?;
        }
        if state.pending.iter().any(|i| i.run_id == run_id) {
            resolve(conn, &run_id, "terminate", None)?;
        }
        // A running sibling may finish later. Its output is retained but
        // completion must not publish another delegation for this request.
        db::insert_run_event(conn, &run_id, "queue_terminated", "{}")?;
    }
    Ok(())
}

fn retry(conn: &Connection, action: &QueueAction, item: &QueueItem) -> AppResult<String> {
    let agent = action
        .agent_member_id
        .as_deref()
        .unwrap_or(&item.agent_member_id);
    let valid: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM members m LEFT JOIN agent_profiles p ON p.member_id=m.id
         WHERE m.group_id=?1 AND m.id=?2 AND m.kind IN ('agent','chatbot')
           AND m.is_active=1 AND m.roster_hidden=0 AND COALESCE(p.system_locked,0)=0)",
            params![action.group_id, agent],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !valid {
        return Err("请选择本群可用的 Agent。".into());
    }
    let role: String = conn
        .query_row(
            "SELECT kind FROM run_events WHERE run_id=?1 AND kind IN
             ('review_request','delegation_summary','delegated','user_dispatch') LIMIT 1",
            [&item.run_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if role == "delegation_summary" && agent != item.agent_member_id {
        return Err("委派汇总需由群管理员执行。".into());
    }
    // Even an unchanged reviewer needs a fresh authorization: a human may
    // have decided the parent since this client loaded its pending queue.
    if role == "review_request" {
        let updated = conn
            .execute(
                "UPDATE task_runs SET reviewer_member_id=?1
                 WHERE id=(SELECT parent_run_id FROM task_runs WHERE id=?2 AND group_id=?3)
                   AND output_message_id=(SELECT root_message_id FROM task_runs WHERE id=?2)
                   AND group_id=?3 AND status='awaiting_review' AND review_status='pending'
                   AND reviewer_member_id=?4 AND agent_member_id<>?1",
                params![agent, item.run_id, action.group_id, item.agent_member_id],
            )
            .map_err(|e| e.to_string())?;
        if updated != 1 {
            return Err("审查已结束或不能由原执行者自行审查。".into());
        }
    }
    let (new_id, _) = db::retry_run_in_tx(conn, &item.run_id)?.ok_or("原任务不存在。")?;
    if agent != item.agent_member_id {
        conn.execute(
            "UPDATE task_runs SET agent_member_id=?1 WHERE id=?2 AND group_id=?3",
            params![agent, new_id, action.group_id],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(extra) = action
        .instruction
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        // Preserve a leading quote reference. Put new guidance before the
        // original text so even a long task cannot truncate the supplement.
        let (reference, original) = item
            .instruction
            .split_once('\n')
            .filter(|(line, _)| line.starts_with("[引用消息 ") && line.trim_end().ends_with(']'))
            .map(|(line, rest)| (format!("{line}\n"), rest))
            .unwrap_or((String::new(), item.instruction.as_str()));
        write_instruction(
            conn,
            &new_id,
            &format!("{reference}补充指令：{extra}\n\n原任务：{original}"),
        )?;
    } else if let Some(text) = instruction(conn, &item.run_id)? {
        write_instruction(conn, &new_id, &text)?;
    }
    if action.action == "resume" {
        super::continuation::link(conn, &new_id, "resume")?;
    }
    resolve(conn, &item.run_id, &action.action, Some(&new_id))?;
    Ok(new_id)
}

// The continuation follows manual jumps and precedes ordinary work.
// Preserve any per-run edit without changing the original shared message.
pub(super) fn place_followup(
    conn: &Connection,
    group: &str,
    old: &str,
    new: String,
) -> AppResult<()> {
    if let Some(text) = instruction(conn, old)? {
        write_instruction(conn, &new, &text)?;
    }
    let mut state = load(conn, group, false)?;
    let index = state
        .waiting
        .iter()
        .position(|item| item.run_id == new)
        .ok_or("找不到接续任务。")?;
    let item = state.waiting.remove(index);
    let pos = state.waiting.iter().take_while(|i| i.priority).count();
    state.waiting.insert(pos, item);
    save_order(conn, group, &state.waiting)
}

fn reorder(waiting: &mut [QueueItem], order: &[String]) -> AppResult<()> {
    let positions: HashMap<_, _> = order
        .iter()
        .enumerate()
        .map(|(index, id)| (id, index))
        .collect();
    if order.len() != waiting.len()
        || positions.len() != order.len()
        || waiting
            .iter()
            .any(|item| !positions.contains_key(&item.run_id))
    {
        return Err("等待队列已变化，请刷新后重排。".into());
    }
    waiting.sort_by_key(|item| positions[&item.run_id]);
    if waiting
        .windows(2)
        .any(|pair| !pair[0].priority && pair[1].priority)
    {
        return Err("插队项必须排在普通等待项之前。".into());
    }
    Ok(())
}

/// The transport has already checked caller permissions in this transaction.
/// Validate state again here, before allowing a stale request to change a run.
pub(crate) fn apply(conn: &Connection, action: &QueueAction) -> AppResult<Option<String>> {
    let group = &action.group_id;
    let mut state = load(
        conn,
        group,
        matches!(action.action.as_str(), "retry" | "resume"),
    )?;
    let id = action.run_id.as_deref().unwrap_or_default();
    let mut created = None;
    match action.action.as_str() {
        "retry" | "resume" | "skip" | "terminate" => {
            if super::rule_conflicts::pending(conn, id)?.is_some() {
                return Err("请先处理群规则冲突。".into());
            }
            let item = state
                .pending
                .iter()
                .find(|r| r.run_id == id)
                .ok_or("该任务不在本群待决队列中。")?;
            match action.action.as_str() {
                "resume"
                    if !item.resumable
                        || action.agent_member_id.is_some()
                        || action.instruction.is_some() =>
                {
                    return Err("仅能由原 Agent 恢复中断任务。".into());
                }
                "skip" => resolve(conn, id, "skip", None)?,
                "terminate" => terminate(conn, group, id, &state)?,
                _ => {
                    let new_id = retry(conn, action, item)?;
                    let pos = state.waiting.iter().take_while(|i| i.priority).count();
                    state.waiting.insert(
                        pos,
                        QueueItem {
                            run_id: new_id.clone(),
                            ..Default::default()
                        },
                    );
                    created = Some(new_id);
                }
            }
        }
        "reorder" => reorder(
            &mut state.waiting,
            action.order.as_deref().ok_or("缺少完整顺序。")?,
        )?,
        "clear" => {
            for item in &state.waiting {
                cancel_waiting(conn, &item.run_id)?;
            }
            state.waiting.clear();
        }
        "jump" | "edit" | "cancel" => {
            let index = state
                .waiting
                .iter()
                .position(|item| item.run_id == id)
                .ok_or("该任务不在本群等待队列中。")?;
            match action.action.as_str() {
                "jump" => {
                    let mut item = state.waiting.remove(index);
                    item.priority = true;
                    state.waiting.insert(0, item);
                    db::insert_run_event(conn, id, "queue_jump", "{}")?;
                }
                "edit" => {
                    write_instruction(conn, id, action.instruction.as_deref().ok_or("缺少指令。")?)?
                }
                _ => {
                    cancel_waiting(conn, id)?;
                    state.waiting.remove(index);
                }
            }
        }
        _ => return Err("未知的队列操作。".into()),
    }
    save_order(conn, group, &state.waiting)?;
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn fixture() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES
              ('g','test','.','u',1),('other','test','.','v',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
              ('u','g','user','U','','',1),('a','g','agent','A','','',1),('b','g','agent','B','','',1),
              ('c','g','chatbot','C','','',1),('x','other','agent','X','','',1);
             INSERT INTO messages VALUES
              ('m1','g','u',NULL,'first','completed',1),('m2','g','u',NULL,'second','completed',1),
              ('m3','g','u',NULL,'third','completed',1);"
        ).unwrap();
        (file, conn)
    }

    fn enqueue(conn: &Connection, root: &str, agent: &str) -> String {
        let run = db::create_task_run(conn, "g", root, agent, None, 0).unwrap();
        db::insert_run_event(conn, &run, "user_dispatch", "{}").unwrap();
        run
    }

    fn fail(conn: &Connection, run: &str) {
        conn.execute(
            "UPDATE task_runs SET status='failed',error_message='test failure' WHERE id=?1",
            [run],
        )
        .unwrap();
        db::insert_run_event(conn, run, "queue_pending", "{}").unwrap();
    }

    fn action(kind: &str, id: &str) -> QueueAction {
        QueueAction {
            action: kind.into(),
            group_id: "g".into(),
            run_id: Some(id.into()),
            ..Default::default()
        }
    }

    fn act(conn: &Connection, request: QueueAction) -> AppResult<Option<String>> {
        let tx = conn.unchecked_transaction().unwrap();
        let result = apply(&tx, &request)?;
        tx.commit().unwrap();
        Ok(result)
    }

    #[test]
    fn pending_jump_precedes_retry_and_order_survives_restart() {
        let (file, conn) = fixture();
        let failed = enqueue(&conn, "m1", "a");
        fail(&conn, &failed);
        let normal = enqueue(&conn, "m2", "b");
        let jump = enqueue(&conn, "m3", "a");
        act(&conn, action("jump", &jump)).unwrap();
        let retry = act(&conn, action("retry", &failed)).unwrap().unwrap();
        let mut invalid = action("reorder", "");
        invalid.order = Some(vec![retry.clone(), jump.clone(), normal.clone()]);
        assert!(act(&conn, invalid).is_err());
        drop(conn);
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        assert_eq!(head(&conn), Some(jump.clone()));
        act(&conn, action("cancel", &jump)).unwrap();
        assert_eq!(head(&conn), Some(retry.clone()));
        act(&conn, action("cancel", &retry)).unwrap();
        assert_eq!(head(&conn), Some(normal));
    }

    #[test]
    fn failed_decision_write_rolls_back_new_attempt_and_keeps_quote() {
        let (_file, conn) = fixture();
        let original = "[引用消息 abc]\nfirst";
        conn.execute("UPDATE messages SET content=?1 WHERE id='m1'", [original])
            .unwrap();
        let failed = enqueue(&conn, "m1", "a");
        fail(&conn, &failed);
        let mut request = action("retry", &failed);
        request.instruction = Some("check only".into());
        conn.execute_batch(
            "CREATE TRIGGER fail_decision BEFORE INSERT ON run_events
           WHEN NEW.kind='queue_resolved' BEGIN SELECT RAISE(ABORT,'blocked decision'); END;",
        )
        .unwrap();
        assert!(act(&conn, request.clone())
            .unwrap_err()
            .contains("blocked decision"));
        assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 1);
        assert_eq!(snapshot(&conn, "g").unwrap().pending.len(), 1);
        conn.execute_batch("DROP TRIGGER fail_decision").unwrap();
        let replacement = act(&conn, request).unwrap().unwrap();
        let revised = instruction(&conn, &replacement).unwrap().unwrap();
        assert!(
            revised.starts_with("[引用消息 abc]\n")
                && revised.contains("check only")
                && revised.contains("first")
        );
    }

    #[test]
    fn late_failure_of_running_sibling_cannot_reopen_a_terminated_request() {
        let (_file, conn) = fixture();
        let failed = enqueue(&conn, "m1", "a");
        let sibling = enqueue(&conn, "m1", "b");
        let keep = enqueue(&conn, "m2", "b");
        fail(&conn, &failed);
        conn.execute(
            "UPDATE task_runs SET status='running' WHERE id=?1",
            [&sibling],
        )
        .unwrap();
        act(&conn, action("terminate", &failed)).unwrap();
        assert!(db::get_runs(&conn, "g")
            .unwrap()
            .iter()
            .any(|r| r.id == sibling && r.status == "running"));
        fail(&conn, &sibling);
        assert_eq!(head(&conn), Some(keep));
    }

    #[test]
    fn replacement_reviewer_cannot_approve_their_own_work() {
        let (_file, conn) = fixture();
        let parent = enqueue(&conn, "m1", "a");
        conn.execute(
            "UPDATE task_runs SET status='awaiting_review',review_status='pending',
            reviewer_member_id='b',output_message_id='out' WHERE id=?1",
            [&parent],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages VALUES('out','g','a',?1,'work to review','completed',2)",
            [&parent],
        )
        .unwrap();
        let review = db::create_task_run(&conn, "g", "out", "b", Some(&parent), 1).unwrap();
        db::insert_run_event(&conn, &review, "review_request", "{}").unwrap();
        fail(&conn, &review);
        let mut retry = action("retry", &review);
        retry.agent_member_id = Some("a".into());
        assert!(act(&conn, retry.clone()).is_err());
        assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 2);
        retry.agent_member_id = Some("c".into());
        let new_id = act(&conn, retry).unwrap().unwrap();
        assert_eq!(requester(&conn, &new_id).unwrap(), "u");
        assert_eq!(
            conn.query_row(
                "SELECT reviewer_member_id FROM task_runs WHERE id=?1",
                [parent],
                |row| row.get::<_, String>(0)
            )
            .unwrap(),
            "c"
        );
    }

    fn head(conn: &Connection) -> Option<String> {
        next(conn, "g").unwrap().map(|(id, _)| id)
    }

    #[test]
    fn multiple_failures_pause_across_restart_and_jumps_only_release_one_item() {
        let (file, conn) = fixture();
        let failed = enqueue(&conn, "m1", "a");
        fail(&conn, &failed);
        let waiting = enqueue(&conn, "m1", "b");
        let jump = enqueue(&conn, "m2", "a");
        act(&conn, action("jump", &jump)).unwrap();
        drop(conn);
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        assert_eq!(head(&conn), Some(jump.clone()));
        conn.execute(
            "UPDATE task_runs SET status='completed' WHERE id=?1",
            [jump],
        )
        .unwrap();
        assert!(head(&conn).is_none());
        let extra = enqueue(&conn, "m3", "a");
        act(&conn, action("jump", &extra)).unwrap();
        fail(&conn, &extra);
        let state = snapshot(&conn, "g").unwrap();
        assert_eq!(state.pending.len(), 2);
        assert_eq!(state.pending[0].error.as_deref(), Some("test failure"));
        act(&conn, action("skip", &extra)).unwrap();
        assert!(head(&conn).is_none());
        assert!(act(&conn, action("skip", &extra)).is_err());
        act(&conn, action("skip", &failed)).unwrap();
        assert_eq!(head(&conn), Some(waiting));
    }

    #[test]
    fn retry_is_new_and_keeps_edits_and_supplements_without_changing_siblings() {
        let (_file, conn) = fixture();
        let a = enqueue(&conn, "m1", "a");
        let b = enqueue(&conn, "m1", "b");
        let mut edit = action("edit", &a);
        edit.instruction = Some("new instruction".into());
        act(&conn, edit).unwrap();
        fail(&conn, &a);
        let mut retry = action("retry", &a);
        retry.instruction = Some("extra".into());
        for invalid in ["x", "u"] {
            retry.agent_member_id = Some(invalid.into());
            assert!(act(&conn, retry.clone()).is_err());
        }
        retry.agent_member_id = Some("c".into());
        let new_id = act(&conn, retry.clone()).unwrap().unwrap();
        assert!(act(&conn, retry).is_err());
        assert_ne!(new_id, a);
        let state = snapshot(&conn, "g").unwrap();
        assert!(state.pending.is_empty());
        assert_eq!(state.waiting[0].agent_member_id, "c");
        assert_eq!(state.waiting[0].run_id, new_id);
        let prompt = instruction(&conn, &new_id).unwrap().unwrap();
        assert!(prompt.contains("new instruction") && prompt.contains("extra"));
        assert_eq!(state.waiting[1].run_id, b);
        assert_eq!(state.waiting[1].instruction, "first");
        fail(&conn, &new_id);
        let again = act(&conn, action("retry", &new_id)).unwrap().unwrap();
        assert_eq!(
            instruction(&conn, &again).unwrap().as_deref(),
            Some(prompt.as_str())
        );
        assert!(db::get_runs(&conn, "g")
            .unwrap()
            .iter()
            .any(|r| r.id == a && r.status == "failed"));
    }

    #[test]
    fn terminating_from_a_delegate_cancels_only_siblings_of_the_original_request() {
        let (_file, conn) = fixture();
        let parent = enqueue(&conn, "m1", "a");
        conn.execute(
            "UPDATE task_runs SET status='completed',output_message_id='out' WHERE id=?1",
            [&parent],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO messages VALUES('out','g','a',?1,'delegated work','completed',2)",
            [&parent],
        )
        .unwrap();
        let child = db::create_task_run(&conn, "g", "out", "b", Some(&parent), 1).unwrap();
        db::insert_run_event(&conn, &child, "delegated", "{}").unwrap();
        fail(&conn, &child);
        assert_eq!(requester(&conn, &child).unwrap(), "u");
        let sibling = enqueue(&conn, "m1", "c");
        let keep = enqueue(&conn, "m2", "c");
        act(&conn, action("terminate", &child)).unwrap();
        assert_eq!(head(&conn), Some(keep));
        assert_eq!(
            conn.query_row("SELECT status FROM task_runs WHERE id=?1", [sibling], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "cancelled"
        );
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM run_events WHERE kind='queue_terminated' AND run_id=?1",
                [parent],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
    }

    #[test]
    fn reorder_rejects_stale_or_duplicate_ids_and_never_clears_background_runs() {
        let (_file, conn) = fixture();
        let a = enqueue(&conn, "m1", "a");
        let legacy = db::create_task_run(&conn, "g", "m1", "a", None, 0).unwrap();
        let b = enqueue(&conn, "m2", "b");
        let mut order = action("reorder", "");
        for invalid in [
            vec![b.clone()],
            vec![a.clone(), a.clone()],
            vec![legacy.clone(), b.clone()],
        ] {
            order.order = Some(invalid);
            assert!(act(&conn, order.clone()).is_err());
        }
        order.order = Some(vec![b.clone(), a.clone()]);
        act(&conn, order.clone()).unwrap();
        assert_eq!(head(&conn), Some(b.clone()));
        act(&conn, action("cancel", &b)).unwrap();
        assert!(act(&conn, order).is_err());
        act(&conn, action("clear", "")).unwrap();
        assert!(snapshot(&conn, "g").unwrap().waiting.is_empty());
        assert_eq!(head(&conn), Some(legacy));
    }
}
