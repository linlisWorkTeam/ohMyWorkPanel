//! Approval and follow-up both schedule work outside task_runs.
use super::*;
use crate::groups::archive_work::Work;

const BUSY: &str = "Git 操作尚未完成，请先等待执行结束或核对操作结果。";

fn final_status(c: &Connection, op: &Operation) -> AppResult<Option<&'static str>> {
    // A queued recovery only verifies a previous attempt. An old archived
    // group cannot claim it. It may be abandoned with explicit confirmation,
    // but a worker that already owns a running operation must finish first.
    Ok(match (op.status.as_str(), op.checking) {
        (approval::WAITING, false) => Some("rejected"),
        ("queued" | "failed", false) => Some("skipped"),
        ("queued", true) if db::group_archived(c, &op.grant.group)? => Some("skipped"),
        _ => None,
    })
}

pub(in crate::groups) fn inspect(c: &Connection, group: &str, work: &mut Work) -> AppResult<()> {
    // Read all operations: a malformed status must not bypass the active
    // query's JSON filter and accidentally authorize a conflicting write.
    let Ok(ops) = actions(c, group, false) else {
        work.blocked_reason = Some(BUSY.into());
        return Ok(());
    };
    for op in ops.into_iter().filter(|op| !op.ended()) {
        if final_status(c, &op)?.is_none() {
            work.blocked_reason = Some(BUSY.into());
        }
        let key = format!("git:{}", op.id);
        work.watch(key.clone(), &op)?;
        work.waiting.push(key);
    }
    Ok(())
}

pub(in crate::groups) fn close(c: &Connection, group: &str) -> AppResult<()> {
    for mut op in actions(c, group, true)? {
        op.status = final_status(c, &op)?.ok_or(BUSY)?.into();
        op.permit = None;
        op.ticket = db::id();
        op.retry = false;
        if op.checking {
            op.reason = "已停止等待上次 Git 操作，执行结果需人工核对。".into();
            op.checking = false;
        } else if op.reason != approval::UNKNOWN {
            op.reason = "群归档操作已终止本次 Git 请求。".into();
        }
        op.save(c, None)?;
    }
    Ok(())
}
