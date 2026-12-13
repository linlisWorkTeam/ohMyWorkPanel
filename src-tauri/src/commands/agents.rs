//! Agent 检测 / OCR / 预设角色 / 成员 API Key IPC 命令（P4 入口瘦身）。
//!
//! 从 commands.rs 拆出；对外路径仍为 commands::<name>（由 mod.rs 重导出）。

use super::*;

#[tauri::command]
pub async fn detect_agent(member_id: String, state: State<'_, AppState>) -> AppResult<String> {
    let conn = open_db(&state.db_path)?;
    let probe = crate::agents::availability::probe(&conn, &member_id)?;
    // ChatBot and mock checks are local. Only the desktop's existing
    // built-in CLI check may ask the configured tool for its version.
    let ready = if let Some(local) = probe.local {
        local
    } else {
        let kind = AdapterKind::parse(&probe.adapter)?;
        let executable = kind.resolve_executable(probe.executable.as_deref())?;
        matches!(tokio::time::timeout(
            Duration::from_secs(5),
            Command::new(&executable).arg("--version").kill_on_drop(true).output(),
        )
        .await, Ok(Ok(output)) if output.status.success())
    };
    probe.save(&conn, &member_id, ready)
}

#[tauri::command]
pub fn ocr_image(image_path: String) -> AppResult<String> {
    crate::ocr::ocr_image(&image_path)
}

/// OCR from a base64-encoded image (e.g. clipboard paste)
#[tauri::command]
pub fn ocr_image_base64(base64_data: String) -> AppResult<String> {
    crate::ocr::ocr_image_base64(&base64_data)
}

#[tauri::command]
pub fn get_preset_roles_command(state: State<'_, AppState>) -> AppResult<Vec<PresetRole>> {
    crate::groups::team::available(&open_db(&state.db_path)?, false)
}

// === PM: Roadmap Items ===

#[tauri::command]
pub async fn set_member_api_key(
    member_id: String,
    api_key: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<Member> {
    let conn = open_db(&state.db_path)?;
    edit_member_profile(&conn, &member_id, || {
        crate::db::set_member_api_key(&conn, &member_id, api_key.as_deref())
    })
}

#[tauri::command]
pub async fn set_member_api_url(
    member_id: String,
    api_url: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<Member> {
    crate::adapters::chatbot::validate_api_url(api_url.as_deref())?;
    let conn = open_db(&state.db_path)?;
    edit_member_profile(&conn, &member_id, || {
        crate::db::set_member_api_url(&conn, &member_id, api_url.as_deref())
    })
}
