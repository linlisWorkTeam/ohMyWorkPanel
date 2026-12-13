//! 自动更新 IPC 命令（P4 入口瘦身）。
//!
//! 从 commands.rs 拆出；对外路径仍为 commands::<name>（由 mod.rs 重导出）。

use super::*;
use crate::operations::update::package::SESSION;
const BUSY: &str = "正在处理更新，请稍后再试。";

#[tauri::command]
pub async fn check_for_update(
    manifest_url: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<UpdateCheckResult> {
    let current = env!("CARGO_PKG_VERSION").to_owned();
    let mut session = SESSION.try_lock().map_err(|_| BUSY)?;
    let result = crate::operations::update::check(manifest_url.as_deref(), &current).await;
    session.replace(result.as_ref().ok().filter(|r| r.url.is_some()).cloned());
    let update = match result {
        Ok(r) => UpdateCheckResult {
            enabled: true,
            current_version: current,
            latest_version: Some(r.version),
            has_update: r.url.is_some(),
            notes: r.notes,
            download_url: r.url,
            sha256: r.digest,
            error: None,
        },
        Err(error) => UpdateCheckResult {
            enabled: false,
            current_version: current,
            latest_version: None,
            has_update: false,
            notes: None,
            download_url: None,
            sha256: None,
            error: Some(error),
        },
    };
    if let Ok(conn) = open_db(&state.db_path) {
        logger::info(
            &conn,
            "updater",
            &format!(
                "check: enabled={} has_update={}",
                update.enabled, update.has_update
            ),
            None,
        );
    }
    Ok(update)
}

#[tauri::command]
pub async fn download_update(url: String, expected_sha256: Option<String>) -> AppResult<String> {
    SESSION
        .try_lock()
        .map_err(|_| BUSY)?
        .download(&url, expected_sha256.as_deref())
        .await
}

/// 安装前确认活动任务，退出后由临时进程验证安装或恢复。
#[tauri::command(async)]
pub fn exit_and_install(installer_path: String, app: tauri::AppHandle) -> AppResult<()> {
    let mut session = SESSION.try_lock().map_err(|_| BUSY)?;
    let verified = session.claim(&installer_path)?;

    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (verified.path(), app);
        Err("当前系统暂不支持自动安装".into())
    }
    #[cfg(any(windows, target_os = "linux"))]
    {
        #[cfg(target_os = "linux")]
        use crate::operations::update::appimage as supervisor;
        #[cfg(windows)]
        use crate::operations::update::supervisor;
        use std::time::Duration;
        let executable = supervisor::preflight()?;
        #[cfg(target_os = "linux")]
        supervisor::image(verified.path())?;
        use tauri::Manager as _;
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};
        let state = app.state::<AppState>();
        let mut conn = open_db(&state.db_path)?;
        let result = crate::operations::update::running::stop_before_exit(
            &mut conn,
            &state.cancellations,
            |count| {
                matches!(app.dialog().message(format!("有 {count} 个任务正在执行。是否终止这些任务并继续更新？已排队的任务会保留。选择否将取消本次更新。"))
                .title("终止运行中的任务并更新？").buttons(MessageDialogButtons::YesNo).blocking_show_with_result(),MessageDialogResult::Yes)
            },
            || std::thread::sleep(Duration::from_millis(50)),
            || supervisor::handoff(&state.db_path, &executable, &verified),
            Duration::from_secs(15),
        );
        if matches!(result, Ok(true)) {
            app.exit(0);
        } else if result.is_err() && matches!(crate::release_drain::is_enabled(&conn), Ok(false)) {
            if let Ok(groups) = crate::groups::queue_lifecycle::desktop_wakeups(&conn) {
                for group in groups {
                    schedule_group(to_scheduler(&state, &app), group);
                }
            }
            let _ = app.emit("chat-event", crate::models::ChatEvent::bare("refresh", ""));
        }
        result.map(|_| ())
    }
}
