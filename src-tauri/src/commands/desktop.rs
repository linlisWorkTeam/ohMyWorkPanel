//! Desktop-only first run. No Web route, password or configuration bundle in responses.
use crate::accounts::desktop::{self, Startup};
use crate::agent_config::{self, CliPresence};
use crate::db::{open_db, AppResult};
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
}

#[tauri::command]
pub async fn desktop_environment(state: State<'_, AppState>) -> AppResult<DesktopEnvironment> {
    if !matches!(desktop_startup(state)?, Startup::Environment { .. }) {
        return Err("当前不在环境初始化步骤。".into());
    }
    tauri::async_runtime::spawn_blocking(|| DesktopEnvironment {
        node_path: crate::adapters::find_executable_on_path("node"),
        clis: agent_config::cli_presence(),
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn finish_desktop_setup(state: State<'_, AppState>) -> AppResult<Startup> {
    desktop::finish(&open_db(&state.db_path)?)
}
