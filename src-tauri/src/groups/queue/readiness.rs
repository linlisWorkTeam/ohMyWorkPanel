//! Group-local scheduling. Keep paused Waves visible in snapshots, but skip
//! them consistently for FIFO, automatic priority and manual jumps.
use super::{load, AppResult, Connection, QueueItem};
use crate::groups::{collaboration, git_actions};
use std::collections::{HashMap, HashSet};

const RUNNABLE:&str="SELECT t.id,t.agent_member_id FROM task_runs t WHERE t.group_id=?1 AND t.status='queued' AND t.id IS NOT ?2
    AND NOT EXISTS (SELECT 1 FROM run_events e JOIN waves w
      ON w.id=CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.waveId') END
      WHERE e.run_id=t.id AND e.kind='wave_step' AND w.group_id=t.group_id AND w.play_state='paused')
    ORDER BY t.created_at,t.rowid";

pub(crate) fn next(c: &Connection, group: &str) -> AppResult<Option<(String, String)>> {
    if git_actions::blocked(c, group)? {
        return Ok(None);
    }
    let mut stmt = c.prepare(RUNNABLE).map_err(|e| e.to_string())?;
    let runnable = stmt
        .query_map(
            rusqlite::params![
                group,
                crate::goals::scheduler_adapter::intervention::deferred(c, group)?
            ],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .map_err(|e| e.to_string())?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    if runnable.is_empty() {
        return Ok(None);
    }

    let ids: HashSet<_> = runnable.iter().map(|(id, _)| id).collect();
    let state = load(c, group, false)?;
    let held = collaboration::holds(c, group)?;
    let active = state
        .waiting
        .iter()
        .filter(|item| ids.contains(&item.run_id));
    let mut selected = None;
    for item in active {
        if !item.priority {
            // A failed task is a user's decision, even for incoming requests.
            if !state.pending.is_empty() {
                return Ok(None);
            }
            // An incoming request or its review must remain runnable even when
            // both groups wait for each other. Never occupy an OS thread here.
            if held && !collaboration::isolated(c, &item.run_id)? {
                continue;
            }
        }
        selected = Some(item);
        break;
    }
    let first = selected.map(|item| (item.run_id.clone(), item.agent_member_id.clone()));
    if held
        || !state.pending.is_empty()
        || selected.is_some_and(|item| item.tier() < QueueItem::NORMAL)
    {
        return Ok(first);
    }

    // The visible queue omits legacy/background work. Keep its relative FIFO
    // position among ordinary items, ahead of any deferred low-priority work.
    let visible: HashMap<_, _> = state.waiting.iter().map(|i| (&i.run_id, i)).collect();
    for (id, agent) in runnable {
        match visible.get(&id) {
            None => return Ok(Some((id, agent))),
            Some(item) if item.tier() <= QueueItem::NORMAL => break,
            Some(_) => {}
        }
    }
    Ok(first)
}

// A long queue may push an active task and its reviewer out of the run
// window. Include all live tasks and the two visible history windows, and
// follow reviews back only along a chain of same-group parent links.
pub(crate) fn isolated_ids(c: &Connection, group: &str) -> AppResult<Vec<String>> {
    task_ids(c, group, ["collab_request", "collab_result"])
}

pub(super) fn task_ids(c: &Connection, group: &str, markers: [&str; 2]) -> AppResult<Vec<String>> {
    let mut stmt=c.prepare("WITH RECURSIVE
      recent AS (SELECT id FROM task_runs WHERE group_id=?1 ORDER BY created_at DESC,rowid DESC LIMIT ?2),
      visible AS (SELECT parent_run_id FROM messages WHERE group_id=?1 ORDER BY created_at DESC,rowid DESC LIMIT ?3),
      lineage(id,ancestor,parent) AS (
        SELECT id,id,parent_run_id FROM task_runs WHERE group_id=?1
            AND (status IN ('queued','running','awaiting_review') OR id IN recent OR id IN visible)
        UNION
        SELECT l.id,p.id,p.parent_run_id FROM lineage l JOIN task_runs p ON p.id=l.parent AND p.group_id=?1
           WHERE EXISTS(SELECT 1 FROM run_events WHERE run_id=l.ancestor
              AND kind IN ('review_request','review_decision','review_rework'))
      )
      SELECT DISTINCT id FROM lineage WHERE EXISTS(SELECT 1 FROM run_events WHERE run_id=lineage.ancestor
         AND kind IN (?4,?5)) ORDER BY id").map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map(
            rusqlite::params![
                group,
                crate::db::HOT_RUN_LIMIT,
                crate::db::HOT_MESSAGE_LIMIT,
                markers[0],
                markers[1]
            ],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())
}
