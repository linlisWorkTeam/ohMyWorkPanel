//! End the request without claiming or cancelling a different group's work.
use super::*;
use crate::groups::archive_work::Work;

fn pending(record: &Record, work: &Work) -> bool {
    matches!(
        record.status.as_str(),
        "pending" | "forwarded" | "retrying" | "manual"
    ) || (record.status == "accepted"
        && record
            .followup
            .as_deref()
            .is_some_and(|id| work.contains(id)))
}

pub(in crate::groups) fn inspect(c: &Connection, group: &str, work: &mut Work) -> AppResult<()> {
    for r in projection::entries(c, group)? {
        if !pending(&r, work) {
            continue;
        }
        let key = format!("collab:{}", r.id);
        if !work.contains(&r.target_run)
            && !r.followup.as_deref().is_some_and(|id| work.contains(id))
        {
            work.waiting.push(key.clone());
        }
        work.watch(key, &r)?;
    }
    Ok(())
}

pub(in crate::groups) fn close(c: &Connection, group: &str, work: &Work) -> AppResult<()> {
    for mut r in projection::entries(c, group)? {
        if !pending(&r, work) {
            continue;
        }
        r.status = "unavailable".into();
        r.summary = None;
        r.timing.next_retry_at = None;
        r.timing.decision_id = None;
        r.settle(c, group)?;
    }
    Ok(())
}
