//! One host operation owns the same group slot as the model. A restart
//! may only reconcile a prepared write, never issue it again.
use super::*;
use crate::workflow::git_lock::GitLock;
use sha2::{Digest, Sha256};
use std::fs::OpenOptions;

pub(crate) struct Job {
    action: Operation,
    _guard: GitLock,
}

#[cfg(test)]
impl Job {
    pub(super) fn duplicate_handle(&self) -> std::fs::File {
        self._guard.duplicate_handle()
    }
}

fn guard(c: &Connection, group: &str) -> AppResult<Option<GitLock>> {
    let mut name = Path::new(c.path().ok_or(INVALID)?)
        .canonicalize()
        .map_err(|_| INVALID)?
        .into_os_string();
    name.push(format!(
        ".action-{:x}.lock",
        Sha256::digest(group.as_bytes())
    ));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(name)
        .map_err(|_| "无法获取项目 Git 操作锁。")?;
    match GitLock::acquire(file) {
        Ok(guard) => Ok(Some(guard)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(_) => Err("无法获取项目 Git 操作锁。".into()),
    }
}
fn groups(c: &Connection, status: &str) -> AppResult<Vec<String>> {
    let mut stmt=c.prepare(
       "SELECT DISTINCT t.group_id FROM run_events e JOIN task_runs t ON t.id=e.run_id
        JOIN app_settings s ON s.key='group.git.op.'||e.payload
        WHERE e.kind='git_request' AND CASE WHEN json_valid(s.value) THEN json_extract(s.value,'$.status') END=?1"
    ).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([status], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|e| e.to_string())
}
pub(crate) fn recover(c: &Connection) -> AppResult<()> {
    let mut candidates = groups(c, "running")?;
    candidates.extend(groups(c, "queued")?);
    candidates.sort();
    candidates.dedup();
    for group in candidates {
        let Some(_guard) = guard(c, &group)? else {
            continue;
        };
        for mut op in actions(c, &group, true)?.into_iter().filter(|o| {
            o.status == "running" || (o.status == "queued" && o.permit.is_some() && !o.checking)
        }) {
            if op.request.needs_approval() && op.prepared.is_some() && !op.attempted(c)? {
                op.await_approval(true)?;
            } else if matches!(op.request, Request::Push { .. }) && op.attempted(c)? {
                op.fail(false, approval::UNKNOWN);
            } else if op.prepared.is_some() && op.request.writes() {
                op.checking = true;
                op.status = "queued".into();
                op.reason = "重启后等待核对 Git 操作。".into();
            } else {
                op.fail(true, "Git 操作已中断，请决定是否重试。");
            }
            op.save(c, None)?;
        }
    }
    Ok(())
}
pub(crate) fn wakeups(c: &Connection, web: bool) -> AppResult<Vec<String>> {
    let mut ids = vec![];
    for group in groups(c, "queued")? {
        if !db::group_archived(c, &group)?
            && actions(c, &group, true)?
                .first()
                .is_some_and(|o| o.status == "queued" && o.grant.user.is_some() == web)
        {
            ids.push(group)
        }
    }
    Ok(ids)
}

#[cfg(test)]
pub(crate) fn claim(c: &mut Connection, group: &str, web: bool) -> AppResult<Option<Job>> {
    claim_with_refresh(c, group, web, &mut false)
}

pub(crate) fn claim_with_refresh(
    c: &mut Connection,
    group: &str,
    web: bool,
    changed: &mut bool,
) -> AppResult<Option<Job>> {
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if db::group_archived(&tx, group)? {
        return Ok(None);
    }
    let Some(mut action) = actions(&tx, group, true)?.into_iter().next() else {
        return Ok(None);
    };
    if action.status != "queued"
        || action.grant.user.is_some() != web
        || crate::release_drain::is_enabled(&tx)?
        || db::get_settings_from(&tx)?.max_concurrent_runs <= 0
        || queue::paused(&tx, group)?
    {
        return Ok(None);
    }
    let running: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task_runs WHERE group_id=?1 AND status='running')",
            [group],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if running {
        return Ok(None);
    }
    // A missing predecessor cannot authorize a follow-up. Leave an explicit
    // failure the manager can skip instead of stranding the entire group.
    if !authorization::valid(&tx, &action).unwrap_or(false) {
        let reason = if action.checking {
            "Git 授权已变更，无法自动核对上次写入，请人工核对。"
        } else {
            INVALID
        };
        action.fail(false, reason);
        action.save(&tx, None)?;
        let stored = load(&tx, &action.id)?;
        if stored.ticket != action.ticket || stored.status != "failed" {
            return Err(INVALID.into());
        }
        tx.commit().map_err(|e| e.to_string())?;
        *changed = true;
        return Ok(None);
    }
    let Some(guard) = guard(&tx, group)? else {
        return Ok(None);
    };
    action.status = "running".into();
    action.save(&tx, None)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(Some(Job {
        action,
        _guard: guard,
    }))
}

fn held(c: &Connection, op: &Operation) -> AppResult<()> {
    let current = load(c, &op.id)?;
    if current.status != "running"
        || current.ticket != op.ticket
        || current.grant != op.grant
        || current.request != op.request
        || current.permit != op.permit
        || current.prepared != op.prepared
        || current.checking != op.checking
    {
        return Err(INVALID.into());
    }
    Ok(())
}
fn authorize(c: &Connection, op: &Operation) -> AppResult<()> {
    held(c, op)?;
    if !authorization::valid(c, op)?
        || op
            .prepared
            .as_ref()
            .is_some_and(|p| p.request != op.request)
    {
        return Err(INVALID.into());
    }
    Ok(())
}
fn transaction<T>(
    path: &Path,
    op: &Operation,
    write: impl FnOnce(&Connection) -> AppResult<T>,
) -> AppResult<T> {
    let mut c = db::open_db(path)?;
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    held(&tx, op)?;
    let result = write(&tx)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

enum Outcome {
    Approval(Box<Prepared>),
    Success(String),
    Failed(bool, String),
}

async fn perform(path: &Path, op: &mut Operation) -> AppResult<Outcome> {
    let g = transaction(path, op, |c| {
        authorize(c, op)?;
        db::get_group(c, &op.grant.group)
    })?;
    let web = op.grant.user.is_some();
    if op.prepared.is_none() {
        let prepared = match agent::prepare(&g, path, web, &op.request).await {
            Ok(p) => p,
            Err(msg) => return Ok(Outcome::Failed(true, msg)),
        };
        if op.request.needs_approval() {
            return Ok(Outcome::Approval(Box::new(prepared)));
        }
        let mut next = op.clone();
        next.prepared = Some(prepared);
        transaction(path, op, |c| {
            authorize(c, op)?;
            next.save(c, None)
        })?;
        *op = next;
    }
    let p = op.prepared.as_ref().ok_or(INVALID)?;
    if p.request != op.request {
        return Err(INVALID.into());
    }
    let error = if op.checking {
        "上次 Git 操作中断，已确认尚未生效。".to_owned()
    } else {
        if op.request.needs_approval() && transaction(path, op, |c| op.require_approval(c)).is_err()
        {
            return Ok(Outcome::Failed(true, "本次批准已失效，请重新申请。".into()));
        }
        let result = agent::apply(&g, path, web, p, || {
            transaction(path, op, |c| {
                authorize(c, op)?;
                op.before_write(c)
            })
        })
        .await;
        if op.request.needs_approval() && !transaction(path, op, |c| op.attempted(c))? {
            return Ok(Outcome::Failed(
                true,
                "未通过执行前核验，请重新预览并批准。".into(),
            ));
        }
        match result {
            Ok(result) => return Ok(Outcome::Success(result)),
            Err(_) if matches!(op.request, Request::Push { .. }) => {
                return Ok(Outcome::Failed(false, approval::UNKNOWN.into()))
            }
            Err(reason) if !op.request.writes() => return Ok(Outcome::Failed(true, reason)),
            Err(reason) => reason,
        }
    };
    transaction(path, op, |c| authorize(c, op))?;
    Ok(match agent::reconcile(&g, path, web, p).await {
        Ok(Some(result)) => Outcome::Success(result),
        Ok(None) => Outcome::Failed(true, error),
        Err(_) => Outcome::Failed(
            false,
            "不能确定原分支写入结果，请人工核对。不可重试。".into(),
        ),
    })
}

pub(crate) async fn execute(path: &Path, mut job: Job) -> AppResult<()> {
    let op = &mut job.action;
    let outcome = perform(path, op)
        .await
        .unwrap_or_else(|_| Outcome::Failed(false, INVALID.into()));
    transaction(path, op, |c| {
        let mut done = op.clone();
        match outcome {
            Outcome::Approval(prepared) => {
                done.prepared = Some(*prepared);
                if !authorization::valid(c, op).unwrap_or(false)
                    || done.await_approval(false).is_err()
                {
                    done.fail(false, INVALID);
                }
            }
            Outcome::Success(result) if authorization::valid(c, op).unwrap_or(false) => {
                done.status = "completed".into();
                done.reason.clear();
                done.checking = false;
                authorization::followup(c, &mut done, &result)?;
            }
            Outcome::Success(_) => {
                done.fail(false, "操作完成后原授权已变更，未回送结果，请人工核对。")
            }
            Outcome::Failed(retry, reason) => done.fail(retry, &reason),
        }
        done.save(c, None)
    })
}
