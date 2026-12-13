use crate::{
    agents::cli_switch::{self, Input},
    db::{self, AppResult},
    models::Member,
    AppState,
};
use rusqlite::TransactionBehavior;
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub fn switch_member_cli(
    group_id: String,
    member_id: String,
    input: Input,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<Member> {
    write(&state, &app, &group_id, |tx| {
        cli_switch::apply(tx, &group_id, &member_id, input)
    })
}

#[tauri::command]
pub fn set_member_cli_setting(
    group_id: String,
    member_id: String,
    input: cli_switch::setting::Setting,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<Member> {
    write(&state, &app, &group_id, |tx| {
        cli_switch::setting::update(tx, &group_id, &member_id, input, true)
    })
}

fn write(
    state: &AppState,
    app: &AppHandle,
    group_id: &str,
    apply: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<Member, cli_switch::Error>,
) -> AppResult<Member> {
    let mut c = db::open_db(&state.db_path)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let saved = apply(&tx).map_err(|e| e.message().to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    let _ = app.emit(
        "chat-event",
        serde_json::json!({"kind":"group_updated","groupId":group_id}),
    );
    Ok(saved)
}
