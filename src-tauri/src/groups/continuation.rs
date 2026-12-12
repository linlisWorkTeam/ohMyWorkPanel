//! Follow a user's own execution attempts without moving partial output to
//! another recipient. Only the final round may delegate, hand off or seek review.
use crate::{
    db::{self, AppResult},
    message_content::extract_channel_text,
    models::TaskRun,
};
use rusqlite::{params, Connection};

pub(crate) fn needs_next(conn: &Connection, id: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='run_append')
            AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind IN ('queue_resolved','queue_terminated'))",
        [id], |r|r.get(0),
    ).map_err(|e|e.to_string())
}

pub(crate) fn link(conn: &Connection, new: &str, reason: &str) -> AppResult<()> {
    db::insert_run_event(
        conn,
        new,
        "run_continuation",
        &serde_json::json!({"reason":reason}).to_string(),
    )
}

pub(crate) fn enqueue(conn: &Connection, run: &TaskRun) -> AppResult<()> {
    let (new, _) = db::retry_run_in_tx(conn, &run.id)?.ok_or("找不到原任务。")?;
    link(conn, &new, "append")?;
    super::queue::place_followup(conn, &run.group_id, &run.id, new)
}

// Walk a verified retry chain in insertion order. A change of assignee
// permanently breaks the output link. Explicit user notes remain instructions.
// An ordinary retry never reads its failed predecessor's output.
fn history(conn: &Connection, run: &TaskRun, include_output: bool) -> AppResult<(String, String)> {
    let mut stmt=conn.prepare(
        "WITH RECURSIVE history(id,pos,same,include_output) AS (
            SELECT id,rowid,1,0 FROM task_runs
              WHERE id=?1 AND group_id=?2 AND agent_member_id=?3 AND root_message_id=?4 AND parent_run_id IS ?5
            UNION
            SELECT p.id,p.rowid,h.same AND p.agent_member_id=?3,
                EXISTS(SELECT 1 FROM run_events c WHERE c.run_id=h.id AND c.kind='run_continuation')
            FROM history h JOIN run_events r ON r.run_id=h.id AND r.kind='retry_of'
            JOIN task_runs p ON p.id=CASE WHEN json_valid(r.payload) THEN json_extract(r.payload,'$.runId') END
            WHERE p.group_id=?2 AND p.root_message_id=?4 AND p.parent_run_id IS ?5 AND p.rowid<h.pos
              AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=h.id AND kind='rule_revised')
         )
         SELECT h.id,CASE WHEN ?6 AND h.same AND h.include_output THEN m.content END
         FROM history h JOIN task_runs t ON t.id=h.id
         LEFT JOIN messages m ON m.id=t.output_message_id AND m.parent_run_id=t.id AND m.group_id=t.group_id
              AND m.sender_member_id=t.agent_member_id AND m.status IN ('completed','interrupted')
         WHERE h.id<>?1 ORDER BY h.pos DESC"
    ).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map(
            params![
                run.id,
                run.group_id,
                run.agent_member_id,
                run.root_message_id,
                run.parent_run_id,
                include_output
            ],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .map_err(|e| e.to_string())?;
    let mut results = String::new();
    let mut notes = String::new();
    for row in rows {
        let (id, text) = row.map_err(|e| e.to_string())?;
        if let Some(text) = text {
            let visible = super::handoff::visible_text(&extract_channel_text(&text, "final"));
            if !visible.trim().is_empty() {
                results = recent(&format!("{visible}\n{results}"), 2000);
            }
        }
        let items = super::run_control::appended(conn, &id)?;
        if !items.is_empty() {
            notes = recent(&format!("{}\n{notes}", items.join("\n")), 4000);
        }
        if results.chars().count() >= 2000 && notes.chars().count() >= 4000 {
            break;
        }
    }
    Ok((results, notes))
}

pub(super) fn notes(conn: &Connection, run: &TaskRun) -> AppResult<String> {
    Ok(history(conn, run, false)?.1)
}

pub(crate) fn context(conn: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    let (results, notes) = history(conn, run, true)?;
    if notes.is_empty() && results.is_empty() {
        return Ok(None);
    }
    let mut prompt = String::new();
    if !results.is_empty() {
        prompt.push_str(&format!("\n\n上轮已产生的输出（仅供参考，继续前先核对实际进度，不要重复已完成的操作）：\n{results}"));
    }
    if !notes.is_empty() {
        prompt.push_str(&format!("\n用户追加指令（按发送顺序）：\n{notes}"));
    }
    Ok(Some(prompt))
}

fn recent(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let tail: Vec<_> = text.chars().rev().take(limit - 1).collect();
    std::iter::once('…').chain(tail.into_iter().rev()).collect()
}
