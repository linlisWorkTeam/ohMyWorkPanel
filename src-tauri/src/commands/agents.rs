//! Agent 检测 / OCR / 预设角色 / 成员 API Key IPC 命令（P4 入口瘦身）。
//!
//! 从 commands.rs 拆出；对外路径仍为 commands::<name>（由 mod.rs 重导出）。

use super::*;

#[tauri::command]
pub async fn detect_agent(member_id: String, state: State<'_, AppState>) -> AppResult<String> {
    let conn = open_db(&state.db_path)?;
    guide_access::require_member_mutable(&conn, &member_id)?;
    let record = conn
        .query_row(
            "SELECT p.adapter,COALESCE(p.executable_path,''),m.group_id FROM agent_profiles p JOIN members m ON m.id=p.member_id WHERE p.member_id=?1",
            params![member_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "找不到 Agent 配置。".to_string())?;
    crate::db::require_config_writable(&conn, &record.2)?;
    if crate::agents::adapters::connecter_remote::is_connecter_remote(&record.0) {
        let profile = crate::db::get_connecter_provider_profile(&conn, &member_id)?;
        crate::agents::adapters::connecter_remote::validate_stored_profile(&profile)?;
        return save_detection(&conn, &member_id, &record, "ready");
    }
    let spec = crate::adapters::manifest::resolve_adapter(&record.0)?;
    if spec.builtin_kind() == Some(AdapterKind::Mock) {
        return save_detection(&conn, &member_id, &record, "ready");
    }
    let configured = if record.1.trim().is_empty() {
        None
    } else {
        Some(record.1.as_str())
    };
    let executable = spec.resolve_executable(configured)?;
    let status = match tokio::time::timeout(
        Duration::from_secs(5),
        Command::new(&executable).arg("--version").output(),
    )
    .await
    {
        Ok(Ok(output)) if output.status.success() => "ready",
        _ => "unavailable",
    };
    save_detection(&conn, &member_id, &record, status)
}

// Detection runs outside SQLite. Revalidate the original group and executable
// before publishing a late status, without holding a write lock over the CLI.
fn save_detection(
    conn: &rusqlite::Connection,
    id: &str,
    record: &(String, String, String),
    status: &str,
) -> AppResult<String> {
    crate::db::edit_group_config(conn, || {
        guide_access::require_member_mutable(conn, id)?;
        crate::db::require_config_writable(conn, &record.2)?;
        let n = conn
            .execute(
                "UPDATE agent_profiles SET runtime_status=?1,updated_at=?2
             WHERE member_id=?3 AND adapter=?4 AND COALESCE(executable_path,'')=?5
               AND EXISTS(SELECT 1 FROM members WHERE id=?3 AND group_id=?6)",
                params![status, now(), id, record.0, record.1, record.2],
            )
            .map_err(|e| e.to_string())?;
        if n != 1 {
            return Err("Agent 配置已更改，请重新检测。".into());
        }
        Ok(status.into())
    })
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
