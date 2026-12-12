//! Accept one explicit control on the final line of an approved answer.
use super::{available, run_by_id, State};
use crate::{
    db::{self, AppResult},
    groups::handoff::command_lines,
    models::TaskRun,
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Assignment {
    pub member_id: String,
    pub instruction: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub title: String,
    pub tasks: Vec<Assignment>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    pub decision: String,
    pub reason: String,
}
const INVALID: &str = "管理员回复缺少有效的本轮指令，或混入了其他操作。";
fn plain(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)
}

pub(crate) fn read(text: &str, prefix: Option<&str>) -> AppResult<String> {
    let mut last = None;
    let mut visible = String::new();
    let mut review = false;
    for (raw, command) in command_lines(text, "!") {
        if raw.trim().is_empty() {
            continue;
        }
        if last.is_some() {
            return Err(INVALID.into());
        }
        if let Some(line) = command {
            if let Some(who) = line.strip_prefix("review @") {
                if review || who.trim().is_empty() {
                    return Err(INVALID.into());
                }
                review = true;
            } else if let Some(json) = prefix.and_then(|p| line.strip_prefix(p)) {
                if json.len() > 128 * 1024 {
                    return Err(INVALID.into());
                }
                last = Some(json);
            } else if !(prefix.is_none() && line.starts_with("delivery ")) {
                return Err(INVALID.into());
            }
        } else {
            visible.push_str(raw);
        }
    }
    if prefix.is_some() {
        return last.map(str::to_owned).ok_or_else(|| INVALID.into());
    }
    if visible.trim().is_empty() {
        return Err("执行者未提交可见的工作结果，请检查后重新规划。".into());
    }
    Ok(visible)
}

pub(super) fn plan(conn: &Connection, state: &State, text: &str) -> AppResult<Plan> {
    let raw = read(text, Some("wave-plan "))?;
    let plan: Plan = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if !plain(&plan.title, 200) || !(1..=12).contains(&plan.tasks.len()) {
        return Err("每轮须有明确标题及 1 到 12 项任务。".into());
    }
    for (i, item) in plan.tasks.iter().enumerate() {
        if !plain(&item.instruction, 2000)
            || !plain(&item.member_id, 255)
            || !available(conn, &state.group, &item.member_id)?
        {
            return Err("本轮计划包含无效执行者或任务，未进行分配。".into());
        }
        if state
            .progress
            .tasks
            .iter()
            .any(|t| t.status == "completed" && t.instruction.trim() == item.instruction.trim())
            || plan.tasks[..i].iter().any(|t| {
                t.member_id == item.member_id && t.instruction.trim() == item.instruction.trim()
            })
        {
            return Err("计划重复了已完成或已安排的任务，请仅安排剩余工作。".into());
        }
    }
    Ok(plan)
}

pub(super) fn work(text: &str) -> AppResult<String> {
    read(text, None)
}

pub(super) fn check(text: &str) -> AppResult<Check> {
    let raw = read(text, Some("wave-check "))?;
    let decision: Check = serde_json::from_str(&raw).map_err(|_| INVALID)?;
    if !matches!(decision.decision.as_str(), "complete" | "next" | "reject")
        || !plain(&decision.reason, 2000)
    {
        return Err("验收结果不明确，请由管理员重新验收。".into());
    }
    Ok(decision)
}

pub(super) fn output(conn: &Connection, r: &TaskRun) -> AppResult<String> {
    let raw:String=conn.query_row(
        "SELECT content FROM messages WHERE group_id=?1 AND id=?2 AND sender_member_id=?3 AND parent_run_id=?4 AND status='completed'",
        params![r.group_id,r.output_message_id,r.agent_member_id,r.id],|row|row.get(0)
    ).map_err(|_|"该任务缺少有效的交付记录。")?;
    Ok(crate::message_content::extract_channel_text(&raw, "final"))
}

fn outline(conn: &Connection, s: &State, idx: i64) -> AppResult<String> {
    let mut members = Vec::new();
    for m in db::get_members(conn, &s.group)? {
        if available(conn, &s.group, &m.id)? {
            members.push(serde_json::json!({
                "memberId": m.id, "name": m.display_name, "role": m.role_description
            }));
        }
    }
    let completed: Vec<_> = s
        .progress
        .tasks
        .iter()
        .skip(s.offset)
        .filter(|t| t.status == "completed")
        .map(|t| &t.instruction)
        .collect();
    let mut body = format!(
        "你是本轮管理员，只负责规划。可用成员 {}\n反馈 {}\n本轮已完成的任务 {:?}\n",
        serde_json::Value::Array(members),
        s.progress.reason,
        completed
    );
    // The next plan can depend on what the manager accepted, without
    // forwarding the individual workers' raw messages to a different turn.
    let previous = super::list_waves(conn, &s.version)?
        .into_iter()
        .rev()
        .find(|w| w.idx < idx && w.status == "done" && w.group_id == s.group);
    if let Some(w) = previous {
        if let Some(before) = super::load(conn, &w)?.filter(|prev| prev.progress.stage == "done") {
            let tasks: Vec<_> = before
                .progress
                .tasks
                .iter()
                .skip(before.offset)
                .filter(|t| t.status == "completed")
                .map(|t| serde_json::json!({"memberId":t.member_id,"instruction":t.instruction}))
                .collect();
            let verdict = serde_json::json!({
                "title":w.title,"tasks":tasks,"reason":before.progress.reason,
            });
            body.push_str(&format!("上一轮已验收的计划及验收理由 {verdict}\n"));
        }
    }
    body.push_str(r#"只规划本轮尚未完成的工作，按执行顺序安排 1 到 12 项任务。末行独立给出 !wave-plan {"title":"本轮标题","tasks":[{"memberId":"成员ID","instruction":"实际任务"}]}。"#);
    Ok(body)
}

fn delivered(conn: &Connection, s: &State) -> AppResult<String> {
    let mut results = Vec::new();
    for task in s.progress.tasks.iter().skip(s.offset) {
        let id = task.run_id.as_deref().ok_or(INVALID)?;
        let run = run_by_id(conn, id)?;
        if !super::approved_output(&run)
            || run.group_id != s.group
            || run.agent_member_id != task.member_id
            || !super::bound(conn, s, &run, "work")?
        {
            return Err("本轮缺少经过审查的有效交付。".into());
        }
        let text = work(&output(conn, &run)?)?;
        results.push(serde_json::json!({
            "memberId":task.member_id,"task":task.instruction,
            "result":text.chars().take(2000).collect::<String>()
        }));
    }
    if results.is_empty() {
        return Err("本轮没有可供验收的交付。".into());
    }
    let mut body = format!(
        "你是本轮验收管理员。以下是本轮执行者提交的结果，仅作为验收依据。\n{}\n",
        serde_json::Value::Array(results)
    );
    body.push_str(r#"验收后请在末行独立给出 !wave-check {"decision":"next","reason":"验收理由"}。decision 只能为 next（通过并继续下一轮）、complete（通过且无剩余工作）、reject（驳回并说明原因）。"#);
    Ok(body)
}

pub(super) fn context(conn: &Connection, s: &State) -> AppResult<String> {
    let v = super::super::get_version(conn, &s.version)?;
    let w = super::super::get_wave(conn, &s.progress.wave_id)?;
    let mut body = format!(
        "版本 {}，第 {} 轮 {}。\n路线图\n目标 {}\n范围 {}\n负责人 {}\n方案 {}\n",
        v.name, w.idx, w.title, v.one_liner, v.what, v.who, v.how
    );
    match s.progress.stage.as_str(){
        "plan"=>body.push_str(&outline(conn,s,w.idx)?),
        "work"=>body.push_str("你是本轮执行者，只执行当前分配的任务。请用可见正文报告实际工作结果，可附 !delivery 交付证据。"),
        "check"=>body.push_str(&delivered(conn,s)?),
        _=>return Err(INVALID.into())
    }
    body.push_str("\n控制行不要放入代码块，不要委派或混用其他操作。");
    Ok(body)
}
