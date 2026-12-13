//! Shared barrier for desktop exit and updates. Confirm a specific set of active attempts, then
//! atomically close admission and cancel those attempts before signalling.
use crate::{
    db::{self, AppResult},
    operations::release_drain as drain,
};
use rusqlite::Connection;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
type Workers = Mutex<HashMap<String, Arc<AtomicBool>>>;
#[cfg(test)]
mod tests;
type Attempt = (String, String, String, Option<String>, Option<i64>);
fn active(c: &Connection) -> AppResult<Vec<Attempt>> {
    let mut query=c.prepare("SELECT id,group_id,agent_member_id,output_message_id,started_at FROM task_runs WHERE status='running' ORDER BY id").map_err(|e|e.to_string())?;
    let rows = query
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

const CHANGED: &str = "执行状态已变化，已取消操作。请重新检查。";
const BUSY: &str = "正在处理其他退出或更新操作。";

pub(crate) fn stop_before_exit(
    c: &mut Connection,
    workers: &Workers,
    confirm: impl FnOnce(usize) -> bool,
    wait: impl Fn(),
    install: impl FnOnce() -> AppResult<()>,
    limit: Duration,
) -> AppResult<bool> {
    if drain::is_enabled(c)? {
        return Err(BUSY.into());
    }
    let snapshot = active(c)?;
    if !snapshot.is_empty() && !confirm(snapshot.len()) {
        return Ok(false);
    }

    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if drain::is_enabled(&tx)? || active(&tx)? != snapshot {
        return Err(CHANGED.into());
    }
    let signals = {
        let registered = workers.lock().map_err(|_| CHANGED)?;
        snapshot
            .iter()
            .map(|a| registered.get(&a.0).cloned().ok_or(CHANGED))
            .collect::<Result<Vec<_>, _>>()?
    };
    let status = drain::set_enabled(&tx, true)?;
    if !status.enabled || status.since.is_none() {
        return Err(BUSY.into());
    }
    for attempt in &snapshot {
        db::cancel_run_in_tx(&tx, &attempt.0)?.ok_or(CHANGED)?;
    }
    if !active(&tx)?.is_empty() {
        return Err(CHANGED.into());
    }
    tx.commit().map_err(|e| e.to_string())?;
    for token in signals {
        token.store(true, Ordering::SeqCst)
    }

    let outcome = (|| {
        let start = Instant::now();
        while !workers.lock().map_err(|_| CHANGED)?.is_empty() {
            if start.elapsed() >= limit {
                return Err("执行器尚未退出，已取消操作。".to_string());
            }
            wait();
        }
        let now = drain::status(c)?;
        if !now.enabled || now.since != status.since || now.running != 0 {
            return Err(CHANGED.into());
        }
        install()
    })();
    if let Err(error) = outcome {
        let tx = c
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let now = drain::status(&tx)?;
        if now.enabled && now.since == status.since {
            drain::set_enabled(&tx, false)?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        return Err(error);
    }
    Ok(true)
}
