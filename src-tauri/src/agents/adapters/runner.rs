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
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunnerConfig {
    uid: u32,
    gid: u32,
    #[serde(default)]
    network: bool,
    workspaces: HashMap<String, PathBuf>,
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
            if let Some(path) = std::env::split_paths(TOOL_PATH)
                .find_map(|dir| trusted_executable(&dir.join(&name)))
            {
                return Ok(path);
            }
        }
        Err("Runner 的受信任工具目录未安装此 CLI。".into())
    }

    pub(crate) fn command(&self, executable: &Path) -> AppResult<Command> {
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

        let workspace = self.directory.try_clone().map_err(|e| e.to_string())?;
        let workspace_fd = workspace.as_raw_fd().to_string();
        // SAFETY: the child only clears CLOEXEC on the captured directory FD.
        // Bubblewrap consumes and closes it before starting the adapter.
        unsafe {
            cmd.pre_exec(move || {
                if libc::fcntl(workspace.as_raw_fd(), libc::F_SETFD, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        cmd.env_clear().current_dir("/").kill_on_drop(true).args([
            "--unshare-all",
            "--unshare-user",
            "--disable-userns",
        ]);
        if self.config.network {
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
            .args(["--bind-fd", &workspace_fd, SANDBOX_WORKSPACE])
            .args(["--chdir", SANDBOX_WORKSPACE])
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

#[cfg(target_os = "linux")]
fn trusted_executable(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    (path.is_file() && (path.starts_with("/usr") || path.starts_with(TOOLS))).then_some(path)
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
    }
}
