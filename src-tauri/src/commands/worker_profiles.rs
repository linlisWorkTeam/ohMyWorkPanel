use crate::{
    agents::worker_profile::{self, Profile, Public},
    db::{self, AppResult},
    AppState,
};
use rusqlite::TransactionBehavior;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub fn list_worker_profiles(
    group_id: String,
    state: State<'_, AppState>,
) -> AppResult<Vec<Public>> {
    let mut c = db::open_db(&state.db_path)?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    worker_profile::list(&tx, &group_id).map_err(|e| e.message().into())
}

#[tauri::command]
pub fn get_worker_profile(
    group_id: String,
    member_id: String,
    state: State<'_, AppState>,
) -> AppResult<Profile> {
    let mut c = db::open_db(&state.db_path)?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    worker_profile::get(&tx, &group_id, &member_id).map_err(|e| e.message().into())
}

#[tauri::command]
pub fn update_worker_profile(
    group_id: String,
    member_id: String,
    input: Profile,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<Profile> {
    let mut c = db::open_db(&state.db_path)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let profile = worker_profile::update(&tx, &group_id, &member_id, input)
        .map_err(|e| e.message().to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    let _ = app.emit(
        "chat-event",
        serde_json::json!({"kind":"group_updated","groupId":group_id}),
    );
    Ok(profile)
}
