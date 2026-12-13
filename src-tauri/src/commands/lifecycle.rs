use crate::{
    db::{self, AppResult},
    groups::lifecycle::{self, Preview},
    models::Group,
    AppState,
};
use tauri::{Emitter, State};

#[tauri::command]
pub fn preview_group_archive_cmd(
    group_id: String,
    archived: bool,
    state: State<'_, AppState>,
) -> AppResult<Preview> {
    let mut conn = db::open_db(&state.db_path)?;
    lifecycle::preview(&mut conn, None, &group_id, archived).map_err(|e| e.message().to_owned())
}

#[tauri::command]
pub fn apply_group_archive_cmd(
    group_id: String,
    archived: bool,
    confirmation: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<Group> {
    let conn = db::open_db(&state.db_path)?;
    let result = lifecycle::apply(&conn, None, &group_id, archived, confirmation.as_deref())
        .map_err(|e| e.message().to_owned())?;
    let group = result.signal(&state.cancellations);
    let _ = state.app_handle.emit(
        "chat-event",
        serde_json::json!({"kind":"group_updated","groupId":group_id}),
    );
    Ok(group)
}
