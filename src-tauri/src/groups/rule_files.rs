//! Retire a legacy shared Cursor rule only when its exact bytes identify a
//! panel-generated file. Never treat workspace files as a source of group rules.
use crate::{
    adapters::runner::WorkspaceUpdate,
    db::{self, AppResult},
    fs_browse,
    models::Group,
};
use std::path::{Component, Path};

const BACKUP: &str = "group-announcement.mdc.ohmyworkpanel.bak";

fn candidates(db_path: &Path, id: &str) -> AppResult<(Group, Vec<String>)> {
    let conn = db::open_db(db_path)?;
    let group = db::get_group(&conn, id)?;
    if group.archived {
        return Ok((group, Vec::new()));
    }
    let workspace = Path::new(&group.workspace_path);
    // Compare stored names without resolving another group's path on the host.
    // Two groups can share a directory, and the last mirror may be either one's.
    let mut stmt = conn
        .prepare("SELECT workspace_path,announcement FROM groups WHERE announcement<>''")
        .map_err(|e| e.to_string())?;
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    let mut expected = Vec::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let path: String = row.get(0).map_err(|e| e.to_string())?;
        if Path::new(&path) == workspace {
            let text: String = row.get(1).map_err(|e| e.to_string())?;
            if !text.trim().is_empty() {
                expected.push(fs_browse::announcement_rule(&text));
            }
        }
    }
    Ok((group, expected))
}

fn valid(path: &Path) -> bool {
    // Reject Win32 alternate data streams and components whose normalization
    // could turn a seemingly literal project name into a different path.
    #[cfg(windows)]
    for component in path.components() {
        if let Component::Normal(name) = component {
            let name = name.to_string_lossy();
            if name.ends_with(['.', ' ']) || name.contains(['/', ':']) {
                return false;
            }
        }
    }
    path.is_absolute()
        && path.parent().is_some()
        && !path.components().any(|c| matches!(c, Component::ParentDir))
}

fn notice(outcome: &str) -> Option<String> {
    Some(match outcome {
        "absent" => return None,
        "backed_up" => format!("旧版群公告已备份至 .cursor/rules/{BACKUP} 并停用。"),
        "custom" => "已保留自定义的 .cursor/rules/group-announcement.mdc。使用此目录的其他群也可能加载它，请自行检查。".into(),
        "conflict" => format!("备份位置 .cursor/rules/{BACKUP} 已存在，旧版公告仍可能生效。请自行检查。"),
        "unavailable" => "未能通过授权的 Web Runner 检查旧版群公告，请自行检查工作区。".into(),
        _ => "无法安全核对 .cursor/rules/group-announcement.mdc，请检查工作区路径、文件链接和权限。".into(),
    })
}

pub(crate) async fn web(db_path: &Path, id: &str) -> AppResult<Option<String>> {
    let (group, legacy) = candidates(db_path, id)?;
    if group.archived || group.workspace_path.trim().is_empty() {
        return Ok(None);
    }
    if !valid(Path::new(&group.workspace_path)) {
        return Ok(notice("unsafe"));
    }
    let result = WorkspaceUpdate::Migrate { legacy }
        .write(&group, db_path)
        .await;
    Ok(notice(result.as_deref().unwrap_or("unavailable").trim()))
}

#[cfg(any(feature = "gui", test))]
pub(crate) fn desktop(db_path: &Path, id: &str) -> AppResult<Option<String>> {
    let (group, legacy) = candidates(db_path, id)?;
    if group.archived || group.workspace_path.trim().is_empty() {
        return Ok(None);
    }
    let path = Path::new(&group.workspace_path);
    if !valid(path) {
        return Ok(notice("unsafe"));
    }
    let outcome = match local::inspect(path, &legacy) {
        Ok(state) => state,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "absent",
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => "conflict",
        Err(_) => "unsafe",
    };
    Ok(notice(outcome))
}

#[cfg(any(feature = "gui", test))]
mod local {
    use super::*;
    use std::{
        fs::File,
        io::{self, Read},
    };
    const NAME: &str = "group-announcement.mdc";

    fn exact(file: &File, legacy: &[String]) -> io::Result<bool> {
        let len = file.metadata()?.len();
        if !legacy.iter().any(|text| text.len() as u64 == len) {
            return Ok(false);
        }
        let mut bytes = Vec::new();
        file.take(len + 1).read_to_end(&mut bytes)?;
        Ok(legacy.iter().any(|text| text.as_bytes() == bytes))
    }

    #[cfg(windows)]
    pub(super) fn inspect(path: &Path, legacy: &[String]) -> io::Result<&'static str> {
        use std::{
            fs::OpenOptions,
            os::windows::{
                ffi::OsStrExt,
                fs::{MetadataExt, OpenOptionsExt},
                io::AsRawHandle,
            },
            path::Prefix,
        };
        use windows_sys::Win32::Storage::FileSystem::*;

        if !matches!(
            path.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        ) {
            return Ok("unsafe");
        }
        let dir = path.join(".cursor").join("rules");
        // Pin every directory without delete sharing. Open reparse points
        // themselves and reject them before attempting to open a child.
        let mut parents = Vec::new();
        let mut current = std::path::PathBuf::new();
        for component in dir.components() {
            current.push(component);
            if !matches!(component, Component::Normal(_)) {
                continue;
            }
            let parent = OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .share_mode(FILE_SHARE_READ)
                .open(&current)?;
            let meta = parent.metadata()?;
            if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Ok("unsafe");
            }
            parents.push(parent);
        }
        let file = OpenOptions::new()
            .access_mode(FILE_GENERIC_READ | DELETE)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(dir.join(NAME))?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the file owns this handle throughout, and info is writable.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
            || info.nNumberOfLinks != 1
        {
            return Ok("unsafe");
        }
        if !exact(&file, legacy)? {
            return Ok("custom");
        }
        let name: Vec<u16> = dir.join(BACKUP).as_os_str().encode_wide().collect();
        let bytes = std::mem::size_of_val(name.as_slice());
        let size = std::mem::size_of::<FILE_RENAME_INFO>() + bytes;
        let mut buf = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
        let request = buf.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        // SAFETY: the zeroed buffer is pointer-aligned and holds the complete
        // variable-length UTF-16 name. ReplaceIfExists and RootDirectory stay
        // zero. Rename the verified open file itself, without a path re-open.
        let renamed = unsafe {
            (*request).FileNameLength = bytes as u32;
            std::ptr::copy_nonoverlapping(
                name.as_ptr(),
                std::ptr::addr_of_mut!((*request).FileName).cast::<u16>(),
                name.len(),
            );
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileRenameInfo,
                request.cast(),
                size as u32,
            )
        };
        if renamed == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok("backed_up")
    }

    #[cfg(target_os = "linux")]
    pub(super) fn inspect(path: &Path, legacy: &[String]) -> io::Result<&'static str> {
        use std::{
            ffi::CString,
            os::{
                fd::{AsRawFd, FromRawFd},
                unix::{ffi::OsStrExt, fs::MetadataExt},
            },
        };
        fn open(parent: &File, name: &std::ffi::CStr, flags: i32) -> io::Result<File> {
            // SAFETY: openat borrows this live directory FD and a NUL-terminated
            // single component. The returned FD is newly owned.
            let fd = unsafe {
                libc::openat(
                    parent.as_raw_fd(),
                    name.as_ptr(),
                    flags | libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
                )
            };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: openat returned this nonnegative descriptor exactly once.
            Ok(unsafe { File::from_raw_fd(fd) })
        }
        let mut dir = File::open("/")?;
        for part in path.join(".cursor/rules").components() {
            if let Component::Normal(name) = part {
                dir = open(&dir, &CString::new(name.as_bytes())?, libc::O_DIRECTORY)?;
            }
        }
        let source = CString::new(NAME).unwrap();
        let backup = CString::new(BACKUP).unwrap();
        let file = open(&dir, &source, 0)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.nlink() != 1 {
            return Ok("unsafe");
        }
        // SAFETY: flock only borrows the open file descriptor.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Ok("unsafe");
        }
        if !exact(&file, legacy)? {
            return Ok("custom");
        }
        let check = open(&dir, &source, 0)?.metadata()?;
        if check.dev() != metadata.dev()
            || check.ino() != metadata.ino()
            || check.nlink() != 1
            || check.ctime() != metadata.ctime()
            || check.ctime_nsec() != metadata.ctime_nsec()
        {
            return Ok("unsafe");
        }
        // SAFETY: both names are constants relative to the pinned rules
        // directory. No link is followed, and existing backups cannot be replaced.
        let moved = unsafe {
            libc::renameat2(
                dir.as_raw_fd(),
                source.as_ptr(),
                dir.as_raw_fd(),
                backup.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if moved != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok("backed_up")
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    pub(super) fn inspect(_path: &Path, _legacy: &[String]) -> io::Result<&'static str> {
        Ok("unsafe")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    struct Workspace {
        _root: tempfile::TempDir,
        db: PathBuf,
        path: PathBuf,
        file: PathBuf,
        backup: PathBuf,
    }

    impl Workspace {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            let db = root.path().join("data.sqlite3");
            let path = root.path().join("project");
            let rules = path.join(".cursor/rules");
            fs::create_dir_all(&rules).unwrap();
            db::init_db(&db).unwrap();
            let conn = db::open_db(&db).unwrap();
            conn.execute(
                "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,announcement)
                 VALUES('a','A',?1,'u',1,'a'),('b','B',?1,'v',1,'b'),('c','C',?2,'w',1,'c')",
                [path.to_str().unwrap(), root.path().to_str().unwrap()],
            )
            .unwrap();
            Self {
                _root: root,
                db,
                path,
                file: rules.join("group-announcement.mdc"),
                backup: rules.join("group-announcement.mdc.ohmyworkpanel.bak"),
            }
        }
        fn check(&self) -> Option<String> {
            desktop(&self.db, "a").unwrap()
        }
    }

    #[test]
    fn exact_sibling_announcement_is_backed_up_once_without_creating_missing_directories() {
        let ws = Workspace::new();
        // Fixed bytes from the old writer, independent of the current matcher.
        let legacy = "---\ndescription: 群公告 — 所有 Agent 必须遵守的项目级规则\nalwaysApply: true\n---\n\n# 群公告 / 项目级规则\n\nb\n";
        fs::write(&ws.file, legacy).unwrap();
        assert!(ws.check().unwrap().contains("已备份"));
        assert_eq!(fs::read_to_string(&ws.backup).unwrap(), legacy);
        assert!(!ws.file.exists());
        assert!(ws.check().is_none());
        fs::remove_dir_all(ws.path.join(".cursor")).unwrap();
        assert!(ws.check().is_none());
        assert!(!ws.path.join(".cursor").exists());
    }

    #[test]
    fn unrelated_group_or_one_byte_difference_never_disables_custom_content() {
        let ws = Workspace::new();
        for custom in [
            fs_browse::announcement_rule("c"),
            fs_browse::announcement_rule("a") + " ",
            String::new(),
        ] {
            fs::write(&ws.file, &custom).unwrap();
            assert!(ws.check().unwrap().contains("自定义"));
            assert_eq!(fs::read_to_string(&ws.file).unwrap(), custom);
            assert!(!ws.backup.exists());
        }
    }

    #[test]
    fn hard_links_and_preexisting_backups_are_preserved() {
        let ws = Workspace::new();
        let original = fs_browse::announcement_rule("a");
        let alias = ws.path.join("outside");
        fs::write(&ws.file, &original).unwrap();
        fs::hard_link(&ws.file, &alias).unwrap();
        assert!(ws.check().is_some());
        assert_eq!(fs::read_to_string(&ws.file).unwrap(), original);
        assert!(!ws.backup.exists());
        fs::remove_file(&alias).unwrap();
        fs::write(&ws.backup, "user data").unwrap();
        assert!(ws.check().is_some());
        assert_eq!(fs::read_to_string(&ws.file).unwrap(), original);
        assert_eq!(fs::read_to_string(&ws.backup).unwrap(), "user data");
    }

    #[tokio::test]
    async fn archive_settings_suppress_stale_legacy_file_migrations_and_notices() {
        let ws = Workspace::new();
        let original = fs_browse::announcement_rule("a");
        fs::write(&ws.file, &original).unwrap();
        let conn = db::open_db(&ws.db).unwrap();
        conn.execute("UPDATE groups SET archived=1 WHERE id='a'", [])
            .unwrap();
        crate::groups::rule_access::web_check(&ws.db, "a")
            .await
            .unwrap();
        assert!(db::get_setting_str(&conn, "rule_files.notice.a")
            .unwrap()
            .is_none());
        assert!(ws.check().is_none());
        assert_eq!(fs::read_to_string(&ws.file).unwrap(), original);
        assert!(!ws.backup.exists());
    }

    #[tokio::test]
    async fn unapproved_web_workspace_never_uses_desktop_fallback() {
        let ws = Workspace::new();
        let original = fs_browse::announcement_rule("a");
        fs::write(&ws.file, &original).unwrap();
        assert!(web(&ws.db, "a").await.unwrap().is_some());
        assert_eq!(fs::read_to_string(&ws.file).unwrap(), original);
        assert!(!ws.backup.exists());
    }

    #[test]
    fn traversal_and_unbound_workspaces_never_resolve_to_the_target() {
        let ws = Workspace::new();
        let legacy = fs_browse::announcement_rule("a");
        fs::write(&ws.file, &legacy).unwrap();
        let conn = db::open_db(&ws.db).unwrap();
        let traversal = ws.path.join("..").join("project");
        conn.execute(
            "UPDATE groups SET workspace_path=?1 WHERE id='a'",
            [traversal.to_str().unwrap()],
        )
        .unwrap();
        assert!(ws.check().unwrap().contains("安全"));
        assert_eq!(fs::read_to_string(&ws.file).unwrap(), legacy);
        assert!(!ws.backup.exists());
        conn.execute("UPDATE groups SET workspace_path='' WHERE id='a'", [])
            .unwrap();
        assert!(ws.check().is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn symlinks_in_the_source_backup_and_every_directory_are_rejected() {
        use std::os::unix::fs::symlink;
        let ws = Workspace::new();
        let original = fs_browse::announcement_rule("a");
        let outside = ws._root.path().join("outside");
        fs::write(&outside, &original).unwrap();
        symlink(&outside, &ws.file).unwrap();
        assert!(ws.check().is_some());
        assert!(ws.file.is_symlink());
        assert!(!ws.backup.exists());

        fs::remove_file(&ws.file).unwrap();
        fs::write(&ws.file, &original).unwrap();
        symlink(&outside, &ws.backup).unwrap();
        assert!(ws.check().is_some());
        assert!(ws.backup.is_symlink());
        fs::remove_file(&ws.backup).unwrap();

        for dir in [
            ws.path.join(".cursor/rules"),
            ws.path.join(".cursor"),
            ws.path.clone(),
        ] {
            let moved = dir.with_extension("relocated");
            fs::rename(&dir, &moved).unwrap();
            symlink(&moved, &dir).unwrap();
            assert!(ws.check().is_some());
            assert_eq!(fs::read_to_string(&ws.file).unwrap(), original);
            assert!(!ws.backup.exists());
            fs::remove_file(&dir).unwrap();
            fs::rename(moved, dir).unwrap();
        }
        assert_eq!(fs::read_to_string(outside).unwrap(), original);
    }
}
