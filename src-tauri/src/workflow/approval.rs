//! Explicit approval is separate from reviewing, editing, and starting a plan.
//! Keep mutable phase and roadmap fields out of the approved Wave identities.
use super::{get_version, list_waves, ProjectVersion, Wave};
use crate::db::{self, AppResult};
use rusqlite::Connection;

fn key(version: &str) -> String {
    format!("version.approved.{version}")
}
fn reviewed_key(version: &str) -> String {
    format!("version.roadmap.reviewed.{version}")
}

pub(super) fn remember_review(conn: &Connection, v: &ProjectVersion) -> AppResult<()> {
    db::set_setting_str(conn, &reviewed_key(&v.id), &v.group_id)
}
pub(super) fn forget_review(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute("DELETE FROM app_settings WHERE key=?1", [reviewed_key(id)])
        .map_err(|e| e.to_string())?;
    Ok(())
}
pub(super) fn reviewed(conn: &Connection, v: &ProjectVersion) -> AppResult<bool> {
    Ok(db::get_setting_str(conn, &reviewed_key(&v.id))?.as_ref() == Some(&v.group_id))
}

fn identity(v: &ProjectVersion, waves: &[Wave]) -> AppResult<String> {
    let approved: Vec<_> = waves.iter().map(|w| (&w.id, w.idx, &w.title)).collect();
    serde_json::to_string(&(&v.group_id, &v.id, approved)).map_err(|e| e.to_string())
}

pub(super) fn record(conn: &Connection, v: &ProjectVersion, waves: &[Wave]) -> AppResult<()> {
    db::set_setting_str(conn, &key(&v.id), &identity(v, waves)?)?;
    forget_review(conn, &v.id)
}

pub(crate) fn approved(conn: &Connection, version_id: &str) -> AppResult<bool> {
    let v = get_version(conn, version_id)?;
    if v.released_at.is_some()
        || !matches!(
            v.status.as_str(),
            "ready" | "wave_running" | "awaiting_acceptance" | "awaiting_release"
        )
    {
        return Ok(false);
    }
    let waves = list_waves(conn, version_id)?;
    if waves.is_empty() || waves.iter().any(|wave| wave.group_id != v.group_id) {
        return Ok(false);
    }
    // Before the dedicated approval record, these statuses were only reached
    // after explicit confirmation. A planning version with Waves is insufficient.
    match db::get_setting_str(conn, &key(version_id))? {
        Some(stored) => Ok(stored == identity(&v, &waves)?),
        None => Ok(true),
    }
}

pub(super) fn require_execution(conn: &Connection, v: &ProjectVersion) -> AppResult<()> {
    if !matches!(v.status.as_str(), "ready" | "wave_running") || !approved(conn, &v.id)? {
        return Err("请先批准当前路线图，再开始执行。".into());
    }
    Ok(())
}

pub(super) fn require_planning(conn: &Connection, v: &ProjectVersion) -> AppResult<()> {
    if v.status != "planning"
        || db::get_setting_str(conn, &key(&v.id))?.is_some()
        || !list_waves(conn, &v.id)?.is_empty()
    {
        return Err("请先保存或取消本轮澄清。已有执行计划的版本不能重新规划。".into());
    }
    if super::ask::busy(conn, &v.id)? || super::ask::view(conn, &v.id)?.is_some() {
        return Err("请先处理当前澄清或初稿。".into());
    }
    Ok(())
}

// A member ID alone cannot detect a replacement followed by a switch back.
pub(crate) fn manager_changed(conn: &Connection, group: &str) -> AppResult<()> {
    db::set_setting_str(conn, &format!("version.manager.{group}"), &db::id())
}
pub(crate) fn generation(conn: &Connection, group: &str) -> AppResult<String> {
    Ok(db::get_setting_str(conn, &format!("version.manager.{group}"))?.unwrap_or_default())
}
