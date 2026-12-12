//! Freeze the task input, visible history and experience for the original
//! assignee. Keep this out of client-visible events and never persist the
//! executor's credentials, environment, private channels or full system prompt.
use crate::{db::AppResult, models::TaskRun};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(crate) struct Snapshot {
    output_id: String,
    pub root: String,
    pub history: String,
    pub experience: String,
    pub chatbot: Option<String>,
    pub edit: Option<String>,
}

fn key(id: &str) -> String {
    format!("review.context.v1.{id}")
}

pub(crate) fn capture(
    conn: &Connection,
    run: &TaskRun,
    root: &str,
    history: &str,
    experience: &str,
) -> AppResult<()> {
    let Some(output_id) = &run.output_message_id else {
        return Ok(());
    };
    let eligible: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task_runs t JOIN run_events e ON t.id=e.run_id
            WHERE t.id=?1 AND t.group_id=?2 AND t.agent_member_id=?3 AND t.output_message_id=?4
              AND e.kind IN ('user_dispatch','delegated'))",
            params![run.id, run.group_id, run.agent_member_id, output_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !eligible {
        return Ok(());
    }
    let data = Snapshot {
        output_id: output_id.clone(),
        root: root.to_string(),
        history: history.to_string(),
        experience: experience.to_string(),
        chatbot: None,
        edit: super::queue::instruction(conn, &run.id)?,
    };
    conn.execute(
        "INSERT OR IGNORE INTO app_settings(key,value) VALUES(?1,?2)",
        params![
            key(&run.id),
            serde_json::to_string(&data).map_err(|e| e.to_string())?
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn capture_window(conn: &Connection, run: &TaskRun, window: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE app_settings SET value=json_set(value,'$.chatbot',?2)
            WHERE key=?1 AND json_extract(value,'$.output_id')=?3 AND json_extract(value,'$.chatbot') IS NULL",
        params![key(&run.id),window,run.output_message_id],
    ).map_err(|e|e.to_string())?;
    Ok(())
}

pub(crate) fn load(
    conn: &Connection,
    run: &TaskRun,
    original: &str,
) -> AppResult<Option<Snapshot>> {
    let row: Option<String> = conn
        .query_row(
            "SELECT s.value FROM task_runs t JOIN app_settings s ON s.key=?1
           WHERE t.id=?2 AND t.group_id=?3 AND t.agent_member_id=?4
             AND t.root_message_id=?5 AND t.parent_run_id IS ?6
             AND json_extract(s.value,'$.output_id')=t.output_message_id",
            params![
                key(original),
                original,
                run.group_id,
                run.agent_member_id,
                run.root_message_id,
                run.parent_run_id
            ],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    row.map(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        .transpose()
}

// Never follow the root message alone. Independent mentions on the same
// message may still be under review. Only this attempt's own chain is final.
pub(crate) fn release(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute(
        "WITH RECURSIVE lineage(id) AS (
           SELECT id FROM task_runs WHERE id=?1
           UNION
           SELECT p.id FROM lineage l JOIN task_runs t ON t.id=l.id
            JOIN run_events e ON e.run_id=t.id AND e.kind='retry_of'
            JOIN task_runs p ON p.id=CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.runId') END
           WHERE p.group_id=t.group_id AND p.root_message_id=t.root_message_id
             AND p.parent_run_id IS t.parent_run_id AND p.rowid<t.rowid
         )
         DELETE FROM app_settings WHERE key IN (SELECT ?2||id FROM lineage)",
        params![id,key("")],
    ).map_err(|e|e.to_string())?;
    Ok(())
}

pub(crate) fn discard(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM app_settings WHERE key=?1", [key(id)])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) fn saved(conn: &Connection, run: &TaskRun) -> AppResult<bool> {
    Ok(load(conn, run, &run.id)?.is_some())
}

// The request can be retried, edited or interrupted after the administrator
// sent it back. Keep the approved context and honor any newer user instruction.
pub(crate) fn original(conn: &Connection, run: &TaskRun) -> AppResult<Option<Snapshot>> {
    let Some(ctx) = super::rework::context(conn, run)? else {
        return Ok(None);
    };
    if ctx.original_id == run.id {
        return Ok(None);
    }
    let Some(mut data) = load(conn, run, &ctx.original_id)? else {
        return Err("返工的原始上下文不可用，需要人工处理。".into());
    };
    if super::queue::instruction(conn, &run.id)? != data.edit
        || !super::continuation::inherits_input(conn, run, &ctx.original_id)?
    {
        data.root = super::conversation::input(conn, run)?;
        data.history.clear();
        data.chatbot = None;
    }
    if !ctx.feedback.is_empty() {
        data.root
            .push_str("\n\n以下为返工依据，保留原任务目标，检查前轮实际进度后进行修改。\n");
        data.root.push_str(&ctx.feedback);
    }
    Ok(Some(data))
}
