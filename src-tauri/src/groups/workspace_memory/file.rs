//! Read exactly one legacy agent file. Pin directories and inspect the
//! opened handle, so a path check followed by a link swap cannot escape.
use crate::db::AppResult;
use std::{
    fs::File,
    io::{self, Read},
    path::{Component, Path},
};

const MAX_BYTES: u64 = 1024 * 1024;
const INVALID: &str = "无法安全读取成员记忆，请检查原工作目录中的文件、链接和权限。";

pub(super) fn note(workspace: &str, member: &str) -> AppResult<Option<String>> {
    let root = Path::new(workspace);
    if member.is_empty()
        || member.ends_with(['.', ' '])
        || member.contains(['/', '\\', ':', '~'])
        || member.chars().any(char::is_control)
        || !matches!(
            Path::new(member).components().next(),
            Some(Component::Normal(_))
        )
        || root.components().any(|p| matches!(p, Component::ParentDir))
    {
        return Err(INVALID.into());
    }
    // Do not resolve an unbound or foreign OS path under the panel's cwd.
    if !root.is_absolute() {
        return Ok(None);
    }
    let directory = crate::memory::default_agent_workspace(root, member);
    let file = match open(&directory) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(INVALID.into()),
    };
    let bytes = file.metadata().map_err(|_| INVALID)?.len();
    if bytes > MAX_BYTES {
        return Err("成员记忆超过 1 MiB，无法完整保留。".into());
    }
    let mut text = String::new();
    file.take(bytes + 1)
        .read_to_string(&mut text)
        .map_err(|_| INVALID)?;
    if text.len() as u64 != bytes || text.contains('\0') {
        return Err(INVALID.into());
    }
    match text.trim_start_matches('\u{feff}').trim() {
        "" | "# Agent memory" => Ok(None),
        _ => Ok(Some(text)),
    }
}

#[cfg(target_os = "linux")]
fn open(directory: &Path) -> io::Result<File> {
    use std::{
        ffi::{CString, OsStr},
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::{ffi::OsStrExt, fs::MetadataExt},
        },
    };

    fn child(parent: &File, name: &OsStr, mode: i32) -> io::Result<File> {
        let name = CString::new(name.as_bytes())?;
        // SAFETY: the directory stays open, and name is one NUL-terminated
        // component. O_NOFOLLOW applies separately to each component.
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                name.as_ptr(),
                mode | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: this new descriptor is transferred exactly once.
        Ok(unsafe { File::from_raw_fd(fd) })
    }
    let mut parent = File::open("/")?;
    for part in directory.components() {
        if let Component::Normal(name) = part {
            parent = child(&parent, name, libc::O_PATH | libc::O_DIRECTORY)?;
        }
    }
    let file = child(
        &parent,
        OsStr::new("memory.md"),
        libc::O_RDONLY | libc::O_NOCTTY,
    )?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

#[cfg(windows)]
fn open(directory: &Path) -> io::Result<File> {
    use std::{
        fs::OpenOptions,
        os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        },
        path::{PathBuf, Prefix},
    };
    use windows_sys::Win32::Storage::FileSystem::*;
    let local = matches!(
        directory.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    );
    if !local {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut pinned = Vec::new();
    let mut path = PathBuf::new();
    for component in directory.components() {
        path.push(component);
        let Component::Normal(name) = component else {
            continue;
        };
        let text = name.to_string_lossy();
        if text.ends_with(['.', ' ']) || text.contains(['/', ':']) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let handle = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ)
            .open(&path)?;
        let info = handle.metadata()?;
        if !info.is_dir() || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        pinned.push(handle);
    }
    // SQLite treats member IDs as case-sensitive. Windows may resolve the
    // requested name to a different member's spelling or an 8.3 alias.
    // Check the real directory entry while both directories are pinned.
    let parent = directory.parent().ok_or(io::ErrorKind::InvalidData)?;
    let member = directory.file_name().ok_or(io::ErrorKind::InvalidData)?;
    let mut exact = false;
    for item in std::fs::read_dir(parent)? {
        if item?.file_name() == member {
            exact = true;
            break;
        }
    }
    if !exact {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(directory.join("memory.md"))?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file owns this handle and info is a live output buffer.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0
        || info.nNumberOfLinks != 1
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn open(_directory: &Path) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}
