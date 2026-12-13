//! Goal IPC 命令（P3 自治循环）。
//!
//! 从 commands.rs 拆出；对外路径仍为 commands::<name>（由 mod.rs 重导出）。

use crate::db::AppResult;
use crate::goals::{
    scheduler_adapter,
    service::{self, Action},
};
use crate::AppState;
use tauri::{AppHandle, State};

use super::to_scheduler;

// === 群组级 Goal（P3 自治循环） ===

#[tauri::command]
pub fn list_goals(
    group_id: String,
    state: State<'_, AppState>,
) -> AppResult<Vec<crate::goals::Goal>> {
    crate::goals::service::list_goals(&state.db_path, &group_id)
}

#[tauri::command]
pub fn get_goal(
    goal_id: String,
    state: State<'_, AppState>,
) -> AppResult<Option<crate::goals::Goal>> {
    crate::goals::service::get_goal(&state.db_path, &goal_id)
}

#[tauri::command]
pub fn create_goal(
    input: crate::goals::CreateGoalInput,
    state: State<'_, AppState>,
) -> AppResult<crate::goals::Goal> {
    service::create_from_input(&state.db_path, input)
}

#[tauri::command]
pub fn decide_goal_acceptance(
    input: crate::goals::AcceptanceInput,
    state: State<'_, AppState>,
) -> AppResult<crate::goals::Goal> {
    let goal_id = input.goal_id.clone();
    mutate(&state, &goal_id, Action::Decide(input))
}

#[tauri::command]
pub fn decide_goal_change(
    input: crate::goals::ChangeInput,
    state: State<'_, AppState>,
) -> AppResult<crate::goals::Goal> {
    let goal_id = input.goal_id.clone();
    mutate(&state, &goal_id, Action::Change(input))
}

#[tauri::command]
pub fn start_goal(goal_id: String, state: State<'_, AppState>) -> AppResult<crate::goals::Goal> {
    mutate(&state, &goal_id, Action::Start)
}

// Every decision can release a queued task. Wake the scheduler on a
// Tokio runtime after the transaction commits, including for sync IPC.
fn mutate(state: &AppState, id: &str, action: Action) -> AppResult<crate::goals::Goal> {
    let goal = service::apply(&state.db_path, id, None, action)?;
    let sched = to_scheduler(state, &state.app_handle);
    let snapshot = goal.clone();
    tauri::async_runtime::spawn(async move {
        scheduler_adapter::refresh(&sched, &snapshot);
    });
    Ok(goal)
}

#[tauri::command]
pub fn pause_goal(goal_id: String, state: State<'_, AppState>) -> AppResult<crate::goals::Goal> {
    mutate(&state, &goal_id, Action::Pause)
}

#[tauri::command]
pub fn approve_goal(goal_id: String, state: State<'_, AppState>) -> AppResult<crate::goals::Goal> {
    mutate(&state, &goal_id, Action::Approve)
}

#[tauri::command]
pub fn abort_goal(goal_id: String, state: State<'_, AppState>) -> AppResult<crate::goals::Goal> {
    mutate(&state, &goal_id, Action::Abort)
}

/// 将本轮交给群队列并返回，用户可在运行期间暂停或终止。
#[tauri::command]
pub async fn advance_goal(
    goal_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<crate::goals::Goal> {
    scheduler_adapter::advance(&to_scheduler(&state, &app), &goal_id, None)
}

/// 开启 / 关闭某个目标的自动推进。
#[tauri::command]
pub fn set_goal_auto_advance(
    goal_id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> AppResult<crate::goals::Goal> {
    mutate(&state, &goal_id, Action::Auto(enabled))
}
