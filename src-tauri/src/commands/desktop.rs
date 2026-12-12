//! Desktop-only first run. No Web route, password or configuration bundle in responses.
use crate::accounts::desktop::{self, Startup};
use crate::agent_config::{self, CliPresence};
use crate::agents::desktop_setup as setup;
use crate::db::{open_db, AppResult};
use crate::groups::guide;
use crate::AppState;
use serde::Serialize;
use tauri::State;

#[tauri::command]
pub fn desktop_startup(state: State<'_, AppState>) -> AppResult<Startup> {
    desktop::startup(&open_db(&state.db_path)?)
}

#[tauri::command]
pub async fn create_desktop_admin(
    state: State<'_, AppState>,
    username: String,
    password: String,
) -> AppResult<Startup> {
    let path = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        desktop::create_admin(&mut open_db(&path)?, &username, &password)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopEnvironment {
    node_path: Option<String>,
    clis: Vec<CliPresence>,
    confirmed_clis: Vec<String>,
    codex_key_set: bool,
}

#[tauri::command]
pub async fn desktop_environment(state: State<'_, AppState>) -> AppResult<DesktopEnvironment> {
    let (confirmed_clis, codex_key_set) = {
        let conn = open_db(&state.db_path)?;
        setup::require_environment(&conn)?;
        (guide::confirmed(&conn)?, guide::codex_key_set(&conn)?)
    };
    tauri::async_runtime::spawn_blocking(move || DesktopEnvironment {
        confirmed_clis,
        codex_key_set,
        node_path: crate::adapters::find_executable_on_path("node"),
        clis: agent_config::cli_presence(),
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn desktop_resume_setup(state: State<'_, AppState>) -> AppResult<Startup> {
    desktop::resume(&open_db(&state.db_path)?)
}

#[tauri::command]
pub fn desktop_set_cli_confirmed(
    state: State<'_, AppState>,
    cli: String,
    confirmed: bool,
) -> AppResult<()> {
    let detected = agent_config::cli_presence()
        .into_iter()
        .filter(|tool| tool.present)
        .map(|tool| tool.cli)
        .collect::<Vec<_>>();
    guide::set_confirmed(&mut open_db(&state.db_path)?, &cli, confirmed, &detected)
}

#[tauri::command]
pub fn finish_desktop_setup(state: State<'_, AppState>) -> AppResult<Startup> {
    desktop::finish(&open_db(&state.db_path)?)
}

#[tauri::command]
pub async fn desktop_install_cli(state: State<'_, AppState>, cli: String) -> AppResult<()> {
    static INSTALL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = INSTALL
        .try_lock()
        .map_err(|_| "已有安装任务正在运行。".to_string())?;
    setup::check_install(&open_db(&state.db_path)?, &cli)?;
    let (ok, _) = agent_config::run_install(&cli).await;
    if !ok {
        return Err("安装失败。请检查网络、安装权限及所需工具，然后重试。".into());
    }
    if !agent_config::cli_present(&cli) {
        return Err("安装命令已结束，但仍未找到工具。请检查 PATH 或重启面板后重新检测。".into());
    }
    Ok(())
}

#[tauri::command]
pub fn desktop_preview_config(
    state: State<'_, AppState>,
    pending: State<'_, setup::Pending>,
    raw: String,
) -> AppResult<setup::Preview> {
    pending.preview(&open_db(&state.db_path)?, &raw)
}

#[tauri::command]
pub fn desktop_cancel_config(pending: State<'_, setup::Pending>) {
    pending.clear();
}

#[tauri::command]
pub fn desktop_confirm_config(
    state: State<'_, AppState>,
    pending: State<'_, setup::Pending>,
    token: uuid::Uuid,
) -> AppResult<()> {
    pending.confirm(&mut open_db(&state.db_path)?, token)
}
