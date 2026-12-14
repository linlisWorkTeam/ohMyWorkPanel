//! Windows current-user NSIS updates. The renderer never supplies a command,
//! destination, or backup location. No detached "spawn means success".
use super::checkpoint::{hash, recover::Outcome, Checkpoint};
use crate::db::AppResult;
use std::{
    fs,
    io::{self, Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
const COMPANION: &str = "PanelCompanion.exe";
const PREFIX: &str = ".panel-stage-";
const SETUP: &str = "package.exe";
const ERROR: &str = "更新交接失败，未能确认安装。";
const MANUAL: &str = "仅支持在当前用户默认安装目录自动更新。请手动安装新版本。";
#[cfg(feature = "gui")]
use super::{checkpoint::copy, package::Verified};
#[cfg(feature = "gui")]
static EXIT_PIPE: std::sync::OnceLock<std::process::ChildStdin> = std::sync::OnceLock::new();

fn destination() -> AppResult<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(MANUAL)?;
    Ok(local.join("ohMyWorkPanel").join("ohmyworkpanel.exe"))
}

fn same_program(path: &Path, expected: &Path) -> AppResult<()> {
    let real = path.canonicalize().map_err(|_| MANUAL)?;
    if real != expected.canonicalize().map_err(|_| MANUAL)?
        || !fs::symlink_metadata(expected).is_ok_and(|m| m.is_file())
        || !fs::symlink_metadata(expected.parent().ok_or(MANUAL)?).is_ok_and(|m| m.is_dir())
    {
        return Err(MANUAL.into());
    }
    Ok(())
}

fn checked_file(path: &Path, digest: &str) -> AppResult<fs::File> {
    let handle = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .map_err(|_| ERROR)?;
    if hash(path)? != digest {
        return Err(ERROR.into());
    }
    Ok(handle)
}

pub(crate) fn preflight() -> AppResult<PathBuf> {
    let exe = destination()?;
    same_program(&std::env::current_exe().map_err(|_| MANUAL)?, &exe)?;
    Ok(exe)
}

#[cfg(feature = "gui")]
pub(crate) fn handoff(db: &Path, exe: &Path, verified: &Verified) -> AppResult<()> {
    let temp = tempfile::Builder::new()
        .prefix(PREFIX)
        .tempdir_in(db.parent().ok_or(ERROR)?)
        .map_err(|_| ERROR)?;
    let other = temp.path().join(COMPANION);
    let setup = temp.path().join(SETUP);
    let (digest, version) = verified.identity();
    copy(exe, &other)?;
    copy(verified.path(), &setup)?;
    let _guard = checked_file(&other, &hash(exe)?)?;
    let _package = checked_file(&setup, digest)?;
    let mut child = Command::new(&other)
        .current_dir(temp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|_| ERROR)?;
    let mut pipe = child.stdin.take().ok_or(ERROR)?;
    // Parent holds the write end until OS process termination. A short or
    // failed write cannot authorize a partially transmitted request.
    let message = serde_json::to_vec(&(digest, version)).map_err(|_| ERROR)?;
    pipe.write_all(&message).map_err(|_| ERROR)?;
    EXIT_PIPE.set(pipe).map_err(|_| ERROR)?;
    let _ = temp.keep();
    Ok(())
}

fn stage(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with(PREFIX))
        && fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir())
}

// Windows locks the running companion image. Only reap completed copies.
// Never delete an unrecognized file, directory tree or recovery image.
pub(crate) fn cleanup(data: &Path) {
    let Ok(entries) = fs::read_dir(data) else {
        return;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !stage(&dir) {
            continue;
        }
        let done = dir.join("complete");
        let exe = dir.join(COMPANION);
        if !fs::symlink_metadata(&done).is_ok_and(|m| m.is_file() && m.len() == 64) {
            continue;
        }
        if let Ok(digest) = fs::read_to_string(&done) {
            if hash(&exe) == Ok(digest) && fs::remove_file(exe).is_ok() {
                let _ = fs::remove_file(done);
                let _ = fs::remove_dir(dir);
            }
        }
    }
}

fn read_request(input: impl Read) -> AppResult<(String, String)> {
    let mut bytes = Vec::new();
    input.take(257).read_to_end(&mut bytes).map_err(|_| ERROR)?;
    if bytes.len() > 256 {
        return Err(ERROR.into());
    }
    let (digest, version): (String, String) = serde_json::from_slice(&bytes).map_err(|_| ERROR)?;
    if version.split('.').count() != 3
        || !version
            .split('.')
            .all(|piece| piece.parse::<u16>().is_ok() && piece.bytes().all(|b| b.is_ascii_digit()))
        || super::digest(&digest).is_none()
        || !crate::models::is_newer_version(&version, env!("CARGO_PKG_VERSION"))
    {
        return Err(ERROR.into());
    }
    Ok((digest, version))
}

fn install(dir: &Path, digest: &str, version: &str) -> AppResult<Outcome> {
    let exe = destination()?;
    same_program(&exe, &exe)?;
    // Windows stores the numeric core in VS_FIXEDFILEINFO, even for an RC.
    let core = concat!(
        env!("CARGO_PKG_VERSION_MAJOR"),
        ".",
        env!("CARGO_PKG_VERSION_MINOR"),
        ".",
        env!("CARGO_PKG_VERSION_PATCH")
    );
    if file_version(&exe).as_deref() != Some(core) {
        return Err(MANUAL.into());
    }
    let root = dir.parent().ok_or(ERROR)?;
    let db = root.join("ohmyworkpanel.sqlite3");
    let setup = dir.join(SETUP);
    let _held = checked_file(&setup, digest)?;
    let original = hash(&exe)?;
    let _me = checked_file(&dir.join(COMPANION), &original)?;
    let target = exe.parent().and_then(Path::to_str).ok_or(MANUAL)?;
    let saved = Checkpoint::capture(&db, &exe)?;
    let result = saved.attempt(&db, &exe, || {
        // NSIS consumes the entire unquoted remainder after /D=, even
        // when the directory contains spaces. Never invoke a shell here.
        Command::new(&setup)
            .arg("/S")
            .raw_arg(format!("/D={target}"))
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
            && file_version(&exe).as_deref() == Some(version)
            // A no-op install must not look like RC -> stable on the same core.
            && hash(&exe).is_ok_and(|installed| installed != original)
    });
    if result.is_err() {
        saved.persist();
    }
    result
}

pub(crate) fn run_companion() -> bool {
    let Ok(me) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = me.parent() else { return false };
    if me.file_name() != Some(COMPANION.as_ref()) || !stage(dir) {
        return false;
    }
    let Ok((digest, version)) = read_request(io::stdin()) else {
        return true;
    };
    let outcome = install(dir, &digest, &version);
    let _ = fs::remove_file(dir.join(SETUP));
    if let Ok(digest) = hash(&me) {
        if let Ok(mut done) = fs::File::create_new(dir.join("complete")) {
            let _ = done.write_all(digest.as_bytes());
        }
    }
    let notice = match outcome {
        Ok(Outcome::Installed) => "更新成功。请重新打开面板。",
        Ok(Outcome::RolledBack) => "更新失败，程序与面板数据已恢复。请重新打开面板。",
        Err(_) => "无法确认更新结果。请保留本机面板数据目录，检查程序和数据后再继续。",
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_OK};
    let text: Vec<_> = notice.encode_utf16().chain([0]).collect();
    // SAFETY: Both strings are NUL-terminated and live for the whole call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            windows_sys::w!("ohMyWorkPanel"),
            MB_OK,
        );
    }
    true
}

fn file_version(path: &Path) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
    };
    let filename: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: Each call uses a terminated path or a buffer sized from the
    // Win32 length. Read the fixed record before dropping its backing buffer.
    unsafe {
        let len = GetFileVersionInfoSizeW(filename.as_ptr(), std::ptr::null_mut());
        if !(1..=16 * 1024 * 1024).contains(&len) {
            return None;
        }
        let mut data = vec![0u8; len as usize];
        if GetFileVersionInfoW(filename.as_ptr(), 0, len, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut record = std::ptr::null_mut();
        let mut size = 0;
        if VerQueryValueW(
            data.as_ptr().cast(),
            windows_sys::w!("\\"),
            &mut record,
            &mut size,
        ) == 0
            || record.is_null()
            || size < std::mem::size_of::<VS_FIXEDFILEINFO>() as u32
        {
            return None;
        }
        let info = record.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        if info.dwSignature != 0xfeef04bd {
            return None;
        }
        Some(format!(
            "{}.{}.{}",
            info.dwFileVersionMS >> 16,
            info.dwFileVersionMS & 0xffff,
            info.dwFileVersionLS >> 16
        ))
    }
}

#[cfg(test)]
mod tests;
