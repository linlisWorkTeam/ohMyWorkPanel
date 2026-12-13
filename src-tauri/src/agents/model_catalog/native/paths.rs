//! Limit desktop lookup to known installation directories already on PATH.
//! Never search the working directory, relative entries, member-supplied
//! executables, or wrappers that require a Windows command interpreter.
use std::path::{Path, PathBuf};

pub(super) fn trusted() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    #[cfg(unix)]
    dirs.extend(
        [
            "/usr/bin",
            "/usr/local/bin",
            "/bin",
            "/opt/homebrew/bin",
            "/snap/bin",
        ]
        .map(PathBuf::from),
    );
    let mut add = |env: &str, paths: &[&str]| {
        if let Some(dir) = std::env::var_os(env)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            dirs.extend(paths.iter().map(|name| dir.join(name)));
        }
    };
    add(
        if cfg!(windows) { "USERPROFILE" } else { "HOME" },
        &[
            ".local/bin",
            ".cargo/bin",
            ".cursor/bin",
            ".opencode/bin",
            ".npm-global/bin",
            ".bun/bin",
            ".volta/bin",
            ".local/share/pnpm",
        ],
    );
    #[cfg(windows)]
    {
        add(
            "LOCALAPPDATA",
            &[
                "Programs/cursor/resources/app/bin",
                "Programs/cursor",
                "Microsoft/WinGet/Links",
                "Microsoft/WindowsApps",
                "pnpm",
                "Programs/OpenCode",
            ],
        );
        add("APPDATA", &["npm"]);
        add("ProgramFiles", &["nodejs", "OpenCode", "Cursor", "Codex"]);
    }
    dirs
}

fn usable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Executable {
    pub(super) program: PathBuf,
    pub(super) search: std::ffi::OsString,
}

// A global npm install on Unix links <prefix>/bin/<tool> into exactly
// its own package, not into an arbitrary project's node_modules folder.
fn installed(dir: &Path, bin: &str, file: &Path) -> bool {
    if file.parent() == Some(dir) {
        return true;
    }
    if !cfg!(unix) || !dir.ends_with("bin") {
        return false;
    }
    let package = match bin {
        "codex" => "@openai/codex",
        "openclaw" => "openclaw",
        "opencode" => "opencode-ai",
        _ => return false,
    };
    dir.parent()
        .is_some_and(|prefix| file.starts_with(prefix.join("lib/node_modules").join(package)))
}

pub(super) fn resolve(
    bins: &[&str],
    paths: &[PathBuf],
    trusted: &[PathBuf],
    cwd: &Path,
) -> Option<Executable> {
    let cwd = cwd.canonicalize().ok()?;
    let dirs = paths
        .iter()
        .filter(|p| p.is_absolute() && trusted.contains(p))
        .filter_map(|path| path.canonicalize().ok())
        .filter(|dir| !dir.starts_with(&cwd))
        .collect::<Vec<_>>();
    let search = std::env::join_paths(&dirs).ok()?;
    for bin in bins {
        let name = format!("{bin}{}", std::env::consts::EXE_SUFFIX);
        for dir in &dirs {
            let Ok(file) = dir.join(&name).canonicalize() else {
                continue;
            };
            if usable(&file) && !file.starts_with(&cwd) && installed(dir, bin, &file) {
                return Some(Executable {
                    program: file,
                    search,
                });
            }
        }
    }
    None
}
