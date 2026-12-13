use super::{Duration, Instant, BODY, TITLE};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::UI::{
    Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIIF_INFO, NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME,
        NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
    },
    WindowsAndMessaging::{LoadIconW, IDI_INFORMATION},
};

fn wide<const N: usize>(value: &str) -> [u16; N] {
    let mut buf = [0; N];
    for (slot, unit) in buf.iter_mut().take(N - 1).zip(value.encode_utf16()) {
        *slot = unit;
    }
    buf
}

fn icon(hwnd: isize) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd as _,
        uID: 0x574D,
        ..Default::default()
    }
}

pub(super) fn show(hwnd: isize, last: Arc<Mutex<Option<Instant>>>, stamp: Instant) {
    tauri::async_runtime::spawn(async move {
        {
            let Ok(slot) = last.lock() else { return };
            if *slot != Some(stamp) {
                return;
            }
            let mut data = icon(hwnd);
            // SAFETY: the HWND comes from the main window. The system icon is
            // shared. The shell copies the fixed-size, null-terminated buffers
            // synchronously and validates the HWND, including during teardown.
            unsafe {
                data.uFlags = NIF_ICON;
                data.hIcon = LoadIconW(std::ptr::null_mut(), IDI_INFORMATION);
                if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
                    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                    Shell_NotifyIconW(NIM_SETVERSION, &data);
                }
                data.uFlags = NIF_INFO;
                data.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
                data.szInfoTitle = wide(TITLE);
                data.szInfo = wide(BODY);
                Shell_NotifyIconW(NIM_MODIFY, &data);
            }
        }
        tokio::time::sleep(Duration::from_secs(20)).await;
        let Ok(slot) = last.lock() else { return };
        if *slot == Some(stamp) {
            // SAFETY: the same window/id pair identifies only our transient icon.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &icon(hwnd));
            }
        }
    });
}
