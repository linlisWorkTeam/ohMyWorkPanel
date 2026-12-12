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
pub async fn accept_version_suggestion(
    group_id: String,
    run_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    versions(&state)
        .accept_suggestion(&group_id, &run_id)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn preview_version_git(
    version_id: String,
    kind: String,
    value: String,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::git_access::Preview> {
    versions(&state)
        .preview_git(&version_id, &kind, &value)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn set_version_git(
    version_id: String,
    binding: serde_json::Value,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    let preview = serde_json::from_value(binding).map_err(|_| "Git 预览数据无效。")?;
    versions(&state)
        .set_git(&version_id, preview)
        .await
        .map_err(Into::into)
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
    versions(&state).board(&group_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn create_project_version(
    input: crate::workflow::CreateVersionInput,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    versions(&state).create(&input).await.map_err(Into::into)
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
pub async fn decide_version_acceptance(
    version_id: String,
    input: crate::workflow::access::AcceptanceInput,
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::acceptance::Acceptance> {
    versions(&state)
        .accept(&super::to_scheduler(&state, &app), &version_id, &input)
        .map_err(Into::into)
}

#[tauri::command]
pub async fn preview_git_release(
    version_id: String,
    mode: String,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::git_release::Preview> {
    versions(&state)
        .preview_git_release(&version_id, &mode)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn confirm_git_release(
    version_id: String,
    preview_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    versions(&state)
        .confirm_git_release(&version_id, &preview_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn recover_git_release(
    version_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::workflow::ProjectVersion> {
    versions(&state)
        .recover_git_release(&version_id)
        .await
        .map_err(Into::into)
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
