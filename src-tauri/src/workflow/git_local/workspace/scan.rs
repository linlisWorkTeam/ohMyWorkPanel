//! Reconstruct the disk state without touching the real index. The temporary
//! repository reads HEAD from an alternate, but creates all new objects privately.
use super::{AppResult, Group, Path, Repo, Snapshot, CHANGED};
use crate::{
    git_inspect::local_entry,
    workflow::{
        git_binding::Reader,
        git_local::{neutral_config, process::identity, tree::safe},
    },
};
use std::{fs, path::PathBuf, process::Stdio};
use tokio::{io::AsyncWriteExt, process::Command};

const FILE: usize = 32 * 1024 * 1024;
const TOTAL: u64 = 512 * 1024 * 1024;
const LIST: usize = 4 * 1024 * 1024;
const UNSAFE: &str = "工作区包含链接、嵌套仓库或不支持的路径，无法保存快照。";
const LIMIT: &str = "工作区快照超过限制，单个文件最多 32 MiB，合计最多 512 MiB。";
const TEMP: &str = "需要工作区以外的独立临时目录。";
const EXCLUDE: &str = ":(exclude,top,icase).ohmyworkpanel";

pub(super) struct Scan<'a> {
    reader: Reader<'a>,
    temp: tempfile::TempDir,
    workspace: PathBuf,
    common: PathBuf,
}

fn regular(path: &Path) -> AppResult<Option<u64>> {
    if !local_entry(path)? {
        return Ok(None);
    }
    let m = path.symlink_metadata().map_err(|_| UNSAFE)?;
    if !m.is_file() || identity(path)?.2 != 1 {
        return Err(UNSAFE.into());
    }
    Ok(Some(m.len()))
}

fn allowed(path: &str) -> bool {
    safe(path)
        && !path.contains('\\')
        && !path.contains(':')
        && !path
            .split('/')
            .next()
            .is_some_and(|p| p.eq_ignore_ascii_case(".ohmyworkpanel"))
}

impl<'a> Scan<'a> {
    pub(super) fn open(g: &'a Group, db: &Path, web: bool, head: &str) -> AppResult<Self> {
        let reader = Reader::open(g, db, web)?;
        let work = Path::new(&g.workspace_path)
            .canonicalize()
            .map_err(|_| UNSAFE)?;
        if std::env::temp_dir()
            .canonicalize()
            .map_err(|_| TEMP)?
            .starts_with(&work)
            || db.canonicalize().is_ok_and(|p| p.starts_with(&work))
        {
            return Err(TEMP.into());
        }
        let temp = neutral_config(head, web)?;
        let root = temp.path();
        fs::create_dir(root.join("data")).map_err(|_| TEMP)?;
        fs::create_dir(root.join("info")).map_err(|_| TEMP)?;
        // Highest-priority attributes disable both external filters and
        // built-in EOL/encoding/ident normalization, including for CRLF.
        fs::write(
            root.join("info/attributes"),
            "* -text !eol -filter !crlf !working-tree-encoding !ident\n",
        )
        .map_err(|_| TEMP)?;
        #[cfg(target_os = "linux")]
        if web {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(root.join("info"), fs::Permissions::from_mode(0o755))
                .map_err(|_| TEMP)?;
            fs::set_permissions(
                root.join("info/attributes"),
                fs::Permissions::from_mode(0o644),
            )
            .map_err(|_| TEMP)?;
        }
        let (workspace, common) = match &reader {
            Reader::Web(runner) => {
                let pinned = runner.prepare_snapshot(&temp)?;
                let git = pinned.join(".git");
                if !local_entry(&git)? || !git.is_dir() {
                    return Err(UNSAFE.into());
                }
                (pinned, git)
            }
            Reader::Desktop(dir, git) => (dir.to_path_buf(), git.clone()),
        };
        local_entry(&common.join("info"))?;
        regular(&common.join("info/exclude"))?;
        regular(&workspace.join(".gitignore"))?;
        regular(&workspace.join(".gitattributes"))?;
        Ok(Self {
            reader,
            temp,
            workspace,
            common,
        })
    }

    fn command(&self) -> AppResult<Command> {
        let (mut cmd, root, git) = match &self.reader {
            Reader::Web(runner) => (
                runner.git_snapshot_command(&self.temp)?,
                Path::new("/git-view"),
                Path::new("/workspace/.git"),
            ),
            reader => (reader.command()?, self.temp.path(), self.common.as_path()),
        };
        Reader::offline(
            &mut cmd,
            &format!("--git-dir={}", root.to_str().ok_or(TEMP)?),
        );
        let objects = git.join("objects");
        if objects
            .to_str()
            .ok_or(UNSAFE)?
            .contains(if cfg!(windows) { ';' } else { ':' })
        {
            return Err(UNSAFE.into());
        }
        cmd.env("GIT_INDEX_FILE", root.join("data/index"))
            .env("GIT_OBJECT_DIRECTORY", root.join("data"))
            .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", objects)
            .args([
                "--no-pager",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.untrackedCache=false",
                "-c",
                "core.commitGraph=false",
                "-c",
            ])
            .arg(format!(
                "core.excludesFile={}",
                git.join("info/exclude").to_str().ok_or(UNSAFE)?
            ));
        #[cfg(windows)]
        cmd.args(["-c", "core.fileMode=false"]);
        Ok(cmd)
    }

    async fn read(&self, args: &[&str], limit: usize) -> AppResult<String> {
        Reader::output(self.command()?, args, limit).await
    }

    // Feed only the NUL-delimited names we just checked. A second "add ."
    // traversal could otherwise include a new file or pick up panel data.
    async fn add(&self, names: &str) -> AppResult<()> {
        if names.is_empty() {
            return Err("工作区没有可保存的改动。".into());
        }
        let mut child = self
            .command()?
            .args([
                "--literal-pathspecs",
                "add",
                "-A",
                "--pathspec-file-nul",
                "--pathspec-from-file=-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| TEMP)?;
        child
            .stdin
            .take()
            .ok_or(TEMP)?
            .write_all(names.as_bytes())
            .await
            .map_err(|_| CHANGED)?;
        if !child.wait().await.map_err(|_| CHANGED)?.success() {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    fn validate(&self, list: &str) -> AppResult<()> {
        let mut total = 0;
        let mut dirs = std::collections::HashSet::new();
        for name in list.split_terminator('\0') {
            if !allowed(name) {
                return Err(UNSAFE.into());
            }
            let mut path = self.workspace.clone();
            let mut segments = name.split('/').peekable();
            while let Some(part) = segments.next() {
                path.push(part);
                if segments.peek().is_none() {
                    let size = regular(&path)?.unwrap_or(0);
                    total += size;
                    if size > FILE as u64 || total > TOTAL {
                        return Err(LIMIT.into());
                    }
                } else if dirs.insert(path.clone()) && local_entry(&path)? {
                    if !path.is_dir() || local_entry(&path.join(".git"))? {
                        return Err(UNSAFE.into());
                    }
                    regular(&path.join(".gitignore"))?;
                    regular(&path.join(".gitattributes"))?;
                }
            }
        }
        Ok(())
    }

    pub(super) async fn snapshot(
        &self,
        repo: &Repo<'_>,
        branch: String,
        head: String,
    ) -> AppResult<Snapshot> {
        // Never use real index entries to choose content. Detect unresolved
        // or sparse entries so missing paths cannot silently become deletes.
        let flags = repo.read(&["ls-files", "-t", "-z"], LIST).await?;
        if flags
            .split_terminator('\0')
            .any(|entry| !entry.starts_with("H "))
        {
            return Err("请先处理索引冲突或稀疏检出。".into());
        }
        self.read(&["read-tree", &head], 1024).await?;
        let names = self
            .read(
                &[
                    "ls-files",
                    "--cached",
                    "--others",
                    "--exclude-standard",
                    "-z",
                    "--",
                    ".",
                    EXCLUDE,
                ],
                LIST,
            )
            .await?;
        self.validate(&names)?;
        self.add(&names).await?;
        let raw = self
            .read(
                &[
                    "diff-index",
                    "--cached",
                    "--raw",
                    "--no-abbrev",
                    "--no-renames",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--ignore-submodules=none",
                    "-z",
                    &head,
                    "--",
                ],
                1024 * 1024,
            )
            .await?;
        let snapshot =
            Snapshot::parse(branch, head, raw, format!("{}:workspace", repo.identity()?))?;
        if snapshot.stage.files.is_empty() {
            return Err("工作区没有可保存的改动。".into());
        }
        let candidates: std::collections::HashSet<_> = names.split_terminator('\0').collect();
        if snapshot
            .stage
            .files
            .iter()
            .any(|n| !candidates.contains(&n[2..]))
        {
            return Err(UNSAFE.into());
        }
        snapshot.workspace_blobs()?;
        Ok(snapshot)
    }

    pub(super) async fn write_blobs(&self, snapshot: &Snapshot, repo: &Repo<'_>) -> AppResult<()> {
        for oid in snapshot.workspace_blobs()? {
            let bytes = Reader::bytes(self.command()?, &["cat-file", "blob", oid], FILE).await?;
            if repo
                .write_object(&["hash-object", "-w", "--no-filters", "--stdin"], &bytes)
                .await?
                != oid
            {
                return Err(CHANGED.into());
            }
        }
        Ok(())
    }
}
