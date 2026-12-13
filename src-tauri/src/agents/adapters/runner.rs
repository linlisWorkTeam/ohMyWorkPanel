//! Linux Web CLI isolation. Desktop launches use the user's local CLI environment.

use crate::db::AppResult;
use std::path::Path;
use tokio::process::Command;

pub(crate) const SANDBOX_WORKSPACE: &str = "/workspace";

#[cfg(target_os = "linux")]
use {
    serde::Deserialize,
    std::{
        collections::HashMap,
        fs::{self, File, OpenOptions},
        os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
        path::PathBuf,
    },
};

#[cfg(target_os = "linux")]
const TOOLS: &str = "/opt/ohmyworkpanel-runner-tools";
#[cfg(target_os = "linux")]
const TOOL_PATH: &str = "/opt/ohmyworkpanel-runner-tools/bin:/usr/local/bin:/usr/bin:/bin";

pub(crate) struct RunnerWorkspace {
    #[cfg(target_os = "linux")]
    config: RunnerConfig,
    #[cfg(target_os = "linux")]
    directory: File,
}

#[cfg(target_os = "linux")]
#[derive(PartialEq, Eq)]
enum Access {
    Adapter,
    GitRead,
    GitWrite,
    GitSnapshot,
    GitPush,
}

// A release grant pins only the repository metadata, never the user's files.
// Even a network-enabled adapter grant cannot enable networking for Git.
pub(crate) struct GitStore {
    #[cfg(target_os = "linux")]
    runner: RunnerWorkspace,
}

impl RunnerWorkspace {
    #[cfg(target_os = "linux")]
    pub(crate) fn into_git_store(mut self) -> AppResult<(GitStore, PathBuf)> {
        self.directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(fd_path(&self.directory).join(".git"))
            .map_err(|_| "无法打开授权目录的 .git 目录。")?;
        let path = fd_path(&self.directory);
        Ok((GitStore { runner: self }, path))
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn into_git_store(self) -> AppResult<(GitStore, std::path::PathBuf)> {
        Err("Web Git 发布需要 Linux Runner。".into())
    }
}

impl GitStore {
    #[cfg(target_os = "linux")]
    pub(crate) fn command(&self, write: bool) -> AppResult<Command> {
        let access = if write {
            Access::GitWrite
        } else {
            Access::GitRead
        };
        self.runner.launch(Path::new("/usr/bin/git"), access)
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn command(&self, _write: bool) -> AppResult<Command> {
        Err("Web Git 发布需要 Linux Runner。".into())
    }
}

#[cfg(target_os = "linux")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunnerConfig {
    uid: u32,
    gid: u32,
    #[serde(default)]
    network: bool,
    workspaces: HashMap<String, PathBuf>,
}

#[derive(serde::Serialize)]
#[serde(tag = "operation", rename_all = "lowercase")]
pub(crate) enum WorkspaceUpdate<'a> {
    Migrate { legacy: Vec<String> },
    Member { member: &'a str },
}

impl WorkspaceUpdate<'_> {
    // SQLite is authoritative; file mirrors have always been best effort.
    pub(crate) async fn sync(&self, group: &crate::models::Group, db_path: &Path) {
        if group.workspace_path.trim().is_empty() {
            return;
        }
        if let Err(err) = self.write(group, db_path).await {
            eprintln!("workspace sync for group {}: {err}", group.id);
        }
    }

    pub(crate) async fn write(
        &self,
        group: &crate::models::Group,
        db_path: &Path,
    ) -> AppResult<String> {
        use std::process::Stdio;
        use tokio::io::AsyncWriteExt;

        let runner =
            RunnerWorkspace::open(&group.id, Path::new(&group.workspace_path), None, db_path)?;
        #[cfg(target_os = "linux")]
        if matches!(self, Self::Migrate { .. })
            && fs::read_link(fd_path(&runner.directory)).map_err(|e| e.to_string())?
                != Path::new(&group.workspace_path)
        {
            return Err("旧公告检查不能跟随工作区链接。".into());
        }
        let payload = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        let mut child = runner
            .command(Path::new("/usr/bin/python3"))?
            .args(["-I", "-S", "-c", include_str!("workspace_files.py")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let mut stdin = child.stdin.take().ok_or("missing workspace writer stdin")?;
            stdin.write_all(&payload).await.map_err(|e| e.to_string())?;
            drop(stdin);
            let output = child.wait_with_output().await.map_err(|e| e.to_string())?;
            if !output.status.success() {
                return Err(format!("workspace writer exited with {}", output.status));
            }
            String::from_utf8(output.stdout).map_err(|e| e.to_string())
        })
        .await
        .map_err(|_| "workspace sync timed out".to_owned())?
    }
}

#[cfg(target_os = "linux")]
impl RunnerWorkspace {
    pub(crate) fn open(
        group_id: &str,
        group_workspace: &Path,
        member_workspace: Option<&str>,
        db_path: &Path,
    ) -> AppResult<Self> {
        let config_path = std::env::var_os("OHMYWORKPANEL_RUNNER_CONFIG")
            .ok_or("Web CLI Runner 未配置 OHMYWORKPANEL_RUNNER_CONFIG。")?;
        let config = fs::read(config_path).map_err(|e| format!("读取 Runner 配置：{e}"))?;
        let config: RunnerConfig =
            serde_json::from_slice(&config).map_err(|e| format!("解析 Runner 配置：{e}"))?;
        let data_dir = db_path
            .parent()
            .ok_or("Runner 无法确认平台数据目录。")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let group = group_workspace
            .canonicalize()
            .map_err(|e| format!("打开群工作区：{e}"))?;
        for path in [
            std::env::var_os("OHMYWORKPANEL_ROOT").map(PathBuf::from),
            std::env::current_exe().ok(),
        ]
        .into_iter()
        .flatten()
        .filter_map(|path| path.canonicalize().ok())
        {
            if overlaps(&group, &path) {
                return Err("Runner 工作区不得覆盖 Web 服务源码或可执行文件。".into());
            }
        }
        Self::open_grant(config, group_id, &group, member_workspace, &data_dir)
    }

    fn open_grant(
        config: RunnerConfig,
        group_id: &str,
        group_workspace: &Path,
        member_workspace: Option<&str>,
        data_dir: &Path,
    ) -> AppResult<Self> {
        if [config.uid, config.gid]
            .into_iter()
            .any(|id| id == 0 || id == u32::MAX)
        {
            return Err("Runner 必须使用有效的非 root UID/GID。".into());
        }
        let approved = config
            .workspaces
            .get(group_id)
            .ok_or("该群没有 Runner 工作区授权。")?;
        if !approved.is_absolute() {
            return Err("Runner 工作区授权必须使用绝对路径。".into());
        }
        let approved = approved
            .canonicalize()
            .map_err(|e| format!("打开授权路径：{e}"))?;
        let group = group_workspace
            .canonicalize()
            .map_err(|e| format!("打开群工作区：{e}"))?;
        if group != approved || overlaps(&group, data_dir) {
            return Err("群工作区与 Runner 授权不匹配，或与平台数据目录重叠。".into());
        }
        for (other_group, path) in &config.workspaces {
            if other_group != group_id {
                let other = path
                    .canonicalize()
                    .map_err(|e| format!("核对工作区授权：{e}"))?;
                if overlaps(&other, &group) {
                    return Err("不同群的 Runner 工作区授权不得重叠。".into());
                }
            }
        }

        let selected = member_workspace
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map_or_else(|| group.clone(), |path| group.join(path));
        // Keep the authorized directory open through spawn. Bubblewrap verifies
        // the mounted directory's identity when it consumes this descriptor.
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY)
            .open(&selected)
            .map_err(|e| format!("打开成员工作区：{e}"))?;
        let source = fs::read_link(fd_path(&directory)).map_err(|e| e.to_string())?;
        if !source.starts_with(&group) {
            return Err("成员工作区必须位于授权群工作区内。".into());
        }

        Ok(Self { config, directory })
    }

    pub(crate) fn resolve_executable(
        &self,
        candidates: Vec<String>,
        configured: Option<&str>,
    ) -> AppResult<PathBuf> {
        installed_tool(&candidates, configured)
    }

    pub(crate) fn command(&self, executable: &Path) -> AppResult<Command> {
        self.launch(executable, Access::Adapter)
    }

    /// Git inspection never inherits a CLI's network or workspace write grant.
    pub(crate) fn git_command(&self) -> AppResult<Command> {
        self.launch(Path::new("/usr/bin/git"), Access::GitRead)
    }

    // Only a newly created empty directory is passed to the CLI. The
    // underlying grant was checked by open, including the original UID/GID.
    pub(crate) fn for_collaboration(mut self) -> AppResult<(Self, tempfile::TempDir)> {
        let temp = tempfile::tempdir().map_err(|_| "无法创建协作临时目录。")?;
        fs::create_dir(temp.path().join("data")).map_err(|_| "无法创建协作临时目录。")?;
        self.directory = self.private_directory(&temp)?;
        Ok((self, temp))
    }

    // Only a panel-created scratch directory may be writable to the offline
    // scanner. The workspace itself keeps its usual read-only FD mount.
    pub(crate) fn prepare_snapshot(&self, view: &tempfile::TempDir) -> AppResult<PathBuf> {
        self.private_directory(view)?;
        Ok(fd_path(&self.directory))
    }

    fn private_directory(&self, view: &tempfile::TempDir) -> AppResult<File> {
        use std::os::unix::fs::PermissionsExt;
        let data = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(view.path().join("data"))
            .map_err(|_| "无法打开临时快照目录。")?;
        data.set_permissions(fs::Permissions::from_mode(0o700))
            .map_err(|_| "无法设置临时目录权限。")?;
        // SAFETY: data is a live descriptor for our new empty directory.
        if unsafe { libc::geteuid() } == 0
            && unsafe { libc::fchown(data.as_raw_fd(), self.config.uid, self.config.gid) } != 0
        {
            return Err("无法将临时快照目录交给 Runner。".into());
        }
        Ok(data)
    }

    pub(crate) fn git_snapshot_command(&self, view: &tempfile::TempDir) -> AppResult<Command> {
        let view = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(view.path())
            .map_err(|_| "无法打开临时 Git 目录。")?;
        self.launch_with_view(Path::new("/usr/bin/git"), Access::GitSnapshot, Some(view))
    }

    pub(crate) fn git_view_command(&self, view: &Path) -> AppResult<Command> {
        let view = File::open(view).map_err(|_| "无法打开临时 Git 目录。")?;
        self.launch_with_view(Path::new("/usr/bin/git"), Access::GitRead, Some(view))
    }

    pub(crate) fn check_git_push(&self) -> AppResult<()> {
        if !self.config.network {
            return Err("项目 Runner 未授权网络推送。".into());
        }
        Ok(())
    }

    pub(crate) fn git_push_command(&self, view: &Path) -> AppResult<Command> {
        self.check_git_push()?;
        let view = File::open(view).map_err(|_| "无法打开临时 Git 目录。")?;
        self.launch_with_view(Path::new("/usr/bin/git"), Access::GitPush, Some(view))
    }

    fn launch(&self, executable: &Path, access: Access) -> AppResult<Command> {
        self.launch_with_view(executable, access, None)
    }

    fn launch_with_view(
        &self,
        executable: &Path,
        access: Access,
        view: Option<File>,
    ) -> AppResult<Command> {
        // SAFETY: these POSIX calls take no pointers and have no preconditions.
        let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
        let mut cmd = if uid == 0 {
            let mut cmd = Command::new("/usr/bin/setpriv");
            cmd.args(["--reuid", &self.config.uid.to_string()])
                .args(["--regid", &self.config.gid.to_string()])
                .args(["--clear-groups", "--no-new-privs", "--", "/usr/bin/bwrap"]);
            cmd
        } else if (uid, gid) == (self.config.uid, self.config.gid) {
            let mut cmd = Command::new("/usr/bin/setpriv");
            cmd.args(["--no-new-privs", "--", "/usr/bin/bwrap"]);
            cmd
        } else {
            return Err("非 root 服务只能使用自身 UID/GID 运行 Runner。".into());
        };

        let workspace = if access == Access::GitPush {
            // A networked Git process sees only the pinned object database.
            // Never grant it an index, checkout, lock, hooks, or local config.
            self.check_git_push()?;
            if view.is_none() {
                return Err("缺少推送用的 Git 目录。".into());
            }
            let open = |parent: &File, name: &str| {
                OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                    .open(fd_path(parent).join(name))
                    .map_err(|_| "无法打开授权项目的对象目录。")
            };
            let meta = open(&self.directory, ".git")?;
            open(&meta, "objects")?
        } else {
            self.directory.try_clone().map_err(|e| e.to_string())?
        };
        let workspace_fd = workspace.as_raw_fd().to_string();
        let view_fd = view.as_ref().map(|file| file.as_raw_fd().to_string());
        // SAFETY: the child only clears CLOEXEC on captured directory FDs.
        // Bubblewrap consumes and closes them before starting the executable.
        unsafe {
            cmd.pre_exec(move || {
                for directory in std::iter::once(&workspace).chain(view.iter()) {
                    if libc::fcntl(directory.as_raw_fd(), libc::F_SETFD, 0) == -1 {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
        cmd.env_clear().current_dir("/").kill_on_drop(true).args([
            "--unshare-all",
            "--unshare-user",
            "--disable-userns",
        ]);
        if self.config.network && matches!(access, Access::Adapter | Access::GitPush) {
            cmd.arg("--share-net");
        }
        cmd.args([
            "--die-with-parent",
            "--new-session",
            "--ro-bind",
            "/usr",
            "/usr",
        ]);
        for path in ["/bin", "/lib", "/lib64", TOOLS] {
            cmd.args(["--ro-bind-try", path, path]);
        }
        for path in [
            "/etc/resolv.conf",
            "/etc/hosts",
            "/etc/nsswitch.conf",
            "/etc/passwd",
            "/etc/group",
            "/etc/ssl/certs",
        ] {
            cmd.args(["--ro-bind-try", path, path]);
        }
        cmd.args(["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp"])
            .args(["--dir", "/tmp/runner-home"])
            .args([
                if matches!(
                    access,
                    Access::GitRead | Access::GitPush | Access::GitSnapshot
                ) {
                    "--ro-bind-fd"
                } else {
                    "--bind-fd"
                },
                &workspace_fd,
                SANDBOX_WORKSPACE,
            ]);
        if let Some(fd) = view_fd {
            let mount = if access == Access::GitSnapshot {
                "--bind-fd"
            } else {
                "--ro-bind-fd"
            };
            cmd.args([mount, &fd, "/git-view"]);
        }
        cmd.args(["--chdir", SANDBOX_WORKSPACE])
            .args(["--setenv", "HOME", "/tmp/runner-home"])
            .args(["--setenv", "PATH", TOOL_PATH])
            .args(["--setenv", "LANG", "C.UTF-8"])
            .arg("--")
            .arg(executable);
        Ok(cmd)
    }
}

#[cfg(target_os = "linux")]
fn fd_path(directory: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd()))
}

#[cfg(target_os = "linux")]
fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Shared by execution, explicit checks and the queue. A configured path
/// has priority and cannot silently fall back to another installation.
#[cfg(target_os = "linux")]
pub(crate) fn installed_tool(
    candidates: &[String],
    configured: Option<&str>,
) -> AppResult<PathBuf> {
    if let Some(configured) = configured.map(str::trim).filter(|value| !value.is_empty()) {
        let path = Path::new(configured);
        if path.is_absolute() {
            if let Some(executable) = trusted_executable(path) {
                return Ok(executable);
            }
        }
        return Err("Runner CLI 必须安装在受信任的工具目录。".into());
    }
    for name in candidates {
        if let Some(path) =
            std::env::split_paths(TOOL_PATH).find_map(|dir| trusted_executable(&dir.join(name)))
        {
            return Ok(path);
        }
    }
    Err("Runner 的受信任工具目录未安装此 CLI。".into())
}
#[cfg(not(target_os = "linux"))]
pub(crate) fn installed_tool(_: &[String], _: Option<&str>) -> AppResult<std::path::PathBuf> {
    Err("Web 本地 CLI Runner 需要 Linux。".into())
}

pub(crate) fn has_tool(candidates: &[String]) -> bool {
    installed_tool(candidates, None).is_ok()
}

#[cfg(target_os = "linux")]
fn trusted_executable(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    (super::candidate_exists(&path) && (path.starts_with("/usr") || path.starts_with(TOOLS)))
        .then_some(path)
}

#[cfg(not(target_os = "linux"))]
impl RunnerWorkspace {
    pub(crate) fn open(_: &str, _: &Path, _: Option<&str>, _: &Path) -> AppResult<Self> {
        Err("Web 本地 CLI Runner 需要 Linux。".into())
    }

    pub(crate) fn resolve_executable(
        &self,
        _: Vec<String>,
        _: Option<&str>,
    ) -> AppResult<std::path::PathBuf> {
        Err("Web 本地 CLI Runner 需要 Linux。".into())
    }

    pub(crate) fn git_command(&self) -> AppResult<Command> {
        Err("Web 本地 CLI Runner 需要 Linux。".into())
    }

    pub(crate) fn check_git_push(&self) -> AppResult<()> {
        Err("Web Git 推送需要 Linux Runner。".into())
    }

    pub(crate) fn git_push_command(&self, _: &Path) -> AppResult<Command> {
        Err("Web Git 推送需要 Linux Runner。".into())
    }

    pub(crate) fn for_collaboration(self) -> AppResult<(Self, tempfile::TempDir)> {
        Err("Web 协作需要 Linux Runner。".into())
    }
    pub(crate) fn prepare_snapshot(&self, _: &tempfile::TempDir) -> AppResult<std::path::PathBuf> {
        Err("Web 工作区快照需要 Linux Runner。".into())
    }

    pub(crate) fn git_snapshot_command(&self, _: &tempfile::TempDir) -> AppResult<Command> {
        Err("Web 工作区快照需要 Linux Runner。".into())
    }

    pub(crate) fn git_view_command(&self, _: &Path) -> AppResult<Command> {
        Err("Web 本地 CLI Runner 需要 Linux。".into())
    }

    pub(crate) fn command(&self, _: &Path) -> AppResult<Command> {
        Err("Web 本地 CLI Runner 需要 Linux。".into())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn config(workspace: PathBuf) -> RunnerConfig {
        RunnerConfig {
            // SAFETY: these POSIX calls take no pointers and have no preconditions.
            uid: unsafe { libc::geteuid() }.max(1),
            gid: unsafe { libc::getegid() }.max(1),
            network: false,
            workspaces: HashMap::from([("g".into(), workspace)]),
        }
    }

    #[test]
    fn git_stays_offline_and_read_only_even_with_a_network_grant() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("project");
        fs::create_dir(&workspace).unwrap();
        let mut grant = config(workspace.clone());
        grant.network = true;
        let runner =
            RunnerWorkspace::open_grant(grant, "g", &workspace, None, &root.path().join("data"))
                .unwrap();
        let cmd = runner.git_command().unwrap();
        let args: Vec<_> = cmd.as_std().get_args().filter_map(|v| v.to_str()).collect();
        assert!(args.contains(&"--ro-bind-fd"));
        assert!(!args.contains(&"--bind-fd"));
        assert!(!args.contains(&"--share-net"));
        assert_eq!(args.last(), Some(&"/usr/bin/git"));

        let view = tempfile::tempdir().unwrap();
        let cmd = runner.git_view_command(view.path()).unwrap();
        let args: Vec<_> = cmd.as_std().get_args().filter_map(|s| s.to_str()).collect();
        assert_eq!(args.iter().filter(|s| **s == "--ro-bind-fd").count(), 2);
        assert!(args.contains(&"/git-view"));
        assert!(!args.contains(&"--bind-fd") && !args.contains(&"--share-net"));

        let snapshot = runner.git_snapshot_command(&view).unwrap();
        let args: Vec<_> = snapshot
            .as_std()
            .get_args()
            .filter_map(|v| v.to_str())
            .collect();
        assert!(args
            .windows(3)
            .any(|s| s[0] == "--ro-bind-fd" && s[2] == SANDBOX_WORKSPACE));
        assert!(args
            .windows(3)
            .any(|s| s[0] == "--bind-fd" && s[2] == "/git-view"));
        assert!(!args.contains(&"--share-net"));
        assert!(runner.git_push_command(view.path()).is_err());
        fs::create_dir_all(workspace.join(".git/objects")).unwrap();
        let denied = RunnerWorkspace::open_grant(
            config(workspace.clone()),
            "g",
            &workspace,
            None,
            &root.path().join("data"),
        )
        .unwrap();
        assert!(denied.check_git_push().is_err() && denied.git_push_command(view.path()).is_err());
        let push = runner.git_push_command(view.path()).unwrap();
        let args: Vec<_> = push
            .as_std()
            .get_args()
            .filter_map(|s| s.to_str())
            .collect();
        assert!(args.contains(&"--share-net"));
        assert_eq!(args.iter().filter(|s| **s == "--ro-bind-fd").count(), 2);
        assert!(!args.contains(&"--bind-fd"));
        let (store, meta) = runner.into_git_store().unwrap();
        assert_eq!(
            meta.canonicalize().unwrap(),
            workspace.join(".git").canonicalize().unwrap()
        );
        for write in [false, true] {
            let cmd = store.command(write).unwrap();
            let args: Vec<_> = cmd.as_std().get_args().filter_map(|v| v.to_str()).collect();
            assert_eq!(args.contains(&"--bind-fd"), write);
            assert_eq!(args.contains(&"--ro-bind-fd"), !write);
            assert!(!args.contains(&"--share-net"));
            assert_eq!(args.last(), Some(&"/usr/bin/git"));
        }
    }

    #[test]
    fn runner_grant_is_group_scoped_and_excludes_platform_data() {
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("project");
        let data = root.path().join("data");
        fs::create_dir(&workspace).unwrap();
        fs::create_dir(&data).unwrap();
        assert!(RunnerWorkspace::open_grant(
            config(workspace.clone()),
            "g",
            &workspace,
            None,
            &data
        )
        .is_ok());
        assert!(RunnerWorkspace::open_grant(
            config(workspace.clone()),
            "other",
            &workspace,
            None,
            &data
        )
        .is_err());
        assert!(RunnerWorkspace::open_grant(
            config(workspace.clone()),
            "g",
            &workspace,
            None,
            &workspace
        )
        .is_err());
        std::os::unix::fs::symlink(&data, workspace.join("linked")).unwrap();
        assert!(RunnerWorkspace::open_grant(
            config(workspace.clone()),
            "g",
            &workspace,
            Some("linked"),
            &data
        )
        .is_err());
        let mut root_user = config(workspace.clone());
        root_user.uid = 0;
        assert!(RunnerWorkspace::open_grant(root_user, "g", &workspace, None, &data).is_err());
        let mut overlapping = config(workspace.clone());
        overlapping
            .workspaces
            .insert("other".into(), root.path().into());
        assert!(RunnerWorkspace::open_grant(overlapping, "g", &workspace, None, &data).is_err());
    }

    #[tokio::test]
    #[ignore = "run the compiled test as root with SUDO_UID and SUDO_GID"]
    async fn root_runner_drops_identity_and_is_offline_by_default() {
        use std::os::unix::fs::{chown, MetadataExt, PermissionsExt};

        assert_eq!(unsafe { libc::geteuid() }, 0);
        let uid: u32 = std::env::var("SUDO_UID").unwrap().parse().unwrap();
        let gid: u32 = std::env::var("SUDO_GID").unwrap().parse().unwrap();
        let root = tempfile::tempdir().unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o711)).unwrap();
        let workspace = root.path().join("project");
        let data = root.path().join("data");
        fs::create_dir(&workspace).unwrap();
        fs::create_dir(&data).unwrap();
        chown(&workspace, Some(uid), Some(gid)).unwrap();
        let config: RunnerConfig = serde_json::from_value(serde_json::json!({
            "uid": uid, "gid": gid, "workspaces": {"g": workspace},
        }))
        .unwrap();
        let runner = RunnerWorkspace::open_grant(config, "g", &workspace, None, &data).unwrap();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let probe = r#"
import errno, os, socket, sys
from pathlib import Path
assert os.geteuid() == int(sys.argv[1]) and os.getegid() == int(sys.argv[2])
assert not os.getgroups()
assert os.readlink('/proc/self/ns/net') != sys.argv[3]
with socket.socket() as sock:
    sock.settimeout(2)
    assert sock.connect_ex(('127.0.0.1', int(sys.argv[4]))) in (errno.ECONNREFUSED, errno.ENETUNREACH)
Path('/workspace/owned').touch()
"#;
        let status = runner
            .command(Path::new("/usr/bin/python3"))
            .unwrap()
            .args(["-I", "-S", "-c", probe])
            .arg(uid.to_string())
            .arg(gid.to_string())
            .arg(fs::read_link("/proc/self/ns/net").unwrap())
            .arg(listener.local_addr().unwrap().port().to_string())
            .status()
            .await
            .unwrap();
        assert!(status.success());
        let file = fs::metadata(workspace.join("owned")).unwrap();
        assert_eq!((file.uid(), file.gid()), (uid, gid));
    }

    #[tokio::test]
    #[ignore = "requires Linux bubblewrap and unprivileged user namespaces"]
    async fn runner_mounts_only_selected_workspace_and_runs_non_root() {
        assert_ne!(
            unsafe { libc::geteuid() },
            0,
            "run the smoke test as a regular user"
        );
        let root = tempfile::tempdir().unwrap();
        let workspace = root.path().join("project");
        let data = root.path().join("data");
        fs::create_dir(&workspace).unwrap();
        fs::create_dir(&data).unwrap();
        fs::write(data.join("marker"), "host-only").unwrap();
        let mut smoke = config(workspace.clone());
        smoke.network = true;
        let runner = RunnerWorkspace::open_grant(smoke, "g", &workspace, None, &data).unwrap();
        let selected = root.path().join("selected");
        fs::rename(&workspace, &selected).unwrap();
        fs::create_dir(&workspace).unwrap();
        let status = runner.command(Path::new("/usr/bin/sh")).unwrap()
            .env("RUNNER_SMOKE_EXPLICIT", "allowed")
            .args(["-c", "test \"$(id -u)\" != 0 && test \"$PWD\" = /workspace && test \"$RUNNER_SMOKE_EXPLICIT\" = allowed && test -z \"$RUNNER_SMOKE_PARENT_ONLY\" && test ! -e \"$1\" && touch /workspace/ready", "runner-smoke"])
            .arg(data.join("marker"))
            .status()
            .await
            .unwrap();
        assert!(status.success());
        assert!(selected.join("ready").is_file());
        assert!(!workspace.join("ready").exists());
        let private =
            RunnerWorkspace::open_grant(config(selected.clone()), "g", &selected, None, &data)
                .unwrap();
        let (private, _private_dir) = private.for_collaboration().unwrap();
        let status=private.command(Path::new("/usr/bin/python3")).unwrap()
            .args(["-I","-S","-c","import os; assert os.getcwd() == '/workspace' and not os.listdir('/workspace'); open('only-here','w').close()"])
            .status().await.unwrap();
        assert!(status.success());
        assert!(!selected.join("only-here").exists());
        // Initialize with the normal adapter grant. Inspection of the same
        // pinned directory must still be offline and read-only.
        for args in [
            &["init", "-b", "main"][..],
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-m",
                "first",
            ][..],
        ] {
            assert!(runner
                .command(Path::new("/usr/bin/git"))
                .unwrap()
                .args(args)
                .status()
                .await
                .unwrap()
                .success());
        }
        assert!(selected.join(".git").is_dir());
        let head = runner
            .git_command()
            .unwrap()
            .args([
                "--git-dir=.git/",
                "--work-tree=.",
                "show-ref",
                "--verify",
                "--hash",
                "refs/heads/main",
            ])
            .output()
            .await
            .unwrap();
        assert!(head.status.success());
        assert_eq!(String::from_utf8(head.stdout).unwrap().trim().len(), 40);
        let write = runner
            .git_command()
            .unwrap()
            .args(["tag", "must-not-write"])
            .output()
            .await
            .unwrap();
        assert!(!write.status.success());
        assert!(!selected.join(".git/refs/tags/must-not-write").exists());

        // This smoke runs in its own process. The release grant is scoped to
        // this checkout, even when normal adapters have a network grant.
        use crate::{db, workflow::git_local};
        use std::os::unix::fs::PermissionsExt;
        let settings = root.path().join("runner.json");
        fs::write(
            &settings,
            serde_json::json!({
                "uid":runner.config.uid,"gid":runner.config.gid,"network":true,
                "workspaces":{"g":selected},
            })
            .to_string(),
        )
        .unwrap();
        std::env::set_var("OHMYWORKPANEL_RUNNER_CONFIG", settings);
        let db = data.join("panel.sqlite3");
        db::init_db(&db).unwrap();
        let c = db::open_db(&db).unwrap();
        c.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
                  VALUES('g','project',?1,'owner',1)",
            [selected.to_str().unwrap()],
        )
        .unwrap();
        let g = db::get_group(&c, "g").unwrap();
        let file = selected.join("sample.txt");
        fs::write(&file, "staged").unwrap();
        let staged = runner
            .command(Path::new("/usr/bin/git"))
            .unwrap()
            .args(["update-index", "--add", "--", "sample.txt"])
            .status()
            .await
            .unwrap();
        assert!(staged.success());
        fs::write(&file, "unstaged").unwrap();
        let hook = selected.join(".git/hooks/reference-transaction");
        fs::write(&hook, "#!/bin/sh\ntouch /workspace/hook-fired\nexit 1\n").unwrap();
        fs::set_permissions(hook, fs::Permissions::from_mode(0o755)).unwrap();
        let snapshot = git_local::inspect(&g, &db, true).await.unwrap();
        assert_eq!(snapshot.files, ["A sample.txt"]);
        let id = git_local::prepare(&g, &db, true, &snapshot, "release: offline")
            .await
            .unwrap();
        git_local::apply(&g, &db, true, &snapshot, &id, || Ok(()))
            .await
            .unwrap();
        assert_eq!(git_local::head(&g, &db, true, &snapshot).await.unwrap(), id);
        // The Agent uses the same Web grant. Its worktree comparison gets
        // no filters, and the only writable mount for branch creation is Git.
        use git_local::agent::{self, Request};
        fs::write(selected.join(".gitattributes"), "*.txt filter=blocked\n").unwrap();
        fs::write(selected.join("local-only.txt"), "must-not-appear").unwrap();
        for args in [
            ["filter.blocked.clean", "exit 1"],
            ["filter.blocked.required", "true"],
        ] {
            assert!(runner
                .command(Path::new("/usr/bin/git"))
                .unwrap()
                .arg("config")
                .args(args)
                .status()
                .await
                .unwrap()
                .success());
        }
        let index = fs::read(selected.join(".git/index")).unwrap();
        for (req, expect) in [
            (Request::Status, "local-only.txt"),
            (Request::Diff, "+unstaged"),
            (Request::Log, "release: offline"),
            (
                Request::Branch {
                    name: "topic/demo".into(),
                },
                "topic/demo",
            ),
        ] {
            let p = agent::prepare(&g, &db, true, &req).await.unwrap();
            let result = agent::apply(&g, &db, true, &p, || Ok(())).await.unwrap();
            assert!(result.contains(expect) && !result.contains("must-not-appear"));
            if req.writes() {
                assert_eq!(
                    agent::reconcile(&g, &db, true, &p).await.unwrap(),
                    Some(result)
                );
            }
        }
        assert_eq!(fs::read(selected.join(".git/index")).unwrap(), index);
        assert_eq!(
            fs::read_to_string(selected.join(".git/refs/heads/topic/demo"))
                .unwrap()
                .trim(),
            id
        );
        assert_eq!(
            fs::read_to_string(selected.join(".git/HEAD"))
                .unwrap()
                .trim(),
            "ref: refs/heads/main"
        );
        // Workspace snapshots are offline too. Only a new scratch index can
        // be written by the reader. The real branch still has "staged".
        use git_local::workspace as whole;
        fs::create_dir_all(selected.join(".git/info")).unwrap();
        fs::write(selected.join(".git/info/exclude"), "local-only.txt\n").unwrap();
        let preview = whole::inspect(&g, &db, true).await.unwrap();
        assert!(preview.files.iter().any(|p| p == "M sample.txt"));
        assert!(!preview.files.iter().any(|p| p.contains("local-only.txt")));
        let release = whole::prepare(&g, &db, true, &preview, "release: shared")
            .await
            .unwrap();
        let reference = format!("refs/ohmyworkpanel/releases/{}", "7".repeat(64));
        whole::apply(&g, &db, true, &preview, &release, &reference, || Ok(()))
            .await
            .unwrap();
        assert_eq!(
            whole::head(&g, &db, true, &preview, &reference)
                .await
                .unwrap(),
            Some(release)
        );
        assert_eq!(git_local::head(&g, &db, true, &snapshot).await.unwrap(), id);
        assert_eq!(fs::read(selected.join(".git/index")).unwrap(), index);
        let saved = runner
            .git_command()
            .unwrap()
            .args(["show", &format!("{reference}:sample.txt")])
            .output()
            .await
            .unwrap();
        assert!(saved.status.success());
        assert_eq!(saved.stdout, b"unstaged");
        let committed = runner
            .git_command()
            .unwrap()
            .args(["show", "HEAD:sample.txt"])
            .output()
            .await
            .unwrap();
        assert!(committed.status.success());
        assert_eq!(committed.stdout, b"staged");
        assert_eq!(fs::read_to_string(file).unwrap(), "unstaged");
        assert!(!selected.join("hook-fired").exists());
        assert!(!selected.join(".git/hook-fired").exists());
        let (store, _) = runner.into_git_store().unwrap();
        let network=store.runner.launch(Path::new("/usr/bin/python3"),Access::GitWrite).unwrap()
            .args(["-I","-S","-c","import os,sys;assert os.readlink('/proc/self/ns/net')!=sys.argv[1];assert os.path.isfile('/workspace/HEAD');assert not os.path.exists('/workspace/sample.txt')"])
            .arg(fs::read_link("/proc/self/ns/net").unwrap())
            .status().await.unwrap();
        assert!(network.success());
    }
}
