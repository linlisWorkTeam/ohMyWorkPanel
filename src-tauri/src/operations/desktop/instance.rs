//! One native scheduler per desktop data directory.
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

struct Instance {
    _lock: File,
    signal: PathBuf,
}

impl Instance {
    fn claim(dir: &Path) -> io::Result<Option<Self>> {
        fs::create_dir_all(dir)?;
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("desktop.lock"))?;
        let signal = dir.join("desktop.show");
        match file.try_lock() {
            Ok(()) => Ok(Some(Self {
                _lock: file,
                signal,
            })),
            Err(fs::TryLockError::WouldBlock) => {
                match File::create_new(signal) {
                    Ok(_) => (),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                    Err(e) => return Err(e),
                }
                Ok(None)
            }
            Err(fs::TryLockError::Error(e)) => Err(e),
        }
    }

    fn requested(&self) -> bool {
        self.signal.exists() && fs::remove_file(&self.signal).is_ok()
    }
}

// Plugin initialization runs before Tauri creates its configured webviews.
// The updater companion has already branched off at this point.
#[cfg(feature = "gui")]
pub(crate) fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri::Manager;
    tauri::plugin::Builder::new("desktop-instance")
        .setup(|app, _| {
            match Instance::claim(&app.path().app_data_dir()?)? {
                Some(primary) => {
                    app.manage(primary);
                }
                None => std::process::exit(0),
            }
            Ok(())
        })
        .build()
}

#[cfg(feature = "gui")]
pub(super) fn restore(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg(feature = "gui")]
pub(crate) fn listen(app: tauri::AppHandle) {
    use tauri::Manager;
    tauri::async_runtime::spawn(async move {
        loop {
            if app.state::<Instance>().requested() {
                restore(&app);
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_scheduler_but_isolated_profiles_can_run_in_parallel() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("profile");
        let first = Instance::claim(&dir).unwrap().unwrap();
        assert!(!first.requested());
        for _ in 0..2 {
            assert!(Instance::claim(&dir).unwrap().is_none());
        }
        let other = Instance::claim(root.path()).unwrap().unwrap();
        assert!(!other.requested());
        assert!(first.requested());
        assert!(!first.requested());
        drop(first);
        assert!(dir.join("desktop.lock").is_file());
        let fresh = Instance::claim(&dir).unwrap().unwrap();
        assert!(!fresh.requested());
    }
}
