//! 日志 / 经验 IPC 命令（P4 入口瘦身）。
//!
//! 从 commands.rs 拆出；对外路径仍为 commands::<name>（由 mod.rs 重导出）。

use super::*;

#[tauri::command]
pub fn save_experience(
    group_id: String,
    source_member_id: String,
    title: String,
    content: String,
    tags: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<String> {
    save_experience_db(
        &open_db(&state.db_path)?,
        &group_id,
        &source_member_id,
        &title,
        &content,
        tags.as_deref().unwrap_or(""),
    )
}

#[tauri::command]
pub fn query_experiences(
    group_id: String,
    query: Option<String>,
    limit: Option<i64>,
    state: State<'_, AppState>,
) -> AppResult<Vec<Experience>> {
    query_experiences_db(
        &open_db(&state.db_path)?,
        &group_id,
        query.as_deref().unwrap_or(""),
        limit.unwrap_or(20),
    )
}

#[tauri::command]
pub fn delete_experience(id: String, state: State<'_, AppState>) -> AppResult<bool> {
    delete_experience_db(&open_db(&state.db_path)?, &id)
}

// === Logs ===

#[tauri::command]
pub fn list_logs(
    limit: Option<i64>,
    offset: Option<i64>,
    level: Option<String>,
    source: Option<String>,
    since: Option<i64>,
    state: State<'_, AppState>,
) -> AppResult<Vec<LogEntry>> {
    let conn = open_db(&state.db_path)?;
    ready_for_monitor(&conn)?;
    logger::query_logs(
        &conn,
        &LogQuery {
            limit,
            offset,
            level,
            source,
            since,
        },
    )
}

#[tauri::command]
pub fn count_logs(level: Option<String>, state: State<'_, AppState>) -> AppResult<i64> {
    let conn = open_db(&state.db_path)?;
    ready_for_monitor(&conn)?;
    logger::count_logs(&conn, level.as_deref(), None)
}

#[tauri::command]
pub fn clear_logs(state: State<'_, AppState>) -> AppResult<()> {
    let mut conn = open_db(&state.db_path)?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    ready_for_monitor(&tx)?;
    logger::clear_and_record(&tx)?;
    tx.commit().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn platform_report(
    window: crate::operations::monitor::Window,
    state: State<'_, AppState>,
) -> AppResult<crate::operations::monitor::Report> {
    let mut conn = open_db(&state.db_path)?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    ready_for_monitor(&tx)?;
    crate::operations::monitor::report(&tx, window)
}

#[tauri::command]
pub async fn host_metrics(
    state: State<'_, AppState>,
) -> AppResult<crate::operations::host::Sample> {
    ready_for_monitor(&open_db(&state.db_path)?)?;
    crate::operations::host::sample(&state.db_path).await
}

#[tauri::command]
pub async fn runtime_metrics(
    state: State<'_, AppState>,
) -> AppResult<crate::operations::runtime::Report> {
    let inventory = {
        let conn = open_db(&state.db_path)?;
        ready_for_monitor(&conn)?;
        crate::operations::runtime::inventory(&conn, false)?
    };
    inventory.inspect().await
}

use crate::operations::monitor::alerts;

fn ready_for_monitor(conn: &rusqlite::Connection) -> AppResult<()> {
    use crate::accounts::desktop;
    if !matches!(desktop::startup(conn)?, desktop::Startup::Ready { .. }) {
        return Err("请先完成本机管理员初始化。".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn monitor_alerts(state: State<'_, AppState>) -> AppResult<alerts::Alerts> {
    ready_for_monitor(&open_db(&state.db_path)?)?;
    let sample = crate::operations::host::sample(&state.db_path).await?;
    let mut conn = open_db(&state.db_path)?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    ready_for_monitor(&tx)?;
    alerts::snapshot(&tx, sample, crate::db::now())
}

#[tauri::command]
pub fn save_monitor_limits(
    state: State<'_, AppState>,
    edit: alerts::Edit,
) -> AppResult<alerts::Limits> {
    let mut conn = open_db(&state.db_path)?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    ready_for_monitor(&tx)?;
    let result = alerts::save(&tx, edit).map_err(|e| e.message())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

#[tauri::command]
pub async fn search_logs(
    query: logger::search::Query,
    state: State<'_, AppState>,
) -> AppResult<logger::search::Page> {
    let path = state.db_path.clone();
    tokio::task::spawn_blocking(move || {
        let mut c = open_db(&path)?;
        let tx = c.transaction().map_err(|e| e.to_string())?;
        ready_for_monitor(&tx)?;
        logger::search::page(&tx, &query)
    })
    .await
    .map_err(|_| "日志读取失败。".to_string())?
}

#[tauri::command]
pub async fn export_logs(
    app: tauri::AppHandle,
    query: logger::search::Query,
    state: State<'_, AppState>,
) -> AppResult<Option<usize>> {
    use tauri_plugin_dialog::{DialogExt, FilePath};
    let path = state.db_path.clone();
    tokio::task::spawn_blocking(move || {
        ready_for_monitor(&open_db(&path)?)?;
        let selected = app
            .dialog()
            .file()
            .add_filter("JSON", &["json"])
            .set_file_name("workpanel-logs.json")
            .blocking_save_file();
        let destination = match selected {
            Some(FilePath::Path(p)) => p,
            Some(_) => return Err("请选择本地 JSON 文件。".into()),
            None => return Ok(None),
        };
        let mut conn = open_db(&path)?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        ready_for_monitor(&tx)?;
        logger::search::export::save(&tx, &query, &destination).map(Some)
    })
    .await
    .map_err(|_| "日志导出失败。".to_string())?
}

#[tauri::command]
pub fn monitor_trace(
    run_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::operations::monitor::trace::Trace> {
    let mut c = open_db(&state.db_path)?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    ready_for_monitor(&tx)?;
    crate::operations::monitor::trace::trace(&tx, &run_id)?.ok_or_else(|| "未找到运行。".into())
}
