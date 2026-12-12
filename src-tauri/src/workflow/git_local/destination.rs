//! 推送只认运维人员在仓库外登记的项目与 HTTPS 地址。预览不读取凭据。
use crate::{db::AppResult, models::Group};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
};

const INVALID: &str = "请检查面板推送目标登记、项目路径及文件权限。";
const AUTH: &str = "无法使用推送凭据，请核对凭据文件及权限。";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Target {
    pub url: String,
    scope: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Registration {
    group_id: String,
    workspace_path: String,
    #[serde(default)]
    web: bool,
    url: String,
    credential_file: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Credentials {
    username: String,
    token: String,
}

fn registry() -> AppResult<PathBuf> {
    std::env::var_os("OHMYWORKPANEL_GIT_TARGETS_FILE")
        .map(PathBuf::from)
        .ok_or_else(|| "面板未登记推送仓库，无法发起推送。".into())
}

pub(crate) fn resolve(group: &Group, web: bool) -> AppResult<Target> {
    Ok(entry(&registry()?, group, web)?.0)
}

impl Target {
    pub(crate) fn authorization(&self, group: &Group, web: bool) -> AppResult<Option<String>> {
        self.header(&registry()?, group, web)
    }

    fn header(&self, file: &Path, group: &Group, web: bool) -> AppResult<Option<String>> {
        let (now, name) = entry(file, group, web)?;
        if now != *self {
            return Err("推送目标已变更，请重新确认。".into());
        }
        let Some(name) = name else { return Ok(None) };
        let path = file.with_file_name(name);
        let bytes = read_file(&path, true).map_err(|_| AUTH)?;
        let cred: Credentials = serde_json::from_slice(&bytes).map_err(|_| AUTH)?;
        if cred.username.contains(':')
            || [&cred.username, &cred.token]
                .iter()
                .any(|s| s.is_empty() || !s.bytes().all(|c| c.is_ascii_graphic()))
        {
            return Err(AUTH.into());
        }
        let encoded = STANDARD.encode(format!("{}:{}", cred.username, cred.token));
        Ok(Some(format!("Authorization: Basic {encoded}")))
    }
}

fn entry(file: &Path, group: &Group, web: bool) -> AppResult<(Target, Option<String>)> {
    let bytes = read_file(file, false)?;
    let rows: Vec<Registration> = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    let mut matches = rows
        .into_iter()
        .filter(|r| r.group_id == group.id && r.web == web);
    let row = matches.next().ok_or(INVALID)?;
    if matches.next().is_some()
        || row.workspace_path != group.workspace_path
        || !https_repo(&row.url)
        || row
            .credential_file
            .as_deref()
            .is_some_and(|name| !filename(name))
    {
        return Err(INVALID.into());
    }
    // Resolve only the exact path registered by the operator, never an arbitrary web input.
    let workspace = Path::new(&row.workspace_path);
    if !local(workspace) {
        return Err(INVALID.into());
    }
    let root = fs::canonicalize(workspace).map_err(|_| INVALID)?;
    let path = fs::canonicalize(file).map_err(|_| INVALID)?;
    #[cfg(windows)]
    let inside = Path::new(&path.to_string_lossy().to_lowercase())
        .starts_with(root.to_string_lossy().to_lowercase());
    #[cfg(not(windows))]
    let inside = path.starts_with(&root);
    if inside {
        return Err(INVALID.into());
    }
    // Unrelated projects can be reconfigured without invalidating this approval.
    let scope = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(path, &row)).map_err(|_| INVALID)?)
    );
    Ok((
        Target {
            url: row.url,
            scope,
        },
        row.credential_file,
    ))
}

fn segment(s: &str) -> bool {
    !matches!(s, "" | "." | "..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn filename(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    segment(s)
        && !s.ends_with('.')
        && !matches!(stem.as_str(), "AUX" | "NUL" | "CON" | "PRN")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}

// Deliberately narrow subset shared by Git and the approval display. No
// URL escapes, user information, fragments, dot segments or alternate transports.
fn https_repo(url: &str) -> bool {
    let Some((host_port, path)) = url.strip_prefix("https://").and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    let host = if let Some((host, port)) = host_port.split_once(':') {
        if !port.bytes().all(|n| n.is_ascii_digit()) || port.parse::<u16>().unwrap_or(0) == 0 {
            return false;
        }
        host
    } else {
        host_port
    };
    url.len() <= 2048
        && host.len() <= 253
        && host.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && path.split('/').all(segment)
}

fn local(path: &Path) -> bool {
    path.is_absolute()
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        && !path.to_string_lossy().starts_with(r"\\")
        && !path.to_string_lossy().starts_with("//")
}

fn read_file(path: &Path, secret: bool) -> AppResult<Vec<u8>> {
    if !local(path) {
        return Err(INVALID.into());
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let parent = path.parent().ok_or(INVALID)?;
    let dir = fs::symlink_metadata(parent).map_err(|_| INVALID)?;
    if !dir.is_dir() || !fs::symlink_metadata(path).map_err(|_| INVALID)?.is_file() {
        return Err(INVALID.into());
    }
    let file = opts.open(path).map_err(|_| INVALID)?;
    let stat = file.metadata().map_err(|_| INVALID)?;
    if !stat.is_file() {
        return Err(INVALID.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let mask = if secret { 0o077 } else { 0o022 };
        if dir.mode() & 0o022 != 0 || stat.mode() & mask != 0 || stat.nlink() != 1 {
            return Err(INVALID.into());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the open handle and writable information buffer live through this call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
            || info.nNumberOfLinks != 1
            || (info.dwFileAttributes | dir.file_attributes()) & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(INVALID.into());
        }
    }
    let limit = if secret { 8192 } else { 131072 };
    let mut data = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|_| INVALID)?;
    if data.len() as u64 > limit {
        return Err(INVALID.into());
    }
    Ok(data)
}
#[cfg(test)]
mod tests;
