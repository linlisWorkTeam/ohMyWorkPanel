use super::*;
use rusqlite::Connection;

pub(super) fn versions(c: &Connection, group: &str) -> AppResult<Vec<String>> {
    let mut stmt = c
        .prepare("SELECT id FROM project_versions WHERE group_id=?1 ORDER BY id")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([group], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| e.to_string())
}

pub(super) fn inspect(c: &Connection, group: &str, work: &mut Work) -> AppResult<()> {
    let mut stmt=c.prepare("SELECT g.id,json_array(g.status,g.started_at,g.auto_advance,
           (SELECT COUNT(*) FROM goal_rounds WHERE goal_id=g.id),s.value,f.value)
           FROM goals g LEFT JOIN app_settings s ON s.key='goal.state.'||g.id
           LEFT JOIN app_settings f ON f.key='goal.inflight.'||g.id
           WHERE g.group_id=?1 AND g.status IN ('active','awaiting_approval','awaiting_acceptance') ORDER BY g.id")
       .map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([group], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (id, revision) = row.map_err(|e| e.to_string())?;
        work.watch(format!("goal:{id}"), &revision)?;
        work.goals.push(id);
    }
    for v in versions(c, group)? {
        if !workflow::git_release::archive_safe(c, group, &v).unwrap_or(false) {
            work.blocked_reason = Some("Git 发布尚未完成，请等待结束或先核对原发布记录。".into());
            break;
        }
    }
    let mut stmt=c.prepare(
        "SELECT 'roadmap:'||id,current_run_id,json_array(status,current_run_id,updated_at)
             FROM roadmap_orchestrations WHERE group_id=?1 AND status='running'
         UNION ALL SELECT 'campaign:'||id,CASE status WHEN 'planning' THEN planner_run_id ELSE writer_run_id END,
                    json_array(status,planner_run_id,writer_run_id,revision,updated_at)
             FROM content_campaigns WHERE group_id=?1 AND status IN ('planning','writing')
         UNION ALL SELECT 'wave:'||w.id,CASE WHEN json_valid(s.value) THEN json_extract(s.value,'$.progress.runId') END,
                    json_array(w.status,w.play_state,w.updated_at,s.value)
             FROM waves w LEFT JOIN app_settings s ON s.key='version.wave.'||w.id
             WHERE w.group_id=?1 AND w.status NOT IN ('done','skipped') AND (w.play_state='playing' OR w.status='running')"
    ).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([group], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (key, run, revision) = row.map_err(|e| e.to_string())?;
        if !run.is_some_and(|id| work.contains(&id)) {
            work.waiting.push(key.clone());
        }
        work.watch(key, &revision)?;
    }
    Ok(())
}

pub(super) fn close(c: &Connection, group: &str, now: i64) -> AppResult<()> {
    for v in versions(c, group)? {
        workflow::git_release::expire_previews(c, &v)?;
        workflow::acceptance::retire_for_archive(c, group, &v, REASON)?;
    }
    for sql in [
        "UPDATE roadmap_orchestrations SET status='cancelled',error_message=?2,updated_at=?3 WHERE group_id=?1 AND status='running'",
        "UPDATE content_campaigns SET status='failed',error_message=?2,updated_at=?3 WHERE group_id=?1 AND status IN ('planning','writing')",
        "UPDATE waves SET status='paused',play_state='paused',summary=?2,updated_at=?3 WHERE group_id=?1 AND status NOT IN ('done','skipped') AND (play_state='playing' OR status='running')"
    ]{
        c.execute(sql,params![group,REASON,now]).map_err(|e|e.to_string())?;
    }
    c.execute(
        "DELETE FROM app_settings WHERE key='queue.order.'||?1",
        [group],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
