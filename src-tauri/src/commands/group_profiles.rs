use crate::{
    db::{self, AppResult},
    groups::profile::{self, Change, Profile},
    AppState,
};
use rusqlite::TransactionBehavior;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub fn list_group_profiles_cmd(state: State<'_, AppState>) -> AppResult<Vec<Profile>> {
    let mut conn = db::open_db(&state.db_path)?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    profile::list(&tx, None)
}

#[tauri::command]
pub fn update_group_profile_cmd(
    group_id: String,
    name: String,
    avatar: serde_json::Value,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<Profile> {
    let mut conn = db::open_db(&state.db_path)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let saved = profile::update(&tx, None, &group_id, Change { name, avatar })
        .map_err(|e| e.message().to_owned())?;
    tx.commit().map_err(|e| e.to_string())?;
    let _ = app.emit(
        "chat-event",
        serde_json::json!({"kind":"group_updated","groupId":group_id}),
    );
    Ok(saved)
}

#[tauri::command]
pub fn update_group_scene_cmd(
    group_id: String,
    input: crate::groups::scene::Room,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<crate::groups::scene::Room> {
    let mut conn = db::open_db(&state.db_path)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let saved = crate::groups::scene::save(&tx, &group_id, None, input)
        .map_err(|e| e.message().to_owned())?;
    tx.commit().map_err(|e| e.to_string())?;
    let _ = app.emit(
        "chat-event",
        serde_json::json!({"kind":"group_updated","groupId":group_id}),
    );
    Ok(saved)
}

#[tauri::command]
pub fn scene_history_cmd(
    group_id: String,
    page: crate::groups::scene::history::Page,
    state: State<'_, AppState>,
) -> AppResult<crate::groups::scene::history::History> {
    let mut conn = db::open_db(&state.db_path)?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    crate::groups::scene::history::load(&tx, &group_id, None, page)
        .map_err(|e| e.message().to_owned())
}
