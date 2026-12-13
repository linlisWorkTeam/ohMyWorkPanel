//! One desktop process, one checked offer, one staged installer. A path
//! returned to the renderer is only a reference to that checked download.
use super::{curl, digest, location, Platform, Release};
use crate::db::AppResult;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

const STALE: &str = "更新信息已变化，请重新检查。";
const INVALID: &str = "安装包校验失败，请重新检查更新。";
const LIMIT: usize = 1024 * 1024 * 1024;

#[cfg(feature = "gui")]
pub(crate) static SESSION: tokio::sync::Mutex<Session> = tokio::sync::Mutex::const_new(Session {
    offered: None,
    staged: None,
});

#[derive(Default)]
pub(crate) struct Session {
    offered: Option<Release>,
    staged: Option<Package>,
}

pub(crate) struct Package {
    _dir: tempfile::TempDir,
    file: PathBuf,
    hash: String,
    #[cfg(all(windows, feature = "gui"))]
    version: String,
}

pub(crate) struct Verified {
    _lock: fs::File,
    package: Package,
}
impl Verified {
    #[cfg(all(feature = "gui", target_os = "linux"))]
    pub(super) fn digest(&self) -> &str {
        &self.package.hash
    }
    #[cfg(all(windows, feature = "gui"))]
    pub(super) fn identity(&self) -> (&str, &str) {
        (&self.package.hash, &self.package.version)
    }
    pub(crate) fn path(&self) -> &Path {
        self.package.path()
    }
}

impl Package {
    pub(crate) fn path(&self) -> &Path {
        &self.file
    }

    fn verify(&self) -> AppResult<fs::File> {
        let meta = fs::symlink_metadata(&self.file).map_err(|_| INVALID)?;
        if !meta.is_file() || !(1_000_000..=LIMIT as u64).contains(&meta.len()) {
            return Err(INVALID.into());
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
        }
        let mut input = options.open(&self.file).map_err(|_| INVALID)?;
        let mut h = Sha256::new();
        let size = std::io::copy(&mut input, &mut h).map_err(|_| INVALID)?;
        if meta.len() != size || format!("{:x}", h.finalize()) != self.hash {
            return Err(INVALID.into());
        }
        Ok(input)
    }
}

impl Session {
    pub(crate) fn replace(&mut self, next: Option<Release>) {
        self.staged = None;
        self.offered = next;
    }

    pub(crate) async fn download(
        &mut self,
        url: &str,
        expected: Option<&str>,
    ) -> AppResult<String> {
        let release = self.offered.as_ref().ok_or(STALE)?;
        let hash = expected.and_then(digest).ok_or(STALE)?;
        if release.url.as_deref() != Some(url)
            || release.digest.as_ref() != Some(&hash)
            || self.staged.is_some()
        {
            return Err(STALE.into());
        }
        let url = location(url, false).ok_or(STALE)?;
        let name = Platform::current()?.filename(&release.version);
        let dir = tempfile::Builder::new()
            .prefix("workpanel-update-")
            .tempdir()
            .map_err(|_| "无法创建更新目录。")?;
        let file = dir.path().join(name);
        let package = Package {
            _dir: dir,
            file,
            hash,
            #[cfg(all(windows, feature = "gui"))]
            version: release.version.clone(),
        };
        let status = curl(&url, 600, LIMIT)
            .arg("--output")
            .arg(package.path())
            .arg("--")
            .arg(url.as_str())
            .stdout(std::process::Stdio::null())
            .status()
            .await
            .map_err(|_| "无法启动下载。")?;
        if !status.success() {
            return Err("更新包下载失败。".into());
        }
        let checked = tokio::task::spawn_blocking(move || {
            package.verify()?;
            Ok::<_, String>(package)
        })
        .await
        .map_err(|_| INVALID)??;
        let path = checked.path().to_str().ok_or(INVALID)?.to_owned();
        self.staged = Some(checked);
        self.offered = None;
        Ok(path)
    }

    pub(crate) fn claim(&mut self, path: &str) -> AppResult<Verified> {
        if self.staged.as_ref().and_then(|p| p.path().to_str()) != Some(path) {
            return Err(STALE.into());
        }
        let package = self.staged.take().ok_or(STALE)?;
        let lock = package.verify()?;
        Ok(Verified {
            _lock: lock,
            package,
        })
    }
}

#[cfg(test)]
mod tests;
