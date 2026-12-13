use crate::{
    agents::cli_switch::{self, Input},
    agents::{cli_limits, effort, panel_tools},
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
pub fn set_member_model_choice(
    group_id: String,
    member_id: String,
    input: crate::agents::model_choice::Input,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<Member> {
    write(&state, &app, &group_id, |tx| {
        crate::agents::model_choice::update(tx, &group_id, &member_id, input)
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

#[tauri::command]
pub fn get_member_effort(
    group_id: String,
    member_id: String,
    state: State<'_, AppState>,
) -> AppResult<effort::View> {
    let mut c = db::open_db(&state.db_path)?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    effort::get(&tx, &group_id, &member_id).map_err(|e| e.message().to_string())
}

#[tauri::command]
pub fn set_member_effort(
    group_id: String,
    member_id: String,
    input: effort::Input,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<effort::View> {
    write(&state, &app, &group_id, |tx| {
        effort::update(tx, &group_id, &member_id, input)
    })
}

#[tauri::command]
pub fn get_member_cli_limits(
    group_id: String,
    member_id: String,
    state: State<'_, AppState>,
) -> AppResult<cli_limits::View> {
    let mut c = db::open_db(&state.db_path)?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    cli_limits::get(&tx, &group_id, &member_id).map_err(|e| e.message().to_string())
}

#[tauri::command]
pub fn set_member_cli_limits(
    group_id: String,
    member_id: String,
    input: cli_limits::Input,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<cli_limits::View> {
    write(&state, &app, &group_id, |tx| {
        cli_limits::update(tx, &group_id, &member_id, input)
    })
}

#[tauri::command]
pub fn get_member_panel_tools(
    group_id: String,
    member_id: String,
    state: State<'_, AppState>,
) -> AppResult<panel_tools::Permissions> {
    let mut c = db::open_db(&state.db_path)?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    panel_tools::get(&tx, &group_id, &member_id).map_err(|e| e.message().to_string())
}

#[tauri::command]
pub fn set_member_panel_tools(
    group_id: String,
    member_id: String,
    input: panel_tools::Input,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<panel_tools::Permissions> {
    write(&state, &app, &group_id, |tx| {
        panel_tools::update_checked(tx, &group_id, &member_id, input)
    })
}

fn write<R>(
    state: &AppState,
    app: &AppHandle,
    group_id: &str,
    apply: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<R, cli_switch::Error>,
) -> AppResult<R> {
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

#[tauri::command]
pub async fn refresh_member_model_catalog(
    group_id: String,
    member_id: String,
    input: crate::agents::member_catalog::Input,
    state: State<'_, AppState>,
) -> AppResult<crate::agents::member_catalog::Catalog> {
    use crate::agents::member_catalog;
    let read = || {
        let mut c = db::open_db(&state.db_path)?;
        let tx = c.transaction().map_err(|e| e.to_string())?;
        member_catalog::snapshot(&tx, &group_id, &member_id, &input)
            .map_err(|e| e.message().to_string())
    };
    let initial = read()?;
    let models = initial.fetch(true).await;
    initial
        .finish(read()?, models)
        .map_err(|e| e.message().to_string())
}
