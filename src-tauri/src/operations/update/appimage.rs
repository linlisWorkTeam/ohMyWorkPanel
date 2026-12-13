//! Only a user-owned running panel AppImage can be replaced in place.
use super::checkpoint::{
    hash,
    recover::{replace, Outcome},
    Checkpoint,
};
use crate::db::AppResult;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MANUAL: &str = "无法确认本机面板 AppImage，请手动更新。";
pub(crate) fn image(path: &Path) -> AppResult<()> {
    let meta = fs::symlink_metadata(path).map_err(|_| MANUAL)?;
    if !meta.is_file() {
        return Err(MANUAL.into());
    }
    let mut header = [0u8; 20];
    fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .map_err(|_| MANUAL)?;
    if &header[..7] != b"\x7fELF\x02\x01\x01"
        || &header[8..11] != b"AI\x02"
        || !matches!(u16::from_le_bytes([header[16], header[17]]), 2 | 3)
        || header[18..20] != [62, 0]
    {
        return Err(MANUAL.into());
    }
    Ok(())
}

fn target(file: &Path, mount: &Path, exe: &Path) -> AppResult<PathBuf> {
    let executable = exe.canonicalize().map_err(|_| MANUAL)?;
    if !file.is_absolute()
        || !mount.is_absolute()
        || mount.parent().is_none()
        || !file.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
            (s == "ohMyWorkPanel.AppImage" || s.starts_with("ohMyWorkPanel_"))
                && s.ends_with(".AppImage")
        })
        || mount
            .join("usr/bin/ohmyworkpanel")
            .canonicalize()
            .map_err(|_| MANUAL)?
            != executable
        || !executable.starts_with(mount.canonicalize().map_err(|_| MANUAL)?)
    {
        return Err(MANUAL.into());
    }
    image(file)?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(file).map_err(|_| MANUAL)?;
        // SAFETY: geteuid takes no arguments and accesses no caller memory.
        if meta.uid() != unsafe { libc::geteuid() } || meta.nlink() != 1 || meta.mode() & 0o100 == 0
        {
            return Err(MANUAL.into());
        }
    }
    Ok(file.to_owned())
}

#[cfg(all(feature = "gui", target_os = "linux"))]
pub(crate) fn preflight() -> AppResult<PathBuf> {
    let file = std::env::var_os("APPIMAGE").ok_or(MANUAL)?;
    let mount = std::env::var_os("APPDIR").ok_or(MANUAL)?;
    target(
        Path::new(&file),
        Path::new(&mount),
        &std::env::current_exe().map_err(|_| MANUAL)?,
    )
}

fn swap(db: &Path, exe: &Path, package: &Path, digest: &str) -> AppResult<()> {
    image(package)?;
    if hash(package)? != digest || hash(exe)? == digest {
        return Err(MANUAL.into());
    }
    let saved = Checkpoint::capture(db, exe)?;
    match saved.attempt(db, exe, || {
        replace(package, exe, digest, true).is_ok() && hash(exe).as_deref() == Ok(digest)
    }) {
        Ok(Outcome::Installed) => Ok(()),
        Ok(Outcome::RolledBack) => Err("安装未完成，已恢复原程序和数据。".into()),
        Err(_) => {
            saved.persist();
            Err("无法确认更新结果，请保留本机面板数据目录。".into())
        }
    }
}

#[cfg(all(feature = "gui", target_os = "linux"))]
pub(crate) fn handoff(db: &Path, exe: &Path, verified: &super::package::Verified) -> AppResult<()> {
    if preflight()? != exe {
        return Err(MANUAL.into());
    }
    swap(db, exe, verified.path(), verified.digest())
}

#[cfg(test)]
mod tests;
