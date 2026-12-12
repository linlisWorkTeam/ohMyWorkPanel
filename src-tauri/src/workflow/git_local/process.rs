//! The Web grant pins a Git directory in a networkless runner. Desktop uses
//! only a validated local checkout, including reciprocally linked worktrees.
use super::{
    git_binding::{sha, valid, Reader},
    Stage, CHANGED, INVALID,
};
use crate::{
    adapters::runner::GitStore,
    db::AppResult,
    git_inspect::{self, local_entry},
    models::Group,
};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::timeout,
};

const ERROR: &str = "本地 Git 操作未成功，请检查仓库、文件权限和锁。";
const UNSAFE: &str = "Git 元数据路径或仓库状态不适合本地提交，请检查仓库。";

// Bind confirmation to the same working checkout and object store, even
// when the path now names a byte-for-byte copy of the original repository.
#[cfg(unix)]
pub(super) fn identity(path: &Path) -> AppResult<(u64, u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let stat = std::fs::metadata(path).map_err(|_| UNSAFE)?;
    Ok((stat.dev(), stat.ino(), stat.nlink()))
}

#[cfg(windows)]
pub(super) fn identity(path: &Path) -> AppResult<(u64, u64, u64)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
    };
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .map_err(|_| UNSAFE)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file handle stays open and info is writable for this call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(UNSAFE.into());
    }
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
        u64::from(info.nNumberOfLinks),
    ))
}

enum Backend<'a> {
    Desktop(Reader<'a>),
    Web(GitStore),
}

pub(super) struct Repo<'a> {
    backend: Backend<'a>,
    common: PathBuf,
    metadata: PathBuf,
}

impl<'a> Repo<'a> {
    pub(super) fn open(group: &'a Group, db: &Path, web: bool) -> AppResult<Self> {
        if !web
            && (group.workspace_path.starts_with(r"\\") || group.workspace_path.starts_with("//"))
        {
            return Err(UNSAFE.into());
        }
        let (backend, common, metadata) = match Reader::open(group, db, web)? {
            Reader::Web(workspace) => {
                let (store, meta) = workspace.into_git_store()?;
                (Backend::Web(store), meta.clone(), meta)
            }
            Reader::Desktop(path, common) => {
                local_entry(path)?;
                let meta = git_inspect::worktree_metadata(path)?;
                (
                    Backend::Desktop(Reader::Desktop(path, common.clone())),
                    common,
                    meta,
                )
            }
        };
        let result = Self {
            backend,
            common,
            metadata,
        };
        result.check_paths(None)?;
        Ok(result)
    }

    pub(super) fn identity(&self) -> AppResult<String> {
        use sha2::{Digest, Sha256};
        let (a, b, _) = identity(&self.metadata)?;
        let (c, d, _) = identity(&self.common)?;
        let mut hash = Sha256::new();
        for n in [a, b, c, d] {
            hash.update(n.to_le_bytes());
        }
        Ok(format!("{:x}", hash.finalize()))
    }

    fn check_paths(&self, branch: Option<&str>) -> AppResult<()> {
        git_inspect::validate_common(&self.common)?;
        for path in ["index", "HEAD", "logs", "logs/HEAD", "config.worktree"] {
            local_entry(&self.metadata.join(path))?;
        }
        if let Some(branch) = branch {
            for root in ["refs/heads", "logs/refs/heads"] {
                let mut path = self.common.clone();
                for segment in root.split('/').chain(branch.split('/')) {
                    path.push(segment);
                    local_entry(&path)?;
                }
            }
            // Git appends to existing reflogs in place. An alias to a user
            // file would modify it despite a metadata-only workspace mount.
            for log in [
                self.metadata.join("logs/HEAD"),
                self.common.join("logs/refs/heads").join(branch),
            ] {
                if local_entry(&log)? && identity(&log)?.2 != 1 {
                    return Err(UNSAFE.into());
                }
            }
        }
        Ok(())
    }

    // Loose objects may be written to any fan-out directory. In particular
    // do not let an existing bucket redirect a new tree or commit outside Git.
    pub(super) fn check_write(&self, branch: &str) -> AppResult<()> {
        self.check_paths(Some(branch))?;
        for item in std::fs::read_dir(self.common.join("objects")).map_err(|_| UNSAFE)? {
            let entry = item.map_err(|_| UNSAFE)?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.len() == 2 && name.bytes().all(|c| c.is_ascii_hexdigit()) {
                local_entry(&entry.path())?;
            }
        }
        Ok(())
    }

    fn command(&self, write: bool) -> AppResult<Command> {
        let (mut cmd, dir) = match &self.backend {
            Backend::Desktop(reader) => (reader.command()?, "--git-dir=.git"),
            Backend::Web(store) => (store.command(write).map_err(|_| ERROR)?, "--git-dir=."),
        };
        Reader::offline(&mut cmd, dir);
        cmd.args([
            "--no-pager",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "log.showSignature=false",
            "-c",
            "core.commitGraph=false",
            "-c",
            "core.untrackedCache=false",
            "-c",
            "i18n.commitEncoding=UTF-8",
            "-c",
            "diff.ignoreSubmodules=none",
        ])
        .env("GIT_AUTHOR_NAME", "ohMyWorkPanel")
        .env("GIT_AUTHOR_EMAIL", "panel@localhost")
        .env("GIT_COMMITTER_NAME", "ohMyWorkPanel")
        .env("GIT_COMMITTER_EMAIL", "panel@localhost")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
        Ok(cmd)
    }

    pub(super) async fn read(&self, args: &[&str], limit: usize) -> AppResult<String> {
        self.run(args, None, limit).await
    }

    pub(super) async fn write_object(&self, args: &[&str], input: &[u8]) -> AppResult<String> {
        let id = self.run(args, Some(input), 128).await?;
        let id = id.trim();
        if !sha(id) {
            return Err(INVALID.into());
        }
        Ok(id.to_string())
    }

    async fn run(&self, args: &[&str], input: Option<&[u8]>, limit: usize) -> AppResult<String> {
        let mut child = self
            .command(input.is_some())?
            .args(args)
            .spawn()
            .map_err(|_| ERROR)?;
        timeout(Duration::from_secs(5), async {
            let mut stdin = child.stdin.take().ok_or(ERROR)?;
            if let Some(data) = input {
                stdin.write_all(data).await.map_err(|_| ERROR)?;
            }
            drop(stdin);
            let mut out = Vec::new();
            child
                .stdout
                .take()
                .ok_or(ERROR)?
                .take(limit as u64 + 1)
                .read_to_end(&mut out)
                .await
                .map_err(|_| ERROR)?;
            if out.len() > limit {
                return Err("Git 输出超过预览限制，请缩小本次提交范围。".to_owned());
            }
            if !child.wait().await.map_err(|_| ERROR)?.success() {
                return Err(ERROR.into());
            }
            String::from_utf8(out).map_err(|_| "暂不支持非 UTF-8 的 Git 路径。".into())
        })
        .await
        .map_err(|_| "本地 Git 操作超时。")?
    }

    pub(super) async fn head(&self, branch: &str) -> AppResult<String> {
        self.lookup(branch).await?.ok_or_else(|| INVALID.into())
    }

    pub(super) async fn lookup(&self, branch: &str) -> AppResult<Option<String>> {
        if !valid("branch", branch) {
            return Err(INVALID.into());
        }
        self.check_paths(Some(branch))?;
        self.exact_ref(&format!("refs/heads/{branch}")).await
    }

    fn release_paths(&self, name: &str) -> AppResult<()> {
        if !name
            .strip_prefix("refs/ohmyworkpanel/releases/")
            .is_some_and(|digest| {
                digest.len() == 64
                    && sha(digest)
                    && digest.bytes().all(|ch| !ch.is_ascii_uppercase())
            })
        {
            return Err(INVALID.into());
        }
        // Web pins .git with O_DIRECTORY | O_NOFOLLOW. Its /proc/self/fd
        // handle is itself a link, unlike every entry below that handle.
        if matches!(self.backend, Backend::Desktop(_)) {
            local_entry(&self.common)?;
        }
        local_entry(&self.common.join("logs"))?;
        for mut path in [self.common.clone(), self.common.join("logs")] {
            for part in name.split('/') {
                path.push(part);
                local_entry(&path)?;
            }
            if local_entry(&path)? && (!path.is_file() || identity(&path)?.2 != 1) {
                return Err(UNSAFE.into());
            }
        }
        Ok(())
    }

    pub(super) async fn release_ref(&self, name: &str) -> AppResult<Option<String>> {
        self.release_paths(name)?;
        if local_entry(&self.common.join(format!("{name}.lock")))? {
            return Err("工作区快照引用仍被锁定。".into());
        }
        self.exact_ref(name).await
    }

    async fn exact_ref(&self, name: &str) -> AppResult<Option<String>> {
        let output = self
            .read(
                &[
                    "for-each-ref",
                    "--format=%(refname)%00%(symref)%00%(objectname)%00%(objecttype)",
                    name,
                ],
                2048,
            )
            .await?;
        if output.is_empty() && !local_entry(&self.common.join(name))? {
            return Ok(None);
        }
        let mut fields = output.trim_end().split('\0');
        if fields.next() != Some(name) || fields.next() != Some("") {
            return Err(INVALID.into());
        }
        let oid = fields.next().filter(|s| sha(s)).ok_or(INVALID)?;
        if fields.next() != Some("commit") || fields.next().is_some() {
            return Err(INVALID.into());
        }
        Ok(Some(oid.into()))
    }

    pub(super) async fn checkout(&self) -> AppResult<String> {
        if !local_entry(&self.metadata.join("index"))? {
            return Err("未找到 Git 暂存区。".into());
        }
        self.workspace_checkout().await
    }

    pub(super) async fn workspace_checkout(&self) -> AppResult<String> {
        for entry in [
            "index.lock",
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "REBASE_HEAD",
            "sequencer",
            "rebase-merge",
            "rebase-apply",
        ] {
            if local_entry(&self.metadata.join(entry))? {
                return Err("仓库正处于其他 Git 操作中，请处理完成再预览。".into());
            }
        }
        let sym = self
            .read(&["symbolic-ref", "--no-recurse", "HEAD"], 1024)
            .await
            .map_err(|_| "请先切换到本地分支。")?;
        sym.trim_end()
            .strip_prefix("refs/heads/")
            .filter(|s| valid("branch", s))
            .map(str::to_owned)
            .ok_or_else(|| INVALID.into())
    }

    // prepare grabs the exact branch lock and, for the checked-out branch,
    // Git's HEAD lock. Recheck under those locks before authorizing commit.
    pub(super) async fn advance(
        &self,
        stage: &Stage,
        id: &str,
        before_cas: impl FnOnce() -> AppResult<()> + Send,
    ) -> AppResult<()> {
        let ops = format!("update refs/heads/{} {id} {}\n", stage.branch, stage.head);
        self.change_refs(stage, ops, None, before_cas).await
    }

    pub(super) async fn create_branch(
        &self,
        stage: &Stage,
        name: &str,
        before_cas: impl FnOnce() -> AppResult<()> + Send,
    ) -> AppResult<()> {
        if self.lookup(name).await?.is_some() {
            return Err(CHANGED.into());
        }
        self.check_write(name)?;
        let ops = format!(
            "verify refs/heads/{} {}\ncreate refs/heads/{name} {}\n",
            stage.branch, stage.head, stage.head
        );
        self.change_refs(stage, ops, None, before_cas).await
    }

    pub(super) fn single_checkout(&self) -> AppResult<()> {
        let trees = self.common.join("worktrees");
        if self.common != self.metadata
            || (local_entry(&trees)?
                && std::fs::read_dir(trees)
                    .map_err(|_| UNSAFE)?
                    .next()
                    .is_some())
        {
            return Err("项目存在多个工作树，不能自动合并。".into());
        }
        Ok(())
    }

    pub(super) async fn fast_forward(
        &self,
        stage: &Stage,
        name: &str,
        old: &str,
        before_cas: impl FnOnce() -> AppResult<()> + Send,
    ) -> AppResult<()> {
        if name.eq_ignore_ascii_case(&stage.branch)
            || !sha(old)
            || old == stage.head
            || self.head(name).await? != old
        {
            return Err(CHANGED.into());
        }
        self.single_checkout()?;
        self.check_write(name)?;
        let ops = format!(
            "verify refs/heads/{} {}\nupdate refs/heads/{name} {} {old}\n",
            stage.branch, stage.head, stage.head
        );
        self.change_refs(stage, ops, Some((name, old)), before_cas)
            .await
    }

    async fn change_refs(
        &self,
        stage: &Stage,
        ops: String,
        merge: Option<(&str, &str)>,
        before_cas: impl FnOnce() -> AppResult<()> + Send,
    ) -> AppResult<()> {
        self.check_write(&stage.branch)?;
        self.transact(&ops, || async {
            self.verify(stage).await.map_err(|_| CHANGED.to_string())?;
            if let Some((name, old)) = merge {
                self.single_checkout()?;
                if self.head(name).await? != old {
                    return Err(CHANGED.into());
                }
                self.check_write(name)?;
            }
            before_cas()
        })
        .await
    }

    pub(super) async fn create_release<F>(
        &self,
        name: &str,
        id: &str,
        authorize: impl FnOnce() -> F,
    ) -> AppResult<()>
    where
        F: std::future::Future<Output = AppResult<()>>,
    {
        if !sha(id) || self.release_ref(name).await?.is_some() {
            return Err("快照引用不可用或已经存在。".into());
        }
        self.transact(&format!("create {name} {id}\n"), || async {
            self.release_paths(name)?;
            authorize().await
        })
        .await
    }

    async fn transact<F>(&self, ops: &str, authorize: impl FnOnce() -> F) -> AppResult<()>
    where
        F: std::future::Future<Output = AppResult<()>>,
    {
        let mut child = self
            .command(true)?
            .args(["update-ref", "--no-deref", "--stdin"])
            .spawn()
            .map_err(|_| ERROR)?;
        let mut input = child.stdin.take().ok_or(ERROR)?;
        let mut output = child.stdout.take().ok_or(ERROR)?;
        let request = format!("start\n{ops}prepare\n");
        input
            .write_all(request.as_bytes())
            .await
            .map_err(|_| ERROR)?;
        const PREPARED: &[u8] = b"start: ok\nprepare: ok\n";
        let mut buf = [0; PREPARED.len()];
        output.read_exact(&mut buf).await.map_err(|_| ERROR)?;
        if &buf[..] != PREPARED {
            return Err(ERROR.into());
        }
        let checked = authorize().await;
        let proceed = checked.is_ok();
        input
            .write_all(if proceed { b"commit\n" } else { b"abort\n" })
            .await
            .map_err(|_| ERROR)?;
        drop(input);
        let status = child.wait().await.map_err(|_| ERROR)?;
        checked?;
        if !status.success() {
            return Err(ERROR.into());
        }
        Ok(())
    }
}
