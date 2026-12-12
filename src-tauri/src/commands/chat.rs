//! 聊天 / 运行 IPC 命令（P4 入口瘦身）。
//!
//! 从 commands.rs 拆出；对外路径仍为 commands::<name>（由 mod.rs 重导出）。

use super::*;
use crate::groups::{
    dispatch::{Dispatch, SendError},
    git_actions,
    queue::QueueAction,
    queue_access, waiting,
};

#[tauri::command]
pub fn list_messages_before(
    group_id: String,
    before_created_at: i64,
    before_id: String,
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> AppResult<crate::models::MessagePage> {
    let conn = open_db(&state.db_path)?;
    let limit = limit.unwrap_or(50).clamp(1, 200);
    let messages =
        crate::db::get_messages_before(&conn, &group_id, before_created_at, &before_id, limit)?;
    let has_more = messages.len() as i64 >= limit;
    Ok(crate::models::MessagePage {
        messages: crate::db::project_messages_for_client(&conn, messages)?,
        has_more,
    })
}

#[tauri::command]
pub fn get_message_channel_part(
    group_id: String,
    message_id: String,
    channel: String,
    state: State<'_, AppState>,
) -> AppResult<crate::models::MessageChannelPart> {
    let conn = open_db(&state.db_path)?;
    let text = crate::db::get_message_channel_text(&conn, &group_id, &message_id, &channel)?;
    Ok(crate::models::MessageChannelPart {
        message_id,
        channel: crate::message_content::normalize_channel(&channel),
        text,
    })
}

fn dispatch_error(err: SendError) -> String {
    match err {
        SendError::Invalid(e)
        | SendError::Denied(e)
        | SendError::Missing(e)
        | SendError::Storage(e) => e,
    }
}

#[tauri::command]
pub async fn list_agent_git_actions(
    group_id: String,
    state: State<'_, AppState>,
) -> AppResult<git_actions::View> {
    git_actions::list(&open_db(&state.db_path)?, &group_id, None).map_err(dispatch_error)
}

#[tauri::command]
pub async fn decide_agent_git_action(
    group_id: String,
    id: String,
    decision: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<git_actions::View> {
    let view = git_actions::decide(
        &mut open_db(&state.db_path)?,
        &group_id,
        None,
        &id,
        &decision,
    )
    .map_err(dispatch_error)?;
    let sched = to_scheduler(state.inner(), &app);
    crate::scheduler::emit(&sched, ChatEvent::bare("refresh", &group_id));
    schedule_group(sched, group_id);
    Ok(view)
}

#[tauri::command]
pub async fn list_waiting_requests(
    group_id: String,
    state: State<'_, AppState>,
) -> AppResult<Vec<waiting::Waiting>> {
    waiting::list(&open_db(&state.db_path)?, &group_id, None).map_err(dispatch_error)
}

#[tauri::command]
pub async fn save_waiting_request(
    group_id: String,
    input: waiting::Input,
    state: State<'_, AppState>,
) -> AppResult<waiting::Waiting> {
    waiting::save(&mut open_db(&state.db_path)?, &group_id, None, input).map_err(dispatch_error)
}

#[tauri::command]
pub async fn remove_waiting_request(
    group_id: String,
    id: String,
    state: State<'_, AppState>,
) -> AppResult<()> {
    waiting::remove(&mut open_db(&state.db_path)?, &group_id, None, &id).map_err(dispatch_error)
}

#[tauri::command]
pub async fn send_waiting_request(
    group_id: String,
    id: String,
    version_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<SendResult> {
    let sent = waiting::send(
        &mut open_db(&state.db_path)?,
        &group_id,
        None,
        &id,
        &version_id,
    )
    .map_err(dispatch_error)?;
    Ok(emit_dispatch(state.inner(), &app, sent))
}

#[tauri::command]
pub async fn send_message(
    group_id: String,
    sender_member_id: String,
    content: String,
    mention_member_ids: Vec<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<SendResult> {
    let sent = crate::groups::dispatch::send(
        &mut open_db(&state.db_path)?,
        &group_id,
        &sender_member_id,
        content.trim().to_string(),
        &mention_member_ids,
        None,
    )
    .map_err(dispatch_error)?;
    Ok(emit_dispatch(state.inner(), &app, sent))
}

fn emit_dispatch(state: &AppState, app: &AppHandle, sent: Dispatch) -> SendResult {
    let group_id = sent.result.message.group_id.clone();
    for message_id in std::iter::once(sent.result.message.id.clone()).chain(sent.slash_reply_id) {
        let _ = app.emit(
            "chat-event",
            ChatEvent {
                kind: "message_created".into(),
                group_id: group_id.clone(),
                run_id: None,
                message_id: Some(message_id),
                delta: None,
                status: Some("completed".into()),
                error: None,
                channel: None,
                replace: None,
                phase: None,
                elapsed_ms: None,
                total_ms: None,
                seq: None,
                delta_count: None,
                rss_mib: None,
            },
        );
    }
    if !sent.result.run_ids.is_empty() {
        schedule_group(to_scheduler(state, app), group_id);
    }
    sent.result
}

#[tauri::command]
pub async fn queue_action(
    input: QueueAction,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<Option<String>> {
    let result = queue_access::act(&mut open_db(&state.db_path)?, None, &input)?;
    queue_access::after_action(to_scheduler(state.inner(), &app), input);
    Ok(result)
}

#[tauri::command]
pub async fn cancel_run(
    run_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<()> {
    let state = state.inner().clone();
    let mut conn = open_db(&state.db_path)?;
    let Some(info) = queue_access::cancel(&mut conn, None, &run_id)? else {
        return Ok(());
    };
    let remote_cancel = crate::db::get_connecter_cancel_target(&conn, &run_id)?;
    let live_worker = {
        let tokens = state
            .cancellations
            .lock()
            .map_err(|_| "取消锁不可用".to_string())?;
        if let Some(token) = tokens.get(&run_id) {
            token.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    };
    drop(conn);
    if !live_worker {
        if let Some((profile, dispatch_id)) = remote_cancel {
            let _ =
                crate::agents::adapters::connecter_remote::cancel_dispatch(&profile, &dispatch_id)
                    .await;
        }
    }
    let _ = app.emit(
        "chat-event",
        ChatEvent {
            kind: "run_status".into(),
            group_id: info.group_id.clone(),
            run_id: Some(run_id),
            message_id: info.output_message_id,
            delta: None,
            status: Some("cancelled".into()),
            error: None,
            channel: None,
            replace: None,
            phase: None,
            elapsed_ms: None,
            total_ms: None,
            seq: None,
            delta_count: None,
            rss_mib: None,
        },
    );
    schedule_group(to_scheduler(&state, &app), info.group_id);
    Ok(())
}

#[tauri::command]
pub async fn retry_run(
    run_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<String> {
    let state = state.inner().clone();
    let mut conn = open_db(&state.db_path)?;
    let Some((new_id, group_id)) = queue_access::retry(&mut conn, None, &run_id)? else {
        return Err("找不到任务。".to_string());
    };
    drop(conn);
    queue_access::refresh(to_scheduler(&state, &app), group_id);
    Ok(new_id)
}

#[tauri::command]
pub async fn set_run_review(
    run_id: String,
    decision: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<()> {
    let review = match decision.as_str() {
        "approved" | "rejected" => decision.as_str(),
        _ => return Err("decision 仅支持 approved / rejected".to_string()),
    };
    let status = if review == "approved" {
        "completed"
    } else {
        "changes_requested"
    };
    let state = state.inner().clone();
    let conn = open_db(&state.db_path)?;
    let run: TaskRun = conn
        .query_row(
            "SELECT id,group_id,root_message_id,agent_member_id,parent_run_id,depth,status,output_message_id,error_message,review_status,reviewer_member_id,created_at,started_at,completed_at,phase,phase_updated_at FROM task_runs WHERE id=?1",
            params![run_id],
            run_from_row,
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "找不到任务。".to_string())?;
    guide_access::require_visible(&conn, &run.group_id)?;
    if run.status != "awaiting_review" {
        return Err(format!(
            "任务 {} 当前状态 {}，不在待审批状态",
            run_id, run.status
        ));
    }
    if !crate::groups::completion::human_review(&conn, &run_id, review)? {
        return Err("该任务不在待审批状态（可能已被处理）".to_string());
    }
    schedule_group(to_scheduler(&state, &app), run.group_id.clone());
    let _ = app.emit(
        "chat-event",
        ChatEvent {
            kind: "run_status".into(),
            group_id: run.group_id,
            run_id: Some(run_id),
            message_id: run.output_message_id,
            delta: None,
            status: Some(status.into()),
            error: None,
            channel: None,
            replace: None,
            phase: None,
            elapsed_ms: None,
            total_ms: None,
            seq: None,
            delta_count: None,
            rss_mib: None,
        },
    );
    Ok(())
}

fn build_feedback(res: (i64, i64, Option<String>)) -> crate::models::MessageFeedback {
    crate::models::MessageFeedback {
        up: res.0,
        down: res.1,
        my_vote: res.2,
    }
}

/// 消息反馈：vote 为 "up"/"down" 时覆盖当前成员表决，为 None 时清除；返回聚合计数。
#[tauri::command]
pub async fn vote_message(
    message_id: String,
    member_id: String,
    vote: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<crate::models::MessageFeedback> {
    let state = state.inner().clone();
    let conn = open_db(&state.db_path)?;
    guide_access::require_message_visible(&conn, &message_id)?;
    let res = crate::db::vote_message(&conn, &message_id, &member_id, vote.as_deref())?;
    Ok(build_feedback(res))
}

/// 读取某个消息的反馈聚合。
#[tauri::command]
pub async fn get_message_feedback(
    message_id: String,
    member_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::models::MessageFeedback> {
    let state = state.inner().clone();
    let conn = open_db(&state.db_path)?;
    guide_access::require_message_visible(&conn, &message_id)?;
    let res = crate::db::get_message_feedback(&conn, &message_id, &member_id)?;
    Ok(build_feedback(res))
}

/// Only a visible task may expose a delivery card on the local desktop.
#[tauri::command]
pub async fn get_run_delivery(
    run_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::groups::delivery::Delivery> {
    let conn = open_db(&state.db_path)?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    guide_access::require_run_visible(&tx, &run_id)?;
    crate::groups::delivery::get(&tx, &run_id)
}

/// 读取 run 的阶段轨迹（时间线，P2 run 轨迹视图）。
#[tauri::command]
pub async fn get_run_phases(
    run_id: String,
    state: State<'_, AppState>,
) -> AppResult<Vec<crate::models::RunPhaseEntry>> {
    let state = state.inner().clone();
    let conn = open_db(&state.db_path)?;
    guide_access::require_run_visible(&conn, &run_id)?;
    crate::db::list_run_phases(&conn, &run_id)
}
