//! A completed output and the tasks or handoffs it authorizes commit together.
use super::{delegation, handoff};
use crate::db::{self, insert_run_event, now, AppResult};
use crate::message_content::extract_channel_text;
use crate::models::TaskRun;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

fn run_by_id(conn: &Connection, id: &str) -> AppResult<TaskRun> {
    conn.query_row(
        &format!("{} WHERE id=?1", db::RUN_SELECT),
        [id],
        db::run_from_row,
    )
    .map_err(|e| e.to_string())
}

fn final_output(conn: &Connection, run: &TaskRun) -> AppResult<String> {
    let content:String=conn.query_row(
        "SELECT content FROM messages WHERE id=?1 AND group_id=?2 AND sender_member_id=?3 AND parent_run_id=?4",
        params![run.output_message_id,run.group_id,run.agent_member_id,run.id],|r|r.get(0),
    ).map_err(|e|e.to_string())?;
    Ok(extract_channel_text(&content, "final"))
}

fn publish(conn: &Connection, run: &TaskRun, output: &str) -> AppResult<()> {
    let depth = db::get_settings_from(conn)?.max_delegation_depth;
    handoff::record(conn, run, output)?;
    delegation::on_completed(conn, run, output, depth)
}

fn decide(conn: &Connection, id: &str, decision: &str, reviewer: &str) -> AppResult<bool> {
    let status = match decision {
        "approved" => "completed",
        "rejected" => "changes_requested",
        _ => return Err("无效的审查决定。".into()),
    };
    if !db::set_run_review(conn, id, decision, status)? {
        return Ok(false);
    }
    insert_run_event(
        conn,
        id,
        &format!("review_{decision}"),
        &serde_json::json!({"reviewer":reviewer,"decision":decision}).to_string(),
    )?;
    if decision == "approved" {
        let run = run_by_id(conn, id)?;
        if run.output_message_id.is_some() {
            let output = final_output(conn, &run)?;
            publish(conn, &run, &output)?;
        }
    }
    Ok(true)
}

pub(crate) fn human_review(conn: &Connection, id: &str, decision: &str) -> AppResult<bool> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let changed = decide(&tx, id, decision, "human")?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(changed)
}

/// Only the designated reviewer's reply to this parent's output can resolve it.
/// Matching a substring such as "NOT APPROVED" can incorrectly release work.
fn review_parent(conn: &Connection, run: &TaskRun, output: &str) -> AppResult<bool> {
    let Some(parent_id) = run.parent_run_id.as_ref() else {
        return Ok(false);
    };
    let state: Option<String> = conn
        .query_row(
            "SELECT review_status FROM task_runs WHERE id=?1 AND group_id=?2
         AND output_message_id=?3 AND reviewer_member_id=?4 AND review_status IS NOT NULL",
            params![
                parent_id,
                run.group_id,
                run.root_message_id,
                run.agent_member_id
            ],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(state) = state else { return Ok(false) };
    if state == "pending" {
        let mut approved = false;
        for line in handoff::command_lines(output, "").filter_map(|(_, line)| line) {
            let marker = line.trim_matches('*');
            if marker.to_ascii_uppercase().starts_with("CHANGES_REQUESTED") {
                approved = false;
                break;
            }
            approved |= marker.eq_ignore_ascii_case("APPROVED");
        }
        decide(
            conn,
            parent_id,
            if approved { "approved" } else { "rejected" },
            &run.agent_member_id,
        )?;
    }
    Ok(true)
}

pub(crate) fn finish(conn: &mut Connection, id: &str) -> AppResult<Option<(String, bool)>> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let mut run = run_by_id(&tx, id)?;
    if run.status != "running" {
        return Ok(None);
    }
    let output_id = run.output_message_id.clone().ok_or("任务缺少输出消息。")?;
    let output = final_output(&tx, &run)?;
    let is_review = review_parent(&tx, &run, &output)?;
    let reviewer = if is_review {
        None
    } else {
        delegation::reviewer(&tx, &run, &output)?
    };
    let pending = reviewer.is_some();
    let status = if pending {
        "awaiting_review"
    } else {
        "completed"
    };
    tx.execute(
        "UPDATE messages SET content=CASE WHEN length(content)=0 THEN '已完成。' ELSE content END,status='completed' WHERE id=?1",
        [&output_id],
    ).map_err(|e|e.to_string())?;
    tx.execute(
        "UPDATE task_runs SET status=?1,completed_at=?2,review_status=?3,reviewer_member_id=?4 WHERE id=?5",
        params![status,now(),pending.then_some("pending"),reviewer,id],
    ).map_err(|e|e.to_string())?;
    if let Some(member) = reviewer {
        insert_run_event(
            &tx,
            id,
            status,
            &serde_json::json!({"reviewer":member}).to_string(),
        )?;
        db::create_task_run(
            &tx,
            &run.group_id,
            &output_id,
            &member,
            Some(id),
            run.depth + 1,
        )?;
    } else {
        insert_run_event(&tx, id, status, "{}")?;
        if !is_review {
            run.status = status.into();
            let stored = if output.is_empty() {
                final_output(&tx, &run)?
            } else {
                output
            };
            publish(&tx, &run, &stored)?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(Some((output_id, pending)))
}
