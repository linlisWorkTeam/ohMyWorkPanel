//! 桌面工作流复用已认证的本地管理员身份。发送者参数仅用于核对。
use crate::db::AppResult;
use crate::workflow::access::{Kickoff, Versions};
use crate::AppState;
use tauri::{AppHandle, State};

fn versions(state: &AppState) -> Versions<'_> {
    Versions {
        path: &state.db_path,
        user: None,
    }
}

#[tauri::command]
pub async fn select_current_version(
    group_id: String,
    version_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    versions(&state)
        .select(&group_id, &version_id)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn get_version_board(
    group_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::VersionBoard> {
    versions(&state).board(&group_id).map_err(Into::into)
}

#[tauri::command]
pub async fn create_project_version(
    input: crate::workflow::CreateVersionInput,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    versions(&state).create(&input).map_err(Into::into)
}

#[tauri::command]
pub async fn update_version_roadmap(
    version_id: String,
    input: crate::workflow::UpdateRoadmapInput,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    versions(&state)
        .roadmap(&version_id, &input)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn start_version_ask(
    version_id: String,
    sender_member_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<serde_json::Value> {
    versions(&state)
        .kickoff(
            &super::to_scheduler(&state, &app),
            Kickoff::Ask(&version_id),
            &sender_member_id,
        )
        .map_err(Into::into)
}

#[tauri::command]
pub async fn cancel_version_ask(
    version_id: String,
    sender_member_id: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    versions(&state)
        .cancel(&version_id, sender_member_id.as_deref())
        .map_err(Into::into)
}

#[tauri::command]
pub async fn approve_version_waves(
    version_id: String,
    waves: Option<Vec<crate::workflow::ApproveWaveItem>>,
    sender_member_id: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<serde_json::Value> {
    versions(&state)
        .approve(
            &version_id,
            sender_member_id.as_deref(),
            crate::workflow::ApproveWavesInput {
                waves: waves.unwrap_or_default(),
            },
        )
        .map_err(Into::into)
}

#[tauri::command]
pub async fn play_wave(
    wave_id: String,
    sender_member_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<serde_json::Value> {
    versions(&state)
        .kickoff(
            &super::to_scheduler(&state, &app),
            Kickoff::Wave(&wave_id),
            &sender_member_id,
        )
        .map_err(Into::into)
}

#[tauri::command]
pub async fn pause_wave(
    wave_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::Wave> {
    versions(&state).pause_wave(&wave_id).map_err(Into::into)
}

#[tauri::command]
pub async fn advance_wave(
    wave_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::Wave> {
    versions(&state).advance(&wave_id).map_err(Into::into)
}

#[tauri::command]
pub async fn play_version(
    version_id: String,
    sender_member_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<serde_json::Value> {
    versions(&state)
        .kickoff(
            &super::to_scheduler(&state, &app),
            Kickoff::Play(&version_id),
            &sender_member_id,
        )
        .map_err(Into::into)
}

#[tauri::command]
pub async fn pause_version(
    version_id: String,
    state: State<'_, AppState>,
) -> AppResult<serde_json::Value> {
    versions(&state).pause(&version_id).map_err(Into::into)
}

#[tauri::command]
pub async fn release_version(
    version_id: String,
    git_tag: Option<String>,
    sender_member_id: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    versions(&state)
        .release(&version_id, sender_member_id.as_deref(), git_tag)
        .map_err(Into::into)
}
