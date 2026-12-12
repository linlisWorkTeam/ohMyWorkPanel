//! Full worktree releases use a private index and a create-only version ref.
//! No branch lock or user index write participates in snapshot publication.
mod scan;

use super::{
    git_binding::sha, process::Repo, tree::Snapshot, Stage, BAD_COMMIT, CHANGED, DEADLINE, TIMEOUT,
};
use crate::{db::AppResult, models::Group};
use scan::Scan;
use std::path::Path;
use tokio::time::timeout;

fn same_repo(repo: &Repo<'_>, stage: &Stage) -> AppResult<()> {
    let (id, digest) = stage.digest.split_once(":workspace:").ok_or(CHANGED)?;
    if id != repo.identity()? || digest.len() != 64 || !sha(digest) || !sha(&stage.head) {
        return Err(CHANGED.into());
    }
    Ok(())
}

async fn scan<'a>(
    g: &'a Group,
    db: &Path,
    web: bool,
    repo: &Repo<'_>,
    expected: Option<&Stage>,
) -> AppResult<(Scan<'a>, Snapshot)> {
    if let Some(stage) = expected {
        same_repo(repo, stage)?;
    }
    // Only repository-local ignore files are accessible in the isolated
    // reader. Never silently drop a configured or included exclusion source.
    let keys = repo
        .read(
            &["config", "--no-includes", "--name-only", "--list", "-z"],
            128 * 1024,
        )
        .await?;
    if keys
        .split_terminator('\0')
        .any(|k| k == "core.excludesfile" || k == "include.path" || k.starts_with("includeif."))
    {
        return Err("仓库配置了自定义排除文件或外部配置，无法安全生成工作区快照。".into());
    }
    let branch = repo.workspace_checkout().await?;
    let head = repo.head(&branch).await?;
    if expected.is_some_and(|s| s.head != head || s.branch != branch) {
        return Err(CHANGED.into());
    }
    let view = Scan::open(g, db, web, &head)?;
    let snapshot = view.snapshot(repo, branch, head).await?;
    if expected.is_some_and(|s| s != &snapshot.stage) {
        return Err(CHANGED.into());
    }
    let current = Repo::open(g, db, web)?;
    let stage = &snapshot.stage;
    same_repo(&current, stage)?;
    if current.workspace_checkout().await? != stage.branch
        || current.head(&stage.branch).await? != stage.head
    {
        return Err(CHANGED.into());
    }
    Ok((view, snapshot))
}

pub(crate) async fn inspect(g: &Group, db: &Path, web: bool) -> AppResult<Stage> {
    timeout(DEADLINE, async {
        let repo = Repo::open(g, db, web)?;
        let (_, snapshot) = scan(g, db, web, &repo, None).await?;
        Ok(snapshot.stage)
    })
    .await
    .map_err(|_| TIMEOUT)?
}

pub(crate) async fn prepare(
    g: &Group,
    db: &Path,
    web: bool,
    stage: &Stage,
    message: &str,
) -> AppResult<String> {
    if !super::safe_title(message) {
        return Err(BAD_COMMIT.into());
    }
    timeout(DEADLINE, async {
        let repo = Repo::open(g, db, web)?;
        let (view, snapshot) = scan(g, db, web, &repo, Some(stage)).await?;
        repo.check_write(&stage.branch)?;
        view.write_blobs(&snapshot, &repo).await?;
        super::build_commit(&repo, &snapshot, message).await
    })
    .await
    .map_err(|_| TIMEOUT)?
}

pub(crate) async fn apply(
    g: &Group,
    db: &Path,
    web: bool,
    stage: &Stage,
    commit: &str,
    reference: &str,
    before: impl FnOnce() -> AppResult<()> + Send,
) -> AppResult<()> {
    if !sha(commit) || commit.len() != stage.head.len() {
        return Err(BAD_COMMIT.into());
    }
    timeout(DEADLINE, async {
        let repo = Repo::open(g, db, web)?;
        same_repo(&repo, stage)?;
        repo.create_release(reference, commit, || async {
            let (_, snapshot) = scan(g, db, web, &repo, Some(stage)).await?;
            super::check_commit(&repo, &snapshot, commit).await?;
            before()
        })
        .await
    })
    .await
    .map_err(|_| TIMEOUT)?
}

pub(crate) async fn head(
    g: &Group,
    db: &Path,
    web: bool,
    stage: &Stage,
    reference: &str,
) -> AppResult<Option<String>> {
    timeout(DEADLINE, async {
        let repo = Repo::open(g, db, web)?;
        same_repo(&repo, stage)?;
        repo.release_ref(reference).await
    })
    .await
    .map_err(|_| TIMEOUT)?
}
