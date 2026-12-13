//! A conflict is detected while claiming, before creating a worker or output.
//! A one-time permission is bound to a single new run and its exact input.
use super::{
    queue::{self, QueueAction},
    rules::{self, RuleConfig},
};
use crate::{
    db::{self, AppResult},
    message_content::extract_channel_text,
    models::TaskRun,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, PartialEq)]
pub(super) struct Conflict {
    config: RuleConfig,
    agent: String,
    root: String,
    pub instruction: String,
    pub keywords: Vec<String>,
}

fn event(conn: &Connection, id: &str, kind: &str) -> AppResult<Option<Conflict>> {
    let value: Option<String>=conn.query_row(
        "SELECT payload FROM run_events WHERE run_id=?1 AND kind=?2 ORDER BY rowid DESC LIMIT 1",
        params![id,kind],|r|r.get(0)
    ).optional().map_err(|e|e.to_string())?;
    value
        .map(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        .transpose()
}

pub(super) fn pending(conn: &Connection, id: &str) -> AppResult<Option<Conflict>> {
    event(conn, id, "rule_conflict")
}

fn instruction(conn: &Connection, run: &TaskRun) -> AppResult<String> {
    let mut text = if let Some(edited) = queue::instruction(conn, &run.id)? {
        edited
    } else {
        let source: Option<String> = conn
            .query_row(
                "SELECT content FROM messages WHERE id=?1 AND group_id=?2",
                params![run.root_message_id, run.group_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let plain = extract_channel_text(&source.unwrap_or_default(), "final");
        if run.parent_run_id.is_some() {
            super::handoff::visible_text(&plain)
        } else {
            plain
        }
    };
    let notes = super::continuation::notes(conn, run)?;
    if !notes.is_empty() {
        text.push_str("\n\n");
        text.push_str(notes.trim_end());
    }
    Ok(text)
}

pub(crate) fn prepare(conn: &Connection, group: &str, id: &str) -> AppResult<bool> {
    let run = conn
        .query_row(
            &format!(
                "{} WHERE id=?1 AND group_id=?2 AND status='queued'",
                db::RUN_SELECT
            ),
            params![id, group],
            db::run_from_row,
        )
        .map_err(|e| e.to_string())?;
    let config = rules::read(conn, group)?;
    let matched = !config.review_rules.is_empty() || !config.conflict_keywords.is_empty();
    let goal = if matched {
        crate::goals::scheduler_adapter::instruction(conn, id)?
    } else {
        None
    };
    let text = if !matched || goal.is_some() {
        String::new()
    } else {
        instruction(conn, &run)?
    };
    // A quoted message identifier and the quoted reply are not user directions.
    let body = goal.as_deref().unwrap_or_else(|| {
        text.split_once('\n')
            .filter(|(l, _)| l.starts_with("[引用消息 ") && l.trim_end().ends_with(']'))
            .map(|(_, rest)| rest)
            .unwrap_or(&text)
    });
    let keys = rules::conflicts(&config, body);
    if !keys.is_empty() && db::is_ordinary_run(conn, id)? {
        let user: bool=conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind IN ('user_dispatch','queue_instruction','goal_round'))",
            [id], |r|r.get(0)
        ).map_err(|e|e.to_string())?;
        if user || !super::continuation::notes(conn, &run)?.is_empty() {
            let issue = Conflict {
                config: config.clone(),
                agent: run.agent_member_id.clone(),
                root: run.root_message_id.clone(),
                instruction: text.clone(),
                keywords: keys,
            };
            if event(conn, id, "rule_permit")?.as_ref() != Some(&issue) {
                let reason = if goal.is_some() {
                    "目标任务与群规则冲突。".to_string()
                } else {
                    format!(
                        "指令与群规则冲突，命中「{}」。请修改、取消或由创建者单次放行。",
                        issue.keywords.join("、")
                    )
                };
                conn.execute(
                    "UPDATE task_runs SET status='failed', phase='rule_conflict',phase_updated_at=?1,completed_at=?1,
                       error_message=?2 WHERE id=?3 AND status='queued'",params![db::now(),reason,id],
                ).map_err(|e|e.to_string())?;
                db::insert_run_event(
                    conn,
                    id,
                    "rule_conflict",
                    &serde_json::to_string(&issue).map_err(|e| e.to_string())?,
                )?;
                db::insert_run_event(conn, id, "queue_pending", r#"{"reason":"rule_conflict"}"#)?;
                return Ok(false);
            }
        }
    }
    rules::capture(conn, &run, &config, body)?;
    Ok(true)
}

pub(super) fn decide(
    conn: &Connection,
    user: Option<&str>,
    action: &QueueAction,
) -> AppResult<Option<String>> {
    let id = action.run_id.as_deref().ok_or("缺少任务。")?;
    let group = &action.group_id;
    let issue = pending(conn, id)?.ok_or("不是群规则冲突任务。")?;
    if issue.config.group_id != *group
        || !queue::snapshot(conn, group)?
            .pending
            .iter()
            .any(|p| p.run_id == id)
    {
        return Err("冲突已处理或不属于当前群。".into());
    }
    let actor = user.unwrap_or("seed-user-root");
    let next = match action.action.as_str() {
        "cancel_conflict" => {
            conn.execute(
                "UPDATE task_runs SET status='cancelled' WHERE id=?1 AND status='failed'",
                [id],
            )
            .map_err(|e| e.to_string())?;
            super::review_context::release(conn, id)?;
            db::insert_run_event(conn, id, "cancelled", "{}")?;
            queue::abandon_workflow(conn, id, "本轮任务因群规则冲突被取消。")?;
            None
        }
        "allow_conflict" | "revise_conflict" => {
            let new = if super::knowledge::marked(conn, id)? {
                if action.action != "allow_conflict" {
                    return Err("项目知识请求不能修改原指令，请取消后重新发送。".into());
                }
                super::knowledge::permit(conn, id)?
            } else {
                db::retry_run_in_tx(conn, id)?.ok_or("找不到原任务。")?.0
            };
            queue::place_followup(conn, group, id, new.clone())?;
            if action.action == "allow_conflict" {
                if !rules::creator(conn, group, user)? {
                    return Err("仅群创建者能单次放行。".into());
                }
                if action.instruction.is_some() || action.agent_member_id.is_some() {
                    return Err("单次放行不能更改任务。".into());
                }
                db::insert_run_event(
                    conn,
                    &new,
                    "rule_permit",
                    &serde_json::to_string(&issue).map_err(|e| e.to_string())?,
                )?;
            } else {
                let edited = action.instruction.as_deref().ok_or("缺少修改后的指令。")?;
                queue::write_instruction(conn, &new, edited)?;
                db::insert_run_event(conn, &new, "rule_revised", "{}")?;
            }
            Some(new)
        }
        _ => return Err("无效的冲突决策。".into()),
    };
    db::insert_run_event(
        conn,
        id,
        "queue_resolved",
        &serde_json::json!({"action":action.action,"userId":actor,"runId":next}).to_string(),
    )?;
    Ok(next)
}
