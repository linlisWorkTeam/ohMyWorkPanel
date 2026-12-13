//! Hide the window only. The original webview and scheduler stay alive.
//! Native dialogs run off the UI thread and serialize all close requests.
use super::{
    close::{self, Action},
    instance::restore,
};
use crate::{
    db::{open_db, AppResult},
    AppState,
};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::{menu::MenuBuilder, tray::TrayIconBuilder, AppHandle, Manager};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons as Buttons, MessageDialogResult as Answer,
};

const ID: &str = "desktop";
const HIDE: &str = "最小化到托盘";
const EXIT: &str = "退出";
static BUSY: AtomicBool = AtomicBool::new(false);

pub(crate) fn install(app: &tauri::App) -> tauri::Result<()> {
    let enabled = super::autostart::configure(None);
    let startup = tauri::menu::CheckMenuItem::with_id(
        app,
        "login-start",
        "登录时启动",
        true,
        enabled.unwrap_or(false),
        None::<&str>,
    )?;
    let menu = MenuBuilder::new(app)
        .item(&startup)
        .text("show-window", "打开工作台")
        .text("reset-close", "下次关闭时重新询问")
        .separator()
        .text("quit-panel", EXIT)
        .build()?;
    let mut tray = TrayIconBuilder::with_id(ID)
        .tooltip("ohMyWorkPanel")
        .menu(&menu)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "login-start" => {
                if let Err(error) = startup
                    .is_checked()
                    .map_err(std::io::Error::other)
                    .and_then(|next| super::autostart::configure(Some(next)))
                {
                    let _ = startup.set_checked(super::autostart::configure(None).unwrap_or(false));
                    app.dialog()
                        .message(error.to_string())
                        .title("登录时启动设置失败")
                        .show(|_| {});
                }
            }
            "show-window" => restore(app),
            "reset-close" => request(app, Request::Reset),
            "quit-panel" => request(app, Request::Quit),
            _ => (),
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum Request {
    Close,
    Quit,
    Reset,
}

pub(crate) fn request(app: &AppHandle, source: Request) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = handle(&app, source) {
            restore(&app);
            app.dialog()
                .message(error)
                .title("工作台仍在运行")
                .blocking_show();
        }
        BUSY.store(false, Ordering::SeqCst);
    });
}

fn ask(app: &AppHandle, tray: bool) -> Option<Action> {
    if !tray {
        return matches!(
            app.dialog()
                .message("系统托盘不可用。是否退出工作台？")
                .title("关闭窗口")
                .buttons(Buttons::YesNo)
                .blocking_show_with_result(),
            Answer::Yes
        )
        .then_some(Action::ConfirmExit);
    }
    let choice = app
        .dialog()
        .message("最小化后任务、队列和通知将继续运行。可从托盘或再次启动打开工作台。")
        .title("关闭窗口")
        .buttons(Buttons::YesNoCancelCustom(
            HIDE.into(),
            EXIT.into(),
            "取消".into(),
        ))
        .blocking_show_with_result();
    match choice {
        Answer::Yes => Some(Action::Hide),
        Answer::No => Some(Action::ConfirmExit),
        Answer::Custom(label) if label == HIDE => Some(Action::Hide),
        Answer::Custom(label) if label == EXIT => Some(Action::ConfirmExit),
        _ => None,
    }
}

fn remember(app: &AppHandle, dir: &Path, action: &Action) -> AppResult<()> {
    let label = if *action == Action::Hide { HIDE } else { EXIT };
    let yes = app
        .dialog()
        .message(format!(
            "以后关闭窗口时直接选择“{label}”？可从托盘重置。退出前仍会确认正在运行的任务。"
        ))
        .title("记住关闭选择")
        .buttons(Buttons::YesNo)
        .blocking_show_with_result();
    if yes == Answer::Yes {
        close::save(dir, action).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn handle(app: &AppHandle, source: Request) -> AppResult<()> {
    let state = app.state::<AppState>();
    let dir = state.db_path.parent().ok_or("缺少本地数据目录")?;
    if matches!(source, Request::Reset) {
        return close::save(dir, &Action::Ask).map_err(|e| e.to_string());
    }
    let tray = app.tray_by_id(ID).is_some();
    let mut action = close::decide(
        close::saved(dir).as_deref(),
        tray,
        matches!(source, Request::Quit),
    );
    if action == Action::Ask {
        let Some(answer) = ask(app, tray) else {
            return Ok(());
        };
        action = answer;
        if tray {
            remember(app, dir, &action)?;
        }
    }
    if action == Action::Hide {
        return app
            .get_webview_window("main")
            .ok_or("找不到工作台窗口")?
            .hide()
            .map_err(|e| e.to_string());
    }
    let mut conn = open_db(&state.db_path)?;
    let result = crate::operations::update::running::stop_before_exit(
        &mut conn,
        &state.cancellations,
        |count| {
            app.dialog()
                .message(format!(
                    "仍有 {count} 个任务正在执行。是否终止这些任务并退出？已排队的任务会保留。"
                ))
                .title("确认终止任务并退出")
                .buttons(Buttons::YesNo)
                .blocking_show_with_result()
                == Answer::Yes
        },
        || std::thread::sleep(Duration::from_millis(50)),
        || Ok(()),
        Duration::from_secs(15),
    );
    if matches!(result, Ok(true)) {
        app.exit(0);
    } else if result.is_err() && matches!(crate::release_drain::is_enabled(&conn), Ok(false)) {
        if let Ok(groups) = crate::groups::queue_lifecycle::desktop_wakeups(&conn) {
            let scheduler = crate::commands::to_scheduler(&state, app);
            for group in groups {
                crate::scheduler::schedule_group(scheduler.clone(), group);
            }
        }
    }
    result.map(|_| ())
}
