//! Offline local commits. Preview never writes the repository.
use crate::{db::AppResult, models::Group};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Stage {
    pub branch: String,
    pub head: String,
    pub digest: String,
    pub files: Vec<String>,
}

use super::git_binding;
use process::Repo;
use tokio::time::{timeout, Duration};

pub(crate) mod agent;
pub(crate) mod destination;
mod process;
#[cfg(test)]
mod tests;
mod tree;
pub(crate) mod workspace;

const CHANGED: &str = "分支、提交或暂存内容已改变，请重新预览。";
const INVALID: &str = "需要检出有效的本地分支和基线提交。";
const BAD_COMMIT: &str = "提交信息或提交对象与预览不一致。";
const TIMEOUT: &str = "本地 Git 操作超时，请核对提交结果。";
const DEADLINE: Duration = Duration::from_secs(30);

fn neutral_config(head: &str, _web: bool) -> AppResult<tempfile::TempDir> {
    use std::fs;
    const UNAVAILABLE: &str = "无法建立独立 Git 临时目录。";
    let scratch = tempfile::tempdir().map_err(|_| UNAVAILABLE)?;
    let root = scratch.path();
    fs::create_dir(root.join("refs")).map_err(|_| UNAVAILABLE)?;
    fs::write(root.join("HEAD"), "ref: refs/heads/unused\n").map_err(|_| UNAVAILABLE)?;
    if head.len() == 64 {
        fs::write(
            root.join("config"),
            "[core]\nrepositoryformatversion=1\n[extensions]\nobjectformat=sha256\n",
        )
        .map_err(|_| UNAVAILABLE)?;
    }
    // The runner drops privileges. Only constant configuration is
    // shared through this extra directory, never a working file.
    #[cfg(target_os = "linux")]
    if _web {
        use std::os::unix::fs::PermissionsExt;
        for path in [
            root.to_path_buf(),
            root.join("refs"),
            root.join("HEAD"),
            root.join("config"),
        ] {
            if path.exists() {
                let mode = if path.is_dir() { 0o755 } else { 0o644 };
                fs::set_permissions(path, fs::Permissions::from_mode(mode))
                    .map_err(|_| UNAVAILABLE)?;
            }
        }
    }
    Ok(scratch)
}

fn safe_title(title: &str) -> bool {
    !title.is_empty()
        && title.len() <= 4096
        && title.trim() == title
        && !title.starts_with('-')
        && !title
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

pub(crate) async fn inspect(group: &Group, path: &Path, web: bool) -> AppResult<Stage> {
    let repo = Repo::open(group, path, web)?;
    let stage = repo.snapshot().await?.stage;
    require_changes(&stage)?;
    Ok(stage)
}

fn require_changes(stage: &Stage) -> AppResult<()> {
    if stage.files.is_empty() {
        return Err("没有已暂存的改动，请先在本地暂存需要发布的文件。".into());
    }
    Ok(())
}

pub(crate) async fn prepare(
    group: &Group,
    path: &Path,
    web: bool,
    stage: &Stage,
    message: &str,
) -> AppResult<String> {
    require_changes(stage)?;
    if !safe_title(message) {
        return Err(BAD_COMMIT.into());
    }
    timeout(DEADLINE, async {
        let repo = Repo::open(group, path, web)?;
        let snapshot = repo.verify(stage).await?;
        repo.check_write(&stage.branch)?;
        build_commit(&repo, &snapshot, message).await
    })
    .await
    .map_err(|_| TIMEOUT)?
}

pub(crate) async fn apply(
    group: &Group,
    path: &Path,
    web: bool,
    stage: &Stage,
    commit: &str,
    before_cas: impl FnOnce() -> AppResult<()> + Send,
) -> AppResult<()> {
    require_changes(stage)?;
    if !git_binding::sha(commit) || commit.len() != stage.head.len() {
        return Err(BAD_COMMIT.into());
    }
    timeout(DEADLINE, async {
        let repo = Repo::open(group, path, web)?;
        let snapshot = repo.verify(stage).await?;
        check_commit(&repo, &snapshot, commit).await?;
        repo.advance(stage, commit, before_cas).await
    })
    .await
    .map_err(|_| TIMEOUT)?
}

async fn build_commit(
    repo: &Repo<'_>,
    snapshot: &tree::Snapshot,
    message: &str,
) -> AppResult<String> {
    let stage = &snapshot.stage;
    let tree = snapshot.build(repo).await?;
    snapshot.check_tree(repo, &tree).await?;
    repo.write_object(
        &[
            "commit-tree",
            &tree,
            "-p",
            &stage.head,
            "--no-gpg-sign",
            "-F",
            "-",
        ],
        format!("{message}\n").as_bytes(),
    )
    .await
}

async fn check_commit(repo: &Repo<'_>, snapshot: &tree::Snapshot, commit: &str) -> AppResult<()> {
    let stage = &snapshot.stage;
    let raw = repo.read(&["cat-file", "-p", commit], 8192).await?;
    let (headers, title) = raw.split_once("\n\n").ok_or(BAD_COMMIT)?;
    let lines: Vec<_> = headers.lines().collect();
    let [tree, parent, author, committer] = lines.as_slice() else {
        return Err(BAD_COMMIT.into());
    };
    let tree = tree
        .strip_prefix("tree ")
        .filter(|oid| git_binding::sha(oid))
        .ok_or(BAD_COMMIT)?;
    if parent.strip_prefix("parent ") != Some(stage.head.as_str())
        || !author.starts_with("author ohMyWorkPanel <panel@localhost> ")
        || !committer.starts_with("committer ohMyWorkPanel <panel@localhost> ")
        || !safe_title(title.strip_suffix('\n').ok_or(BAD_COMMIT)?)
    {
        return Err(BAD_COMMIT.into());
    }
    snapshot.check_tree(repo, tree).await
}

pub(crate) async fn head(
    group: &Group,
    path: &Path,
    web: bool,
    stage: &Stage,
) -> AppResult<String> {
    let repo = Repo::open(group, path, web)?;
    // A successful commit consumes the staged diff. Recovery can still
    // verify the original checkout, even after the user switches branches.
    let (expected, _) = stage.digest.split_once(':').ok_or(CHANGED)?;
    if repo.identity()? != expected {
        return Err(CHANGED.into());
    }
    repo.head(&stage.branch).await
}
