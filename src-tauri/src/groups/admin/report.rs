//! Only trusted, group-local state may cross administrator terms.
use crate::db::AppResult;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Report {
    pub(super) progress: String,
    pub(super) pending: String,
    pub(super) versions: String,
    pub(super) goals: String,
    pub(super) decisions: String,
    pub(super) memory: String,
}

/// Never copy message text, instructions, model output or private settings.
/// Use the same validated requester lineage as queue actions. The reviewer
/// must be human or a different Agent in this project, and the decision
/// event must agree with both the persisted verdict and the run's outcome.
fn tasks(c: &Connection, group: &str) -> AppResult<(String, String, String)> {
    let sql = format!(
        "{},
         flags AS (
            SELECT e.run_id,
                MAX(e.kind='queue_pending') pending,
                MAX(e.kind IN ('queue_resolved','queue_terminated')) resolved,
                MAX(e.kind IN ('collab_request','collab_result','review_decision',
                    'knowledge_request','ask_turn')) private,
                SUM(e.kind IN ('review_approved','review_rejected')) verdicts
            FROM run_events e JOIN requests r ON r.id=e.run_id
            WHERE e.kind IN ('queue_pending','queue_resolved','queue_terminated',
                'collab_request','collab_result','review_decision','knowledge_request',
                'ask_turn','review_approved','review_rejected')
            GROUP BY e.run_id
         ),
         private_tree(id) AS (
            SELECT run_id FROM flags WHERE private
            UNION
            SELECT t.id FROM private_tree p JOIN task_runs t ON t.parent_run_id=p.id
            JOIN requests r ON r.id=t.id
         ),
         public AS (
            SELECT t.status,t.review_status,f.pending,f.resolved,
                CASE WHEN f.verdicts=1 AND json_valid(e.payload) THEN
                    json_extract(e.payload,'$.decision')=t.review_status AND (
                       json_extract(e.payload,'$.reviewer')='human' OR EXISTS(
                           SELECT 1 FROM members reviewer
                            WHERE reviewer.group_id=?1 AND reviewer.kind='agent'
                            AND reviewer.id=t.reviewer_member_id AND reviewer.id<>a.id
                            AND reviewer.id=json_extract(e.payload,'$.reviewer')))
                END AS confirmed
            FROM requests r
            JOIN task_runs t ON t.id=r.id AND t.group_id=?1
            JOIN members a ON a.id=r.agent AND a.group_id=?1 AND a.kind IN ('agent','chatbot')
            JOIN members u ON u.id=r.sender AND u.group_id=?1 AND u.kind='user'
            LEFT JOIN flags f ON f.run_id=t.id
            LEFT JOIN run_events e ON f.verdicts=1 AND e.run_id=t.id
                AND e.kind IN ('review_approved','review_rejected') AND e.kind='review_'||t.review_status
            WHERE NOT EXISTS(SELECT 1 FROM private_tree WHERE id=t.id)
              AND (t.output_message_id IS NULL OR EXISTS(
                SELECT 1 FROM messages m WHERE m.id=t.output_message_id AND m.group_id=?1
                    AND m.parent_run_id=t.id AND m.sender_member_id=a.id))
         )
         SELECT COUNT(*) FILTER(WHERE status='completed'),
                COUNT(*) FILTER(WHERE status='running'),
                COUNT(*) FILTER(WHERE status='queued'),
                COUNT(*) FILTER(WHERE status='awaiting_review' AND review_status='pending'),
                COUNT(*) FILTER(WHERE status IN ('interrupted','failed','cancelled') AND pending AND NOT resolved),
                COUNT(*) FILTER(WHERE status='completed' AND review_status='approved' AND confirmed),
                COUNT(*) FILTER(WHERE status='changes_requested' AND review_status='rejected' AND confirmed)
         FROM public",
         crate::groups::queue::REQUESTS
    );
    let [done, running, queued, review, waiting, approved, rejected]: [i64; 7] = c
        .query_row(&sql, [group], |r| {
            Ok([
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ])
        })
        .map_err(|e| e.to_string())?;
    let progress = format!("本群公开任务已完成 {done} 项，执行中 {running} 项。");
    let next = if waiting > 0 {
        "请先核对队列中的暂停原因，等待用户决定。"
    } else if review > 0 {
        "请先核对待审交付，再按权限处理。"
    } else if queued > 0 {
        "请按现有队列跟进，避免重复派发。"
    } else {
        "暂无待处理的队列事项。"
    };
    let pending = format!("排队 {queued} 项，待审 {review} 项，待决 {waiting} 项。{next}");
    let decisions = if approved + rejected == 0 {
        "暂无已确认的任务审查决定。".into()
    } else {
        format!("任务审查通过 {approved} 项、退回 {rejected} 项。后续操作仍需按权限审批。")
    };
    Ok((progress, pending, decisions))
}

// Keep the same read-only and release boundaries as workflow::versions.
// Multiple candidates require user selection, not a guess by creation date.
fn versions(c: &Connection, group: &str) -> AppResult<String> {
    let (released,active,id,status):(i64,i64,Option<String>,Option<String>)=c.query_row(
        "WITH versions AS (
           SELECT id,status,released_at,status<>'released' AND released_at IS NULL AND NOT EXISTS(
             SELECT 1 FROM app_settings WHERE key='version.readonly.'||v.id AND value=v.group_id
           ) AS active FROM project_versions v WHERE v.group_id=?1
         )
         SELECT COUNT(*) FILTER(WHERE status='released' AND released_at IS NOT NULL),
            COUNT(*) FILTER(WHERE active), MIN(id) FILTER(WHERE active), MIN(status) FILTER(WHERE active)
         FROM versions",
         [group],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))
    ).map_err(|e|e.to_string())?;
    let state = match active {
        0 => "暂无当前版本，请先确认下一版本。".to_owned(),
        1 => {
            let code = id
                .and_then(|raw| {
                    uuid::Uuid::parse_str(&raw)
                        .ok()
                        .filter(|u| u.to_string() == raw)
                })
                .map(|id| format!(" {id} "))
                .unwrap_or_default();
            let instruction = match status.as_deref() {
                Some("planning") => "正在规划，请核对需求和路线图。",
                Some("asking") => "正在澄清需求，请等待用户确认。",
                Some("ready") => "已就绪，请核对执行计划。",
                Some("wave_running") => "正在执行，请跟进当前轮次。",
                Some("awaiting_acceptance") => "待验收，请核对交付报告。",
                Some("awaiting_release") => "待发布，请等待用户确认。",
                _ => "的状态需要人工核对。",
            };
            format!("当前版本{code}{instruction}")
        }
        _ => format!("有 {active} 个候选版本，请先由用户选择当前版本。"),
    };
    Ok(format!("已发布 {released} 个版本。{state}"))
}

fn goals(c: &Connection, group: &str) -> AppResult<String> {
    let [active, paused, approval, acceptance]: [i64; 4] = c
        .query_row(
            "SELECT COUNT(*) FILTER(WHERE status='active'),
                COUNT(*) FILTER(WHERE status='paused'),
                COUNT(*) FILTER(WHERE status='awaiting_approval'),
                COUNT(*) FILTER(WHERE status='awaiting_acceptance')
         FROM goals WHERE group_id=?1",
            [group],
            |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?]),
        )
        .map_err(|e| e.to_string())?;
    if active + paused + approval + acceptance == 0 {
        return Ok("暂无进行中、暂停或等待确认的目标。".into());
    }
    let next = if approval + acceptance > 0 {
        "请等待用户确认。"
    } else if paused > 0 {
        "暂停的目标请勿自行恢复。"
    } else {
        "请核对进度与剩余预算。"
    };
    Ok(format!("进行中 {active} 个，暂停 {paused} 个，待审批 {approval} 个，待验收 {acceptance} 个。{next}"))
}

pub(super) fn snapshot(c: &Connection, group: &str) -> AppResult<Report> {
    let (progress, pending, decisions) = tasks(c, group)?;
    Ok(Report {
        progress,
        pending,
        versions: versions(c, group)?,
        goals: goals(c, group)?,
        decisions,
        memory: "新管理员负责维护本群项目知识。仅按授权请求更新，成员个人记忆不移交。".into(),
    })
}

#[cfg(test)]
mod tests;
