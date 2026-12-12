//! Two-phase local publication. Only a reviewed staged tree may update a branch.
use super::access::{Error, Versions};
use super::ProjectVersion;
use crate::db::AppResult;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub preview_id: String,
    pub version_id: String,
    pub mode: String,
    pub workspace_path: String,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub files: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub version_id: String,
    pub mode: String,
    pub status: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub reason: String,
}

use super::{
    acceptance,
    access::Target,
    git_binding::{self, Binding},
    git_local::{self, Stage},
    versions,
};
use crate::{db, models::Group};
use std::{
    fs::{File, OpenOptions},
    path::Path,
};

#[cfg(test)]
mod tests;

const STALE: &str = "发布预览或终验已失效，请刷新后重新预览。";
const PENDING: &str = "发布未完成，请先核对原分支的提交记录。";
const UNCERTAIN: &str = "无法核对原分支的提交号，请确认本地仓库与访问权限后再核对。";
const NO_WRITE: &str = "未更新本地分支。请检查 Git 状态后重新预览。";
const BUSY: &str = "正在处理 Git 发布，请稍后再核对。";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Scope {
    group: String,
    version: String,
    name: String,
    workspace: String,
    binding: Binding,
    report: String,
    fingerprint: String,
}
impl Scope {
    fn verified(c: &Connection, g: &Group, version: &str) -> AppResult<Self> {
        let v = versions::require_current(c, version)?;
        if v.group_id != g.id || v.status != "awaiting_release" {
            return Err("请先完成本版本预验收和用户终验。".into());
        }
        let approval = acceptance::require_approved(c, &v)?;
        let binding = git_binding::bindings(c, &g.id)?
            .remove(version)
            .ok_or("当前版本未确认 Git 关联。")?;
        Ok(Self {
            group: g.id.clone(),
            version: version.to_owned(),
            name: v.name,
            workspace: g.workspace_path.clone(),
            binding,
            report: approval.report_id,
            fingerprint: approval.report.fingerprint,
        })
    }
    fn repository_matches(&self, c: &Connection, g: &Group, version: &str) -> AppResult<()> {
        if self.group != g.id
            || self.workspace != g.workspace_path
            || self.version != version
            || git_binding::bindings(c, &g.id)?.get(version) != Some(&self.binding)
        {
            return Err("原工作区或 Git 关联已变更，请恢复后再核对。".into());
        }
        Ok(())
    }
    async fn verify_ref(&self, group: &Group, path: &Path, web: bool) -> AppResult<()> {
        let found = git_binding::resolve(group, path, web, &self.binding.kind, &self.binding.value)
            .await
            .map_err(|_| "无法核对已关联的本地 Git 引用，请检查仓库与访问权限。")?;
        if found != self.binding {
            return Err("已关联的 Git 引用已移动，请重新核对版本关联。".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Operation {
    id: String,
    actor: Option<String>,
    scope: Scope,
    stage: Option<Stage>,
    message: String,
    expected: Option<String>,
    status: String,
    reason: String,
    acknowledged: Option<(Scope, Option<String>)>,
}
impl Operation {
    fn mode(&self) -> &str {
        if self.stage.is_some() {
            "commit"
        } else {
            "panel"
        }
    }
    fn preview(&self) -> Preview {
        Preview {
            preview_id: self.id.clone(),
            version_id: self.scope.version.clone(),
            mode: self.mode().into(),
            workspace_path: self.scope.workspace.clone(),
            message: self.message.clone(),
            branch: self.stage.as_ref().map(|s| s.branch.clone()),
            head: self.stage.as_ref().map(|s| s.head.clone()),
            files: self
                .stage
                .as_ref()
                .map(|s| s.files.clone())
                .unwrap_or_default(),
        }
    }
    fn receipt(&self) -> Receipt {
        Receipt {
            version_id: self.scope.version.clone(),
            mode: self.mode().into(),
            status: self.status.clone(),
            branch: self.stage.as_ref().map(|s| s.branch.clone()),
            commit: if self.status == "released" {
                self.expected.clone()
            } else {
                None
            },
            reason: self.reason.clone(),
        }
    }
    fn persist(&self, c: &Connection, actor: Option<&str>) -> AppResult<()> {
        db::set_setting_str(
            c,
            &operation_key(&self.scope.version),
            &serde_json::to_string(self).map_err(|e| e.to_string())?,
        )?;
        let audit = serde_json::json!({
            "time":db::now(),"group":self.scope.group,"versionId":self.scope.version,
            "operation":self.id,"actor":actor.unwrap_or("seed-user-root"),"web":actor.is_some(),
            "reportId":self.scope.report,"expected":self.expected,"receipt":self.receipt(),
            "head":self.stage.as_ref().map(|s|&s.head),
            "digest":self.stage.as_ref().map(|s|&s.digest)
        });
        db::set_setting_str(
            c,
            &format!("version.git-release.audit.{}", db::id()),
            &audit.to_string(),
        )
    }
}
fn operation_key(version: &str) -> String {
    format!("version.git-release.operation.{version}")
}
fn preview_prefix(version: &str) -> String {
    format!("version.git-release.preview.{}.{version}.", version.len())
}
fn read(c: &Connection, key: &str) -> AppResult<Option<Operation>> {
    db::get_setting_str(c, key)?
        .map(|raw| serde_json::from_str(&raw).map_err(|_| "发布记录无效，请核对。".into()))
        .transpose()
}
pub(super) fn discard(c: &Connection, version: &str) -> AppResult<()> {
    c.execute(
        "DELETE FROM app_settings WHERE instr(key,?1)=1",
        [preview_prefix(version)],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
pub(super) fn ensure_clear(c: &Connection, version: &str) -> AppResult<()> {
    if read(c, &operation_key(version))?.is_some_and(|op| op.status == "pending") {
        return Err(PENDING.into());
    }
    Ok(())
}
pub(super) fn board(
    c: &Connection,
    versions: &[ProjectVersion],
) -> AppResult<HashMap<String, Receipt>> {
    let mut results = HashMap::new();
    for v in versions {
        if let Some(op) = read(c, &operation_key(&v.id))? {
            if op.scope.group == v.group_id && op.scope.version == v.id {
                results.insert(v.id.clone(), op.receipt());
            }
        }
    }
    Ok(results)
}

// SQLite protects each transition. This separate process lock prevents a
// concurrent recovery mistaking "not yet applied" for "not applied". The OS
// releases it on process exit. Never lock SQLite or Git's own files.
fn acquire(path: &Path, version: &str) -> AppResult<File> {
    use sha2::{Digest, Sha256};
    let mut name = path
        .canonicalize()
        .map_err(|_| "无法取得本地发布锁。")?
        .into_os_string();
    name.push(format!(
        ".release-{:x}.lock",
        Sha256::digest(version.as_bytes())
    ));
    let guard = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(name)
        .map_err(|_| "无法取得本地发布锁。")?;
    guard.try_lock().map_err(|_| BUSY)?;
    Ok(guard)
}

fn pending(c: &Connection, g: &Group, v: &str) -> AppResult<Operation> {
    let op = read(c, &operation_key(v))?
        .filter(|op| op.status == "pending" && op.stage.is_some())
        .ok_or("当前没有待核对的提交。")?;
    if op.scope.group != g.id || op.scope.version != v {
        return Err(STALE.into());
    }
    // Before an intended SHA is journaled no branch update is possible.
    // Even if the workspace moved, an abandoned reservation can be closed.
    if op.expected.is_some() {
        op.scope.repository_matches(c, g, v)?;
    }
    Ok(op)
}

enum Claim {
    Commit(Box<(Group, Operation)>, File),
    Published(Box<ProjectVersion>),
    Invalid(String),
}
impl Versions<'_> {
    fn release_preview_key(&self, v: &str) -> String {
        format!("{}{}", preview_prefix(v), serde_json::json!(self.user))
    }
    pub async fn preview_git_release(&self, version: &str, mode: &str) -> Result<Preview, Error> {
        if !matches!(mode, "commit" | "panel") {
            return Err(Error::Invalid("请选择本地提交或仅记录发布。".into()));
        }
        let (group, scope) = self.change(Target::Version(version), None, |_, c, g| {
            ensure_clear(c, version)?;
            Ok((g.clone(), Scope::verified(c, g, version)?))
        })?;
        let (stage, message) = if mode == "commit" {
            scope
                .verify_ref(&group, self.path, self.user.is_some())
                .await
                .map_err(Error::Invalid)?;
            let s = git_local::inspect(&group, self.path, self.user.is_some())
                .await
                .map_err(Error::Invalid)?;
            if s.files.is_empty() {
                return Err(Error::Invalid("暂存区没有可提交的变更。".into()));
            }
            if s.head != scope.binding.sha
                || (scope.binding.kind == "branch" && s.branch != scope.binding.value)
            {
                return Err(Error::Invalid(
                    "当前分支或 HEAD 与关联的 Git 基线不一致。".into(),
                ));
            }
            let name = scope.name.trim();
            let message = format!("release: {name}");
            if name.is_empty() || message.len() > 4096 || scope.name.chars().any(char::is_control) {
                return Err(Error::Invalid("版本名称不能作为单行提交标题。".into()));
            }
            (Some(s), message)
        } else {
            (None, "仅在面板记录版本发布，不操作 Git。".into())
        };
        self.change(Target::Version(version), None, |_, c, g| {
            ensure_clear(c, version)?;
            if Scope::verified(c, g, version)? != scope {
                return Err(STALE.into());
            }
            let op = Operation {
                id: db::id(),
                actor: self.user.map(str::to_owned),
                scope,
                stage,
                message,
                expected: None,
                status: "preview".into(),
                reason: String::new(),
                acknowledged: None,
            };
            db::set_setting_str(
                c,
                &self.release_preview_key(version),
                &serde_json::to_string(&op).map_err(|e| e.to_string())?,
            )?;
            Ok(op.preview())
        })
    }

    fn finish_git(&self, c: &Connection, mut op: Operation) -> AppResult<ProjectVersion> {
        let released = super::finish_release(c, &op.scope.version, None)
            .map_err(|_| "无法保存发布记录，请刷新后核对。")?;
        if released.status != "released" || released.released_at.is_none() {
            return Err("未能写入发布记录，请刷新后核对。".into());
        }
        op.status = "released".into();
        op.reason = if op.stage.is_some() {
            "已提交到本地分支，未推送。"
        } else {
            "仅记录发布，未操作 Git。"
        }
        .into();
        op.persist(c, self.user)?;
        Ok(released)
    }

    // Consume the exact preview once and durably reserve the attempt before
    // any object creation. A concurrent replay cannot race the branch update.
    pub async fn confirm_git_release(
        &self,
        version: &str,
        preview_id: &str,
    ) -> Result<ProjectVersion, Error> {
        let claim = self.change(Target::Version(version), None, |_, c, g| {
            ensure_clear(c, version)?;
            let mut op = read(c, &self.release_preview_key(version))?
                .filter(|o| {
                    o.id == preview_id && o.status == "preview" && o.actor.as_deref() == self.user
                })
                .ok_or(STALE)?;
            c.execute(
                "DELETE FROM app_settings WHERE key=?1",
                [self.release_preview_key(version)],
            )
            .map_err(|e| e.to_string())?;
            match Scope::verified(c, g, version) {
                Err(reason) => return Ok(Claim::Invalid(reason)),
                Ok(now) if now != op.scope => return Ok(Claim::Invalid(STALE.into())),
                _ => {}
            }
            if op.stage.is_none() {
                return self.finish_git(c, op).map(Box::new).map(Claim::Published);
            }
            let guard = acquire(self.path, version)?;
            discard(c, version)?;
            op.status = "pending".into();
            op.reason = PENDING.into();
            op.persist(c, self.user)?;
            Ok(Claim::Commit(Box::new((g.clone(), op)), guard))
        })?;
        let (group, op, _guard) = match claim {
            Claim::Published(released) => return Ok(*released),
            Claim::Invalid(reason) => return Err(Error::Invalid(reason)),
            Claim::Commit(data, guard) => {
                let (g, op) = *data;
                (g, op, guard)
            }
        };
        let stage = op
            .stage
            .as_ref()
            .ok_or_else(|| Error::Invalid(STALE.into()))?;
        let web = self.user.is_some();
        if let Err(reason) = op.scope.verify_ref(&group, self.path, web).await {
            return self.release_failed(&op, &reason);
        }
        let commit = match git_local::prepare(&group, self.path, web, stage, &op.message).await {
            Ok(commit) => commit,
            Err(reason) => return self.release_failed(&op, &reason),
        };
        if let Err(reason) = op.scope.verify_ref(&group, self.path, web).await {
            return self.release_failed(&op, &reason);
        }
        let prepared = self.change(Target::Version(version), None, |_, c, g| {
            let mut pending = pending(c, g, version)?;
            if pending.id != op.id
                || pending.expected.is_some()
                || Scope::verified(c, g, version)? != op.scope
            {
                return Err(STALE.into());
            }
            pending.expected = Some(commit.clone());
            pending.persist(c, self.user)?;
            Ok(pending)
        })?;
        // Git has verified and locked the exact refs by the time it calls
        // this guard. Recheck the actor after the asynchronous object checks.
        let before_cas = || {
            self.change(Target::Version(version), None, |_, c, g| {
                let op = pending(c, g, version)?;
                if op.id != prepared.id
                    || op.expected != prepared.expected
                    || op.actor.as_deref() != self.user
                    || Scope::verified(c, g, version)? != prepared.scope
                {
                    return Err(STALE.into());
                }
                Ok(())
            })
            .map_err(|_| "发布授权或终验已变更，请重新核对。".to_string())
        };
        let reason = git_local::apply(&group, self.path, web, stage, &commit, before_cas)
            .await
            .err();
        self.reconcile(&group, &prepared, reason.as_deref(), false)
            .await
    }

    fn release_failed(&self, op: &Operation, reason: &str) -> Result<ProjectVersion, Error> {
        let v = &op.scope.version;
        self.change(Target::Version(v), None, |_, c, g| {
            let mut current = pending(c, g, v)?;
            if current.id != op.id || current.expected != op.expected {
                return Err(STALE.into());
            }
            current.status = "failed".into();
            current.reason = reason.into();
            current.persist(c, self.user)
        })?;
        Err(Error::Invalid(reason.into()))
    }

    // No writes to the repository on recovery. An unknown or divergent tip
    // keeps the operation pending rather than permitting another commit.
    async fn reconcile(
        &self,
        g: &Group,
        op: &Operation,
        failure: Option<&str>,
        manual: bool,
    ) -> Result<ProjectVersion, Error> {
        let (Some(stage), Some(_)) = (&op.stage, &op.expected) else {
            return self.release_failed(op, NO_WRITE);
        };
        let head = git_local::head(g, self.path, self.user.is_some(), stage)
            .await
            .ok();
        self.reconcile_head(op, head.as_deref(), failure, manual)
    }

    fn reconcile_head(
        &self,
        op: &Operation,
        head: Option<&str>,
        failure: Option<&str>,
        manual: bool,
    ) -> Result<ProjectVersion, Error> {
        let v = &op.scope.version;
        let expected = op
            .expected
            .as_deref()
            .ok_or_else(|| Error::Invalid(STALE.into()))?;
        let stage = op
            .stage
            .as_ref()
            .ok_or_else(|| Error::Invalid(STALE.into()))?;
        let result = self.change(Target::Version(v), None, |_, c, g| {
            let mut current = pending(c, g, v)?;
            if current.id != op.id || current.expected != op.expected {
                return Err(STALE.into());
            }
            let mut reason = if head == Some(expected) {
                match Scope::verified(c, g, v) {
                    Ok(latest) if latest == current.scope => {
                        return self.finish_git(c, current).map(Ok)
                    }
                    Ok(latest) => {
                        let acknowledge = (latest, self.user.map(str::to_owned));
                        if manual && current.acknowledged.as_ref() == Some(&acknowledge) {
                            current.scope = acknowledge.0;
                            return self.finish_git(c, current).map(Ok);
                        }
                        let note = format!(
                            concat!(
                                "终验报告已更换（原报告 {}，最新报告 {}）。",
                                "请核对新报告和本地提交，确认一致后再次点击“核对提交”，仅补记发布。"
                            ),
                            current.scope.report, acknowledge.0.report
                        );
                        current.acknowledged = Some(acknowledge);
                        note
                    }
                    Err(_) => {
                        current.acknowledged = None;
                        "终验已失效，请重新完成验收，再核对原分支。".into()
                    }
                }
            } else if head == Some(&stage.head) {
                current.status = "failed".into();
                failure.unwrap_or(NO_WRITE).to_owned()
            } else {
                current.acknowledged = None;
                if head.is_none() {
                    UNCERTAIN.into()
                } else {
                    "原分支已指向其他提交。请核对本地提交历史，面板未发布。".into()
                }
            };
            if current.status == "pending" {
                reason.push_str(&format!(
                    " 原分支 {}，预期提交 {}。",
                    stage.branch, expected
                ));
            }
            current.reason = reason.clone();
            current.persist(c, self.user)?;
            Ok(Err(reason))
        })?;
        result.map_err(Error::Invalid)
    }

    pub async fn recover_git_release(&self, version: &str) -> Result<ProjectVersion, Error> {
        let (group, op, _guard) = self.change(Target::Version(version), None, |_, c, g| {
            let op = pending(c, g, version)?;
            Ok((g.clone(), op, acquire(self.path, version)?))
        })?;
        self.reconcile(&group, &op, None, true).await
    }
}
