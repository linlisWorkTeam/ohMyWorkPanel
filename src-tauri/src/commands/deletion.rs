use crate::{
    db::{self, AppResult},
    groups::deletion::{self, Preview, Receipt},
    AppState,
};
use tauri::{Emitter, State};

#[tauri::command]
pub fn preview_group_deletion_cmd(
    group_id: String,
    state: State<'_, AppState>,
) -> AppResult<Preview> {
    let mut c = db::open_db(&state.db_path)?;
    deletion::preview(&mut c, None, &group_id).map_err(|e| e.message().to_owned())
}

#[tauri::command]
pub fn delete_project_group_cmd(
    group_id: String,
    name: String,
    confirmation: String,
    state: State<'_, AppState>,
) -> AppResult<Receipt> {
    let mut c = db::open_db(&state.db_path)?;
    let applied = deletion::apply(&mut c, None, &group_id, &name, &confirmation)
        .map_err(|e| e.message().to_owned())?;
    let receipt = applied.finish(&super::to_scheduler(state.inner(), &state.app_handle));
    let _ = state.app_handle.emit(
        "chat-event",
        serde_json::json!({"kind":"group_deleted","groupId":group_id,"ts":db::now()}),
    );
    Ok(receipt)
}
