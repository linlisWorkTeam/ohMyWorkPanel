//! Executor retirement is serialized with queue claims. A running worker still
//! owns its output until completion, interruption or restart recovery.
use crate::db::{self, AppResult};
use rusqlite::{params, Connection, Transaction};

pub(crate) const RETIRING: &str = "该成员正在等待移除，不能接收新任务或修改设置。";
const FAILED: &str = "未能保存成员移除状态。";

fn key(member: &str) -> String {
    format!("member.retiring.{member}")
}

pub(crate) fn pending(c: &Connection, member: &str) -> AppResult<bool> {
    Ok(db::get_setting_str(c, &key(member))?.is_some())
}

pub(crate) fn writable(c: &Connection, member: &str) -> AppResult<()> {
    if pending(c, member)? {
        return Err(RETIRING.into());
    }
    Ok(())
}

pub(crate) fn unavailable(c: &Connection, group: &str, member: &str) -> AppResult<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM members m LEFT JOIN app_settings s ON s.key='member.retiring.'||m.id
                 WHERE m.group_id=?1 AND m.id=?2 AND m.kind IN ('agent','chatbot')
                 AND (m.is_active=0 OR m.roster_hidden=1 OR s.key IS NOT NULL))",
        params![group,member],|r|r.get(0)).map_err(|e|e.to_string())
}

/// Called after checking removal permissions, under the same write lock.
pub(crate) fn defer(
    tx: &Transaction<'_>,
    group: &str,
    member: &str,
    purge: bool,
) -> AppResult<bool> {
    super::queue::withdrawal::cancel_assigned(tx, group, member)?;
    let running: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task_runs
        WHERE group_id=?1 AND agent_member_id=?2 AND status='running')",
            params![group, member],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if running {
        let action = if purge { "purge" } else { "remove" };
        let k = key(member);
        db::set_setting_str(tx, &k, action)?;
        if db::get_setting_str(tx, &k)?.as_deref() != Some(action) {
            return Err(FAILED.into());
        }
    }
    Ok(running)
}

fn settle_ready(c: &Connection, group: Option<&str>) -> AppResult<()> {
    // Drive from the small key range, even when no retirements exist.
    // A primary-key lookup on members keeps normal claims independent of
    // the number of users and of unrelated project histories.
    let mut stmt = c.prepare_cached(
        "SELECT m.id,m.group_id,s.value FROM app_settings s CROSS JOIN members m
         WHERE s.key GLOB 'member.retiring.*' AND m.id=substr(s.key,length('member.retiring.')+1)
           AND (?1 IS NULL OR m.group_id=?1) AND m.kind IN ('agent','chatbot')
           AND NOT EXISTS(SELECT 1 FROM task_runs t WHERE t.group_id=m.group_id AND t.agent_member_id=m.id
                          AND t.status='running')"
    ).map_err(|e|e.to_string())?;
    let ready = stmt
        .query_map([group], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|e| e.to_string())?;
    for (member, owner, action) in ready {
        let hide = match action.as_str() {
            "remove" => false,
            "purge" => true,
            _ => return Err(FAILED.into()),
        };
        // A previously running member always has history, including failed tasks.
        super::conversation::session::forget_member(c, &owner, &member)?;
        let updated = c
            .execute(
                "UPDATE members SET is_active=0,roster_hidden=MAX(roster_hidden,?3)
             WHERE id=?1 AND group_id=?2 AND NOT EXISTS(SELECT 1 FROM groups
                 WHERE id=?2 AND (owner_member_id=?1 OR admin_member_id=?1))",
                params![member, owner, hide],
            )
            .map_err(|e| e.to_string())?;
        let removed = c
            .execute(
                "DELETE FROM app_settings WHERE key=?1 AND value=?2",
                params![key(&member), action],
            )
            .map_err(|e| e.to_string())?;
        let settled: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM members WHERE id=?1 AND group_id=?2
            AND is_active=0 AND (?3=0 OR roster_hidden=1))",
                params![member, owner, hide],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if updated != 1 || removed != 1 || !settled || pending(c, &member)? {
            return Err(FAILED.into());
        }
    }
    Ok(())
}

pub(crate) fn settle(c: &Connection, group: &str) -> AppResult<()> {
    settle_ready(c, Some(group))
}
pub(crate) fn recover(c: &Connection) -> AppResult<()> {
    settle_ready(c, None)
}
