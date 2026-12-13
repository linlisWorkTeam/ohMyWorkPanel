//! Only a generic notification can cross the lock screen. Never pass inbox
//! contents, task ids or error details to the system notification service.
use std::time::{Duration, Instant};

const TITLE: &str = "ohMyWorkPanel";
const BODY: &str = "有新通知，请打开面板的通知中心查看。";

fn reserve(last: &mut Option<Instant>, now: Instant, payload: &str) -> bool {
    if payload != "null"
        || last.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(2))
    {
        return false;
    }
    *last = Some(now);
    true
}

#[cfg(all(feature = "gui", any(windows, target_os = "linux")))]
pub(crate) fn listen(app: &tauri::App) {
    use std::sync::{Arc, Mutex};
    use tauri::Listener;
    #[cfg(windows)]
    let hwnd = {
        use tauri::Manager;
        let Some(window) = app.get_webview_window("main") else {
            return;
        };
        let Ok(handle) = window.hwnd() else { return };
        handle.0 as isize
    };
    let last = Arc::new(Mutex::new(None));
    app.listen("inbox-signal", move |event| {
        let now = Instant::now();
        {
            let Ok(mut slot) = last.lock() else { return };
            if !reserve(&mut slot, now, event.payload()) {
                return;
            }
        }
        #[cfg(windows)]
        windows::show(hwnd, last.clone(), now);
        #[cfg(target_os = "linux")]
        tauri::async_runtime::spawn(send_linux());
    });
}

#[cfg(any(test, target_os = "linux"))]
const ARGS: [&str; 5] = [
    "--app-name=ohMyWorkPanel",
    "--hint=boolean:suppress-sound:true",
    "--",
    TITLE,
    BODY,
];

#[cfg(all(feature = "gui", target_os = "linux"))]
async fn send_linux() {
    use std::process::Stdio;
    let mut child = tokio::process::Command::new("/usr/bin/notify-send");
    child
        .args(ARGS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let _ = tokio::time::timeout(Duration::from_secs(3), child.status()).await;
}

#[cfg(all(feature = "gui", windows))]
mod windows;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_signal_accepts_no_content_and_limits_repeats() {
        let start = Instant::now();
        let mut last = None;
        assert!(!reserve(&mut last, start, "private text"));
        assert!(reserve(&mut last, start, "null"));
        assert!(!reserve(
            &mut last,
            start + Duration::from_millis(1999),
            "null"
        ));
        assert!(reserve(&mut last, start + Duration::from_secs(2), "null"));
        assert_eq!(
            ARGS[3..],
            ["ohMyWorkPanel", "有新通知，请打开面板的通知中心查看。"]
        );
        assert!(ARGS.contains(&"--hint=boolean:suppress-sound:true"));
    }
}
