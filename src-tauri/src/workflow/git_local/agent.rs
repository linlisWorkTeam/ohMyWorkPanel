//! The Agent protocol is an allowlist of actions, never Git arguments.
use super::{
    git_binding::{sha, valid},
    process::Repo,
    Stage, BAD_COMMIT, CHANGED, DEADLINE, TIMEOUT,
};
use tokio::time::timeout;

mod read;
use crate::{db::AppResult, models::Group};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "action",
    rename_all = "lowercase",
    deny_unknown_fields,
    from = "Wire"
)]
pub(crate) enum Request {
    Status,
    Diff,
    Log,
    Branch { name: String },
    Commit { message: String },
}

// Serde unit variants discard extra fields on internally tagged enums.
// Empty struct variants ensure that even read-only requests carry no options.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
enum Wire {
    Status {},
    Diff {},
    Log {},
    Branch { name: String },
    Commit { message: String },
}
impl From<Wire> for Request {
    fn from(w: Wire) -> Self {
        match w {
            Wire::Status {} => Self::Status,
            Wire::Diff {} => Self::Diff,
            Wire::Log {} => Self::Log,
            Wire::Branch { name } => Self::Branch { name },
            Wire::Commit { message } => Self::Commit { message },
        }
    }
}

impl Request {
    pub(crate) fn action(&self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Diff => "diff",
            Self::Log => "log",
            Self::Branch { .. } => "branch",
            Self::Commit { .. } => "commit",
        }
    }
    pub(crate) fn writes(&self) -> bool {
        matches!(self, Self::Branch { .. } | Self::Commit { .. })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Prepared {
    pub request: Request,
    stage: Stage,
    target: Option<String>,
    web: bool,
    group: String,
    workspace: String,
    checksum: String,
}

const INVALID_BRANCH: &str = "请使用不存在的本地分支短名。";
const UNAVAILABLE: &str = "无法在当前工作区核验本地 Git 操作。";

impl Prepared {
    // Detect a partial or inconsistent persisted plan before using it as
    // Git input. The scheduler separately checks the original request and grant.
    fn checksum(&self) -> AppResult<String> {
        use sha2::{Digest, Sha256};
        let raw = serde_json::to_vec(&(
            &self.request,
            &self.stage,
            &self.target,
            self.web,
            &self.group,
            &self.workspace,
        ))
        .map_err(|_| UNAVAILABLE)?;
        Ok(format!("{:x}", Sha256::digest(raw)))
    }
    fn open<'a>(&self, g: &'a Group, db: &Path, web: bool) -> AppResult<Repo<'a>> {
        if self.group != g.id
            || self.workspace != g.workspace_path
            || self.web != web
            || self.checksum()? != self.checksum
        {
            return Err(CHANGED.into());
        }
        let repo = Repo::open(g, db, web).map_err(|_| UNAVAILABLE)?;
        let (identity, _) = self.stage.digest.split_once(':').ok_or(CHANGED)?;
        if repo.identity()? != identity
            || !valid("branch", &self.stage.branch)
            || !sha(&self.stage.head)
        {
            return Err(CHANGED.into());
        }
        Ok(repo)
    }

    fn success(&self) -> AppResult<String> {
        let target = self.target.as_ref().ok_or(CHANGED)?;
        match &self.request {
            Request::Branch { name } => Ok(format!(
                "已从 {} 创建本地分支 {name}，未切换工作区。提交 {target}",
                self.stage.branch
            )),
            Request::Commit { .. } => Ok(format!(
                "已在 {} 提交暂存内容，提交 {target}",
                self.stage.branch
            )),
            _ => Err(CHANGED.into()),
        }
    }
}

pub(crate) async fn prepare(g: &Group, db: &Path, web: bool, r: &Request) -> AppResult<Prepared> {
    timeout(DEADLINE, async {
        let repo = Repo::open(g, db, web).map_err(|_| UNAVAILABLE)?;
        let stage = repo.snapshot().await?.stage;
        let target = match r {
            Request::Commit { message } => Some(super::prepare(g, db, web, &stage, message).await?),
            Request::Branch { name } => {
                if !valid("branch", name)
                    || name.eq_ignore_ascii_case("HEAD")
                    || name
                        .split('/')
                        .any(|s| s.ends_with('.') || s.to_ascii_lowercase().ends_with(".lock"))
                    || repo.lookup(name).await?.is_some()
                {
                    return Err(INVALID_BRANCH.into());
                }
                Some(stage.head.clone())
            }
            _ => None,
        };
        let mut p = Prepared {
            request: r.clone(),
            stage,
            target,
            web,
            group: g.id.clone(),
            workspace: g.workspace_path.clone(),
            checksum: String::new(),
        };
        p.checksum = p.checksum()?;
        Ok(p)
    })
    .await
    .map_err(|_| TIMEOUT)?
}

pub(crate) async fn apply(
    g: &Group,
    db: &Path,
    web: bool,
    p: &Prepared,
    before_write: impl FnOnce() -> AppResult<()> + Send,
) -> AppResult<String> {
    timeout(DEADLINE, async {
        let repo = p.open(g, db, web)?;
        let stage = &p.stage;
        let check = || before_write().map_err(|_| "授权已变化，本地 Git 操作已取消。".to_string());
        match (&p.request, p.target.as_deref()) {
            (Request::Commit { message }, Some(id)) if sha(id) => {
                let obj = repo.read(&["cat-file", "-p", id], 8192).await?;
                if obj
                    .split_once("\n\n")
                    .map(|(_, body)| body.strip_suffix('\n'))
                    != Some(Some(message.as_str()))
                {
                    return Err(BAD_COMMIT.into());
                }
                super::apply(g, db, web, stage, id, check).await?;
            }
            (Request::Branch { name }, Some(id)) if id == stage.head => {
                repo.verify(stage).await?;
                repo.create_branch(stage, name, check).await?;
            }
            (request, None) if !request.writes() => {
                repo.verify(stage).await?;
                let text = read::result(g, db, web, stage, request).await?;
                p.open(g, db, web)?.verify(stage).await?;
                return Ok(text);
            }
            _ => return Err(CHANGED.into()),
        }
        p.success()
    })
    .await
    .map_err(|_| TIMEOUT)?
}

// Never move a ref during recovery. Only the exact desired outcome or the
// still-valid original plan is conclusive; any other state requires a human.
pub(crate) async fn reconcile(
    g: &Group,
    db: &Path,
    web: bool,
    p: &Prepared,
) -> AppResult<Option<String>> {
    let repo = p.open(g, db, web)?;
    let current = match &p.request {
        Request::Branch { name } => repo.lookup(name).await?,
        Request::Commit { .. } => Some(repo.head(&p.stage.branch).await?),
        _ => return Ok(None),
    };
    if current.is_some() && current == p.target {
        return p.success().map(Some);
    }
    if matches!(p.request, Request::Branch { .. }) && current.is_some() {
        return Err(CHANGED.into());
    }
    repo.verify(&p.stage).await?;
    Ok(None)
}
