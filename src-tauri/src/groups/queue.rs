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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_activity: Option<String>,
    pub running: Option<super::run_control::Running>,
    #[serde(default)]
    pub append_history: HashMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub goal_run_ids: Vec<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collaboration_priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_priority: Option<String>,
    #[serde(default)]
    pub review_decision: bool,
    #[serde(default)]
    pub review_rework: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wave_stage: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision_id: Option<String>,
}

impl QueueItem {
    const NORMAL: u8 = 4;
    // Only an explicit manual jump can run while another item is pending.
    // The automatic tier affects ordering, never that permission.
    fn tier(&self) -> u8 {
        if self.priority {
            0
        } else if self.review_rework || self.review_decision {
            1
        } else {
            match self
                .collaboration_priority
                .as_deref()
                .or(self.goal_priority.as_deref())
            {
                Some("resume") => 2,
                Some("high") => 3,
                Some("low") => 5,
                _ => Self::NORMAL,
            }
        }
    }
}

// An output is a valid parent link only if its author, message and run
// agree on the group and run IDs. All siblings share the original user
// message, even when a review or delegate has a different immediate root.
pub(crate) const REQUESTS: &str = "
WITH RECURSIVE requests(id,root,sender,agent,output,depth) AS (
    SELECT t.id,m.id,u.id,t.agent_member_id,t.output_message_id,t.depth
    FROM task_runs t
    JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
    JOIN members u ON u.id=m.sender_member_id AND u.group_id=t.group_id
    WHERE t.group_id=?1 AND t.depth=0 AND t.parent_run_id IS NULL
      AND (u.kind='user' OR (u.id=t.agent_member_id AND u.kind IN ('agent','chatbot')
           AND EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='collab_request')))
      AND m.parent_run_id IS NULL AND m.status='completed'
      AND t.id IN (SELECT run_id FROM run_events WHERE kind IN ('user_dispatch','goal_round'))
    UNION ALL
    SELECT child.id,p.root,p.sender,child.agent_member_id,child.output_message_id,child.depth
    FROM requests p JOIN task_runs child ON child.parent_run_id=p.id
    JOIN messages m ON m.id=p.output AND m.parent_run_id=p.id AND m.sender_member_id=p.agent
    WHERE child.group_id=?1 AND child.depth=p.depth+1 AND child.root_message_id=m.id
      AND m.group_id=?1 AND m.status='completed'
      AND child.id IN (SELECT run_id FROM run_events
        WHERE kind IN ('delegated','delegation_summary','review_request','review_decision'))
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
        "SELECT CASE WHEN json_valid(payload) THEN json_extract(payload,'$.instruction') END FROM run_events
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
    state.git_activity = db::get_setting_str(conn, &format!("group.git.activity.{group_id}"))?;
    state.running = super::run_control::running(conn, group_id)?;
    state.goal_run_ids = readiness::task_ids(conn, group_id, ["goal_round", "goal_round"])?;
    // Match the task window used in group_state, including retries whose
    // user message is older than the visible message window.
    let mut stmt = conn
        .prepare(
            "SELECT run_id,CASE WHEN json_valid(payload) THEN json_extract(payload,'$.instruction') END FROM run_events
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
            MAX(kind='review_decision') AS decision,
            MAX(CASE WHEN kind='goal_round' AND json_valid(payload) THEN
                CASE json_extract(payload,'$.priority')
                    WHEN 'high' THEN 'high' WHEN 'normal' THEN 'normal' WHEN 'low' THEN 'low'
                END
            END) AS goal_priority,
            MAX(kind='review_rework') AS rework,
            MAX(CASE WHEN kind='wave_step' AND json_valid(payload) THEN json_extract(payload,'$.stage')
                     WHEN kind='version_precheck' THEN 'precheck' END) AS wave_stage,
            MAX(CASE WHEN kind='retry_of' AND json_valid(payload) THEN json_extract(payload,'$.runId') END) AS retry,
            MAX(CASE WHEN kind='queue_instruction' THEN rowid END) AS edit
          FROM run_events
          WHERE kind IN ('queue_pending','queue_resolved','queue_terminated','queue_instruction','review_decision','review_rework','retry_of','wave_step','version_precheck','goal_round')
          GROUP BY run_id
        )
        SELECT t.id,t.agent_member_id,r.sender,t.error_message,t.status='queued',
               CASE WHEN ?2 THEN m.content ELSE '' END,m.parent_run_id IS NOT NULL,
               CASE WHEN ?2 AND json_valid(e.payload) THEN json_extract(e.payload,'$.instruction') END,t.status='interrupted',
               COALESCE(marks.decision,0),
               -- Inherit scheduling order without recording a new rework round.
               -- A retry may change the assignee but never the group or origin.
               CASE WHEN marks.retry IS NULL THEN COALESCE(marks.rework,0) ELSE EXISTS (
                 WITH RECURSIVE attempts(id,pos) AS (
                   SELECT t.id,t.rowid
                   UNION
                   SELECT p.id,p.rowid FROM attempts a
                   JOIN marks link ON link.run_id=a.id
                   JOIN task_runs p ON p.id=link.retry
                   WHERE p.group_id=t.group_id AND p.root_message_id=t.root_message_id
                     AND p.parent_run_id IS t.parent_run_id AND p.depth=t.depth AND p.rowid<a.pos
                 )
                 SELECT 1 FROM attempts a JOIN marks mark ON mark.run_id=a.id WHERE mark.rework=1
               ) END,marks.wave_stage,
               EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind IN ('collab_request','collab_result')),marks.goal_priority
        FROM requests r JOIN task_runs t ON t.id=r.id
        JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
        LEFT JOIN marks ON marks.run_id=t.id LEFT JOIN run_events e ON marks.edit=e.rowid
        WHERE t.status='queued' OR (t.status IN ('failed','cancelled','interrupted')
          AND marks.failure>0 AND marks.resolved=0 AND marks.decision=0)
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
                r.get::<_, bool>(12)?,
                QueueItem {
                    priority: queued && ranks.get(id.as_str()).is_some_and(|&i| i < order.jumps),
                    run_id: id,
                    agent_member_id: r.get(1)?,
                    requester_member_id: r.get(2)?,
                    error: r.get(3)?,
                    resumable: r.get(8)?,
                    collaboration_priority: None,
                    goal_priority: r.get(13)?,
                    review_decision: r.get(9)?,
                    review_rework: r.get(10)?,
                    wave_stage: r.get(11)?,
                    conflict_keywords: Vec::new(),
                    appended: vec![],
                    instruction,
                },
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut state = QueueState::default();
    for row in rows {
        let (queued, direct, mut item) = row.map_err(|e| e.to_string())?;
        if queued && direct {
            item.collaboration_priority = super::collaboration::priority(conn, &item.run_id)?;
        }
        if with_text {
            if let Some(visible) = crate::goals::scheduler_adapter::review_input(
                conn,
                &item.run_id,
                &item.instruction,
            )? {
                item.instruction = visible;
            }
        }
        if with_text && super::collaboration::isolated(conn, &item.run_id)? {
            item.instruction = "跨群协作的独立任务，内容请查看协作卡片。".into();
        }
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
        (
            item.tier(),
            ranks
                .get(item.run_id.as_str())
                .copied()
                .unwrap_or(usize::MAX),
        )
    });
    Ok(state)
}

pub(super) fn paused(c: &Connection, group: &str) -> AppResult<bool> {
    Ok(!load(c, group, false)?.pending.is_empty())
}

mod readiness;
pub(crate) mod withdrawal;
pub(crate) use readiness::{isolated_ids, next};

pub(crate) fn write_instruction(conn: &Connection, id: &str, text: &str) -> AppResult<()> {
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

pub(super) fn abandon_workflow(conn: &Connection, id: &str, reason: &str) -> AppResult<()> {
    crate::workflow::wave::abandon(conn, id, reason)?;
    crate::workflow::precheck::abandon(conn, id, reason)
}

fn cancel_waiting(conn: &Connection, id: &str) -> AppResult<()> {
    db::cancel_run_in_tx(conn, id)?.ok_or("等待任务已发生变化。")?;
    abandon_workflow(conn, id, "本轮等待任务已取消。")?;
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
        super::review_context::discard(conn, &run_id)?;
        // A running sibling may finish later. Its output is retained but
        // completion must not publish another delegation for this request.
        db::insert_run_event(conn, &run_id, "queue_terminated", "{}")?;
        abandon_workflow(conn, &run_id, "当前需求已终止。")?;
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
    super::retirement::writable(conn, agent)?;
    let role: String = conn
        .query_row(
            "SELECT kind FROM run_events WHERE run_id=?1 AND kind IN
             ('review_request','delegation_summary','delegated','user_dispatch') LIMIT 1",
            [&item.run_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if agent != item.agent_member_id
        && item
            .wave_stage
            .as_deref()
            .is_some_and(|stage| stage != "work")
    {
        return Err("本轮规划和验收必须由管理员执行。".into());
    }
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
    let (new_id, _) =
        db::retry_run_as_in_tx(conn, &item.run_id, Some(agent))?.ok_or("原任务不存在。")?;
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
    let mut state = load(conn, group, false)?;
    let index = state
        .waiting
        .iter()
        .position(|item| item.run_id == new)
        .ok_or("找不到接续任务。")?;
    let item = state.waiting.remove(index);
    super::retirement::writable(conn, &item.agent_member_id)?;
    if old != new {
        if let Some(text) = instruction(conn, old)? {
            write_instruction(conn, &new, &text)?;
        }
    }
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
        .any(|pair| pair[0].tier() > pair[1].tier())
    {
        return Err("只能在相同优先级内调整顺序，跨级请使用插队。".into());
    }
    Ok(())
}

/// The transport has already checked caller permissions in this transaction.
/// Validate state again here, before allowing a stale request to change a run.
pub(crate) fn apply(conn: &Connection, action: &QueueAction) -> AppResult<Option<String>> {
    let group = &action.group_id;
    if db::group_archived(conn, group)? {
        return Err(db::ARCHIVED_WORK.into());
    }
    let mut state = load(
        conn,
        group,
        matches!(action.action.as_str(), "retry" | "resume"),
    )?;
    let id = action.run_id.as_deref().unwrap_or_default();
    if matches!(action.action.as_str(), "edit" | "retry" | "resume")
        && crate::goals::scheduler_adapter::related(conn, id)?
    {
        return Err("目标任务不能修改、转派或重试。".into());
    }
    if matches!(action.action.as_str(), "edit" | "retry" | "resume")
        && super::knowledge::marked(conn, id)?
    {
        return Err("项目知识请求不能修改、转派或重放，请重新发送。".into());
    }
    if matches!(action.action.as_str(), "edit" | "retry" | "resume")
        && super::collaboration::isolated(conn, id)?
    {
        return Err("跨群协作任务不能修改、转派或重复执行。".into());
    }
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
                "skip" => {
                    super::review_context::release(conn, id)?;
                    resolve(conn, id, "skip", None)?;
                    abandon_workflow(conn, id, "本轮任务已跳过，尚未通过验收。")?;
                }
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
        "reorder" => {
            let order = action.order.as_deref().ok_or("缺少完整顺序。")?;
            reorder(&mut state.waiting, order)?;
            let retiring: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM json_each(?1) j JOIN task_runs t ON t.id=j.value
                     JOIN app_settings s ON s.key='member.retiring.'||t.agent_member_id)",
                    [serde_json::to_string(order).map_err(|e| e.to_string())?],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if retiring {
                return Err(super::retirement::RETIRING.into());
            }
        }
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
            if action.action != "cancel" {
                super::retirement::writable(conn, &state.waiting[index].agent_member_id)?;
            }
            match action.action.as_str() {
                "jump" => {
                    db::require_available_executor(conn, &state.waiting[index].agent_member_id)?;
                    let mut item = state.waiting.remove(index);
                    item.priority = true;
                    state.waiting.insert(0, item);
                    db::insert_run_event(conn, id, "queue_jump", "{}")?;
                }
                "edit" if state.waiting[index].review_decision => {
                    return Err("管理员决策不能修改指令。".into());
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
    mod retirement;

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
    fn paused_wave_waits_across_restart_even_when_prioritized() {
        let (file, conn) = fixture();
        let paused = enqueue(&conn, "m1", "a");
        let other = enqueue(&conn, "m2", "b");
        conn.execute_batch(
            "INSERT INTO waves(id,version_id,group_id,idx,title,status,play_state,created_at,updated_at)
             VALUES('w','v','g',1,'First','paused','paused',1,1);",
        ).unwrap();
        db::insert_run_event(
            &conn,
            &paused,
            "wave_step",
            r#"{"stage":"check","waveId":"w"}"#,
        )
        .unwrap();
        act(&conn, action("jump", &paused)).unwrap();
        drop(conn);
        let conn = db::open_db(file.path()).unwrap();
        let waiting = snapshot(&conn, "g").unwrap().waiting;
        assert!(waiting[0].priority);
        assert_eq!(waiting[0].wave_stage.as_deref(), Some("check"));
        assert_eq!(next(&conn, "g").unwrap().unwrap().0, other);
        fail(&conn, &other);
        assert_eq!(next(&conn, "g").unwrap(), None);
        conn.execute("UPDATE waves SET play_state='playing' WHERE id='w'", [])
            .unwrap();
        assert_eq!(next(&conn, "g").unwrap().unwrap().0, paused);
        fail(&conn, &paused);
        let mut retry = action("retry", &paused);
        retry.agent_member_id = Some("c".into());
        assert!(act(&conn, retry).unwrap_err().contains("管理员"));
        assert_eq!(snapshot(&conn, "g").unwrap().pending.len(), 2);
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

    fn decision(conn: &Connection) -> (String, String) {
        let parent = enqueue(conn, "m1", "b");
        conn.execute("UPDATE groups SET admin_member_id='a' WHERE id='g'", [])
            .unwrap();
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
             VALUES('out','g','b',?1,'work','completed',1)",[&parent]
        ).unwrap();
        conn.execute(
            "UPDATE task_runs SET status='awaiting_review',review_status='pending',output_message_id='out' WHERE id=?1",
            [&parent]
        ).unwrap();
        let id = db::create_task_run(conn, "g", "out", "a", Some(&parent), 1).unwrap();
        db::insert_run_event(conn, &id, "review_decision", "{}").unwrap();
        (parent, id)
    }

    #[test]
    fn review_priority_is_stable_across_reorder_restart_and_background_fifo() {
        let (file, conn) = fixture();
        let background = db::create_task_run(&conn, "g", "m1", "a", None, 0).unwrap();
        let normal = enqueue(&conn, "m2", "b");
        let rework = enqueue(&conn, "m3", "b");
        db::insert_run_event(&conn, &rework, "review_rework", "{}").unwrap();
        place_followup(&conn, "g", &rework, rework.clone()).unwrap();
        assert_eq!(head(&conn), Some(rework.clone()));
        let mut order = action("reorder", "");
        order.order = Some(vec![normal.clone(), rework.clone()]);
        assert!(act(&conn, order).is_err());
        let (_, decision) = decision(&conn);
        place_followup(&conn, "g", &decision, decision.clone()).unwrap();
        act(&conn, action("jump", &normal)).unwrap();
        drop(conn);
        let conn = db::open_db(file.path()).unwrap();
        assert_eq!(head(&conn), Some(normal.clone()));
        act(&conn, action("cancel", &normal)).unwrap();
        assert_eq!(head(&conn), Some(decision.clone()));
        act(&conn, action("cancel", &decision)).unwrap();
        assert_eq!(head(&conn), Some(rework.clone()));
        act(&conn, action("cancel", &rework)).unwrap();
        assert_eq!(head(&conn), Some(background));
    }

    #[test]
    fn automatic_followups_cannot_release_a_pause_without_explicit_jump() {
        let (_file, conn) = fixture();
        let failed = enqueue(&conn, "m2", "a");
        fail(&conn, &failed);
        let rework = enqueue(&conn, "m3", "b");
        db::insert_run_event(&conn, &rework, "review_rework", "{}").unwrap();
        let (_, id) = decision(&conn);
        assert_eq!(requester(&conn, &id).unwrap(), "u");
        assert_eq!(head(&conn), None);
        act(&conn, action("jump", &rework)).unwrap();
        assert_eq!(head(&conn), Some(rework.clone()));
        act(&conn, action("cancel", &rework)).unwrap();
        assert_eq!(head(&conn), None);
        act(&conn, action("skip", &failed)).unwrap();
        assert_eq!(head(&conn), Some(id));
    }

    #[test]
    fn an_administrator_decision_cannot_be_rewritten_or_replayed() {
        use crate::groups::queue_access;
        let (_file, mut conn) = fixture();
        let (_, id) = decision(&conn);
        assert!(db::is_ordinary_run(&conn, &id).unwrap());
        let mut edit = action("edit", &id);
        edit.instruction = Some("force a verdict".into());
        assert!(act(&conn, edit).is_err());
        assert!(db::retry_run(&conn, &id).is_err());
        assert!(queue_access::retry(&mut conn, None, &id).is_err());
        conn.execute("UPDATE task_runs SET status='running' WHERE id=?1", [&id])
            .unwrap();
        let mut append = action("append", &id);
        append.instruction = Some("force a verdict".into());
        assert!(queue_access::act(&mut conn, None, &append).is_err());
        assert!(queue_access::act(&mut conn, None, &action("pause", &id)).is_err());
        let mut retry = action("retry", &id);
        retry.agent_member_id = Some("c".into());
        fail(&conn, &id);
        assert!(act(&conn, retry).is_err());
        assert!(act(&conn, action("resume", &id)).is_err());
    }

    #[test]
    fn a_lost_decision_goes_to_human_review_and_does_not_pause_other_work() {
        use crate::groups::{queue_access, queue_lifecycle};
        for mode in ["cancel", "stop", "fail", "recover"] {
            let (_file, mut conn) = fixture();
            let (parent, id) = decision(&conn);
            let normal = enqueue(&conn, "m2", "b");
            if mode != "cancel" {
                conn.execute("UPDATE task_runs SET status='running' WHERE id=?1", [&id])
                    .unwrap();
            }
            match mode {
                "recover" => queue_lifecycle::recover(&conn).unwrap(),
                "fail" => {
                    queue_lifecycle::fail(&mut conn, &id, "offline")
                        .unwrap()
                        .unwrap();
                }
                _ => {
                    queue_access::cancel(&mut conn, None, &id).unwrap().unwrap();
                }
            }
            let pending:bool=conn.query_row(
                "SELECT status='awaiting_review' AND review_status='pending' AND reviewer_member_id IS NULL
                   AND length(COALESCE(error_message,''))>0 FROM task_runs WHERE id=?1",[&parent],|r|r.get(0)
            ).unwrap();
            assert!(pending, "{mode} must provide a manual review reason");
            assert!(snapshot(&conn, "g").unwrap().pending.is_empty());
            assert_eq!(head(&conn), Some(normal));
            assert!(queue_access::retry(&mut conn, None, &id).is_err());
            assert!(queue_lifecycle::fail(&mut conn, &id, "late")
                .unwrap()
                .is_none());
        }
    }

    #[test]
    fn decision_cancellation_checks_the_original_requester_and_respects_a_human_verdict() {
        use crate::groups::{queue_access, queue_lifecycle};
        for running in [false, true] {
            let (_file, mut conn) = fixture();
            let (parent, id) = decision(&conn);
            conn.execute_batch(
                "INSERT INTO users(id,username,password_hash,created_at) VALUES
                  ('author','author','x',1),('other','other','x',1);
                 UPDATE members SET auth_user_id='author' WHERE id='u';
                 INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
                    VALUES('peer','g','user','peer','','',1,'other'),('owner','g','user','creator','','',1,NULL);
                 UPDATE groups SET owner_member_id='owner' WHERE id='g';"
            ).unwrap();
            queue_lifecycle::recover(&conn).unwrap();
            let queued = snapshot(&conn, "g").unwrap().waiting;
            assert_eq!(queued[0].run_id, id);
            assert!(queued[0].review_decision && !queued[0].priority);
            if running {
                conn.execute("UPDATE task_runs SET status='running' WHERE id=?1", [&id])
                    .unwrap();
            }
            assert!(matches!(
                queue_access::cancel(&mut conn, Some("other"), &id),
                Err(queue_access::Error::Forbidden(_))
            ));
            assert!(queue_access::human_review(&mut conn, "author", &parent, "approved").unwrap());
            if running {
                queue_access::cancel(&mut conn, Some("author"), &id).unwrap();
            }
            assert!(queue_lifecycle::fail(&mut conn, &id, "late")
                .unwrap()
                .is_none());
            assert!(conn.query_row(
                "SELECT status='completed' AND review_status='approved' AND error_message IS NULL FROM task_runs WHERE id=?1",
                [&parent],|r|r.get::<_,bool>(0)
            ).unwrap());
            let state = snapshot(&conn, "g").unwrap();
            assert!(state.waiting.is_empty() && state.pending.is_empty());
        }
    }

    #[test]
    fn automatic_rework_still_allows_instruction_edits_and_a_user_retry_with_another_agent() {
        let (_file, conn) = fixture();
        let rework = enqueue(&conn, "m1", "b");
        db::insert_run_event(&conn, &rework, "review_rework", "{}").unwrap();
        let mut edit = action("edit", &rework);
        edit.instruction = Some("please fix".into());
        act(&conn, edit).unwrap();
        let state = snapshot(&conn, "g").unwrap();
        assert!(state.waiting[0].review_rework && !state.waiting[0].priority);
        fail(&conn, &rework);
        let mut retry = action("retry", &rework);
        retry.agent_member_id = Some("a".into());
        let next = act(&conn, retry).unwrap().unwrap();
        assert_eq!(
            instruction(&conn, &next).unwrap().as_deref(),
            Some("please fix")
        );
        assert_eq!(super::next(&conn, "g").unwrap(), Some((next, "a".into())));
    }

    #[test]
    fn permitted_and_resumed_attempts_keep_one_rework_round_ahead_of_other_work() {
        use crate::groups::{queue_access, queue_lifecycle, rule_conflicts, rules};
        let (_file, mut conn) = fixture();
        conn.execute(
            "UPDATE members SET auth_user_id='seed-user-root' WHERE id='u'",
            [],
        )
        .unwrap();
        let tx = conn.transaction().unwrap();
        let mut config = rules::read(&tx, "g").unwrap();
        config.conflict_keywords = vec!["third".into()];
        rules::save(&tx, None, &config).unwrap();
        tx.commit().unwrap();
        let _background = db::create_task_run(&conn, "g", "m1", "a", None, 0).unwrap();
        let normal = enqueue(&conn, "m2", "a");
        let rework = enqueue(&conn, "m3", "b");
        db::insert_run_event(&conn, &rework, "review_rework", "{}").unwrap();
        assert!(!rule_conflicts::prepare(&conn, "g", &rework).unwrap());
        let permitted = queue_access::act(&mut conn, None, &action("allow_conflict", &rework))
            .unwrap()
            .unwrap();
        assert_eq!(head(&conn).as_deref(), Some(permitted.as_str()));
        conn.execute(
            "UPDATE task_runs SET status='running' WHERE id=?1",
            [&permitted],
        )
        .unwrap();
        queue_lifecycle::recover(&conn).unwrap();
        assert!(head(&conn).is_none());
        let resumed = act(&conn, action("resume", &permitted)).unwrap().unwrap();
        assert_eq!(head(&conn).as_deref(), Some(resumed.as_str()));
        let item = &snapshot(&conn, "g").unwrap().waiting[0];
        assert!(item.review_rework && !item.priority);
        let mut order = action("reorder", "");
        order.order = Some(vec![normal, resumed]);
        assert!(act(&conn, order).is_err());
        let rounds: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM run_events WHERE kind='review_rework'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rounds, 1);
    }

    #[test]
    fn retry_references_cannot_lend_rework_priority_to_an_unrelated_request() {
        let (_file, conn) = fixture();
        let rework = enqueue(&conn, "m1", "a");
        db::insert_run_event(&conn, &rework, "review_rework", "{}").unwrap();
        let forged = enqueue(&conn, "m2", "a");
        let bad = serde_json::json!({"runId":rework}).to_string();
        db::insert_run_event(&conn, &forged, "retry_of", &bad).unwrap();
        let malformed = enqueue(&conn, "m3", "b");
        db::insert_run_event(&conn, &malformed, "retry_of", "{").unwrap();
        let items = snapshot(&conn, "g").unwrap().waiting;
        assert_eq!(items.len(), 3);
        assert_eq!(items.iter().filter(|i| i.review_rework).count(), 1);
        assert_eq!(items[0].run_id, rework);
    }
}
