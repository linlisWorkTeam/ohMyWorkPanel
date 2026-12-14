//! Acceptance is a human decision on a specific immutable delivery report.
use super::{report::VersionReport, ProjectVersion};
use crate::{db::AppResult, models::Group};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Acceptance {
    pub version_id: String,
    pub report_id: String,
    pub status: String,
    pub admin_member_id: String,
    pub run_id: Option<String>,
    pub reason: String,
    pub issues: Vec<String>,
    pub risks: Vec<String>,
    pub decided_by: Option<String>,
    pub report: VersionReport,
}

use super::{access, approval, precheck, report, versions};
use crate::{
    db,
    groups::{admin::manager_identity, version_binding},
};
use rusqlite::{params, OptionalExtension};

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::approve_fixture;

const STALE: &str = "交付内容、管理员或验收记录已变更，请重新预验收。";

#[derive(Serialize, Deserialize)]
struct Snapshot {
    group: String,
    sender: String,
    generation: String,
    verdict_digest: Option<String>,
    result: Acceptance,
}
fn key(version: &str) -> String {
    format!("version.acceptance.{version}")
}
fn archive(id: &str) -> String {
    format!("version.report.{id}")
}

fn load(c: &Connection, v: &ProjectVersion) -> AppResult<Option<Snapshot>> {
    let Some(id) = db::get_setting_str(c, &key(&v.id))? else {
        return Ok(None);
    };
    let raw = db::get_setting_str(c, &archive(&id))?.ok_or(STALE)?;
    let entry: Snapshot = serde_json::from_str(&raw).map_err(|_| STALE)?;
    if entry.group != v.group_id || entry.result.version_id != v.id || entry.result.report_id != id
    {
        return Err(STALE.into());
    }
    Ok(Some(entry))
}
fn store(c: &Connection, snapshot: &Snapshot) -> AppResult<()> {
    let data = serde_json::to_string(snapshot).map_err(|e| e.to_string())?;
    let r = &snapshot.result;
    db::set_setting_str(c, &archive(&r.report_id), &data)?;
    db::set_setting_str(c, &key(&r.version_id), &r.report_id)
}
/// Restoring a legacy archive cannot use the normal live-project approval
/// path. Only retire a cancelled precheck attached to this exact report.
pub(crate) fn retire_for_archive(
    c: &Connection,
    group: &str,
    version: &str,
    reason: &str,
) -> AppResult<()> {
    if db::get_setting_str(c, &key(version))?.is_none() {
        return Ok(());
    }
    let v = super::get_version(c, version)?;
    if v.group_id != group || v.released_at.is_some() || v.status != "awaiting_acceptance" {
        return Ok(());
    }
    let Some(mut entry) = load(c, &v)? else {
        return Ok(());
    };
    if entry.result.status=="checking" && c.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_runs WHERE id=?1 AND group_id=?2 AND status='cancelled')",
        params![entry.result.run_id,group],|r|r.get::<_,bool>(0)).map_err(|e|e.to_string())? {
        entry.result.status="blocked".into();
        entry.result.reason=reason.into();
        store(c,&entry)?;
    }
    Ok(())
}

fn finished(c: &Connection, v: &ProjectVersion) -> AppResult<()> {
    if !matches!(
        v.status.as_str(),
        "awaiting_acceptance" | "awaiting_release"
    ) || super::list_waves(c, &v.id)?
        .iter()
        .any(|w| w.group_id != v.group_id || !matches!(w.status.as_str(), "done" | "skipped"))
        || (super::wave::started(c, &v.id)? && !approval::approved(c, &v.id)?)
    {
        return Err("请先完成当前版本所有 Wave 的验收。".into());
    }
    Ok(())
}
fn fresh(c: &Connection, v: &ProjectVersion, s: &Snapshot) -> AppResult<bool> {
    if v.released_at.is_some() || v.status == "released" || finished(c, v).is_err() {
        return Ok(false);
    }
    let g = db::get_group(c, &v.group_id)?;
    let a = &s.result;
    if matches!(a.status.as_str(), "pending" | "approved" | "rejected")
        && (s.verdict_digest.is_none() || verdict_digest(c, s)? != s.verdict_digest)
    {
        return Ok(false);
    }
    Ok(manager_identity(c, &g.id, &a.admin_member_id)?
        && s.generation == approval::generation(c, &g.id)?
        && access::require_step_owner(c, &g, &s.sender).is_ok()
        && report::build(c, v)?.fingerprint == a.report.fingerprint)
}

// User approval survives later changes of administrator. Reusing a release
// for a successor still requires the exact, completed precheck it approved.
pub(super) fn released_for_transfer(
    c: &Connection,
    v: &ProjectVersion,
) -> AppResult<Option<Acceptance>> {
    if v.status != "released" || v.released_at.is_none() {
        return Ok(None);
    }
    let Some(s) = load(c, v)? else {
        return Ok(None);
    };
    if s.result.status != "approved"
        || s.result.decided_by.is_none()
        || s.verdict_digest.is_none()
        || verdict_digest(c, &s)? != s.verdict_digest
    {
        return Ok(None);
    }
    Ok(Some(s.result))
}

pub(crate) fn board(c: &Connection, versions: &[ProjectVersion]) -> AppResult<Vec<Acceptance>> {
    let mut result = Vec::new();
    for v in versions {
        let Some(mut s) = load(c, v)? else { continue };
        // The archive displays the recorded decision and reason. A viewer
        // cannot act on it. After restore the normal checks apply again.
        if v.status != "released"
            && v.released_at.is_none()
            && !db::group_archived(c, &v.group_id)?
            && !fresh(c, v, &s)?
        {
            s.result.status = "stale".into();
            s.result.reason = STALE.into();
        }
        result.push(s.result);
    }
    Ok(result)
}

// Exclude a partially created precheck if the current manager can no longer
// receive a job. The report itself remains available for manual recovery.
fn begin(c: &Connection, g: &Group, v: &ProjectVersion, sender: &str) -> AppResult<Acceptance> {
    finished(c, v)?;
    access::require_step_owner(c, g, sender)?;
    let admin = access::administrator(c, g)?;
    c.execute(
        "UPDATE project_versions SET status='awaiting_acceptance',updated_at=?1 WHERE id=?2",
        params![db::now(), v.id],
    )
    .map_err(|e| e.to_string())?;
    let mut result = Acceptance {
        version_id: v.id.clone(),
        report_id: db::id(),
        status: "checking".into(),
        admin_member_id: admin.to_owned(),
        run_id: None,
        reason: String::new(),
        issues: vec![],
        risks: vec![],
        decided_by: None,
        report: report::build(c, v)?,
    };
    c.execute_batch("SAVEPOINT version_precheck")
        .map_err(|e| e.to_string())?;
    match precheck::start(c, g, sender, &v.id, &result.report_id) {
        Ok(id) => result.run_id = Some(id),
        Err(reason) => {
            c.execute_batch("ROLLBACK TO version_precheck")
                .map_err(|e| e.to_string())?;
            result.status = "blocked".into();
            result.reason = reason;
        }
    }
    c.execute_batch("RELEASE version_precheck")
        .map_err(|e| e.to_string())?;
    let snapshot = Snapshot {
        group: g.id.clone(),
        sender: sender.into(),
        generation: approval::generation(c, &g.id)?,
        verdict_digest: None,
        result,
    };
    store(c, &snapshot)?;
    Ok(snapshot.result)
}

pub(super) fn automatic(c: &Connection, g: &Group, version: &str, sender: &str) -> AppResult<()> {
    let v = versions::require_current(c, version)?;
    if v.group_id != g.id || v.status != "awaiting_acceptance" || load(c, &v)?.is_some() {
        return Err(STALE.into());
    }
    begin(c, g, &v, sender)?;
    Ok(())
}

// Re-read the binding rather than trusting the caller's task or report ID.
fn candidate(c: &Connection, id: &str) -> AppResult<Option<Snapshot>> {
    let link:Option<(String,String,String,String,String)>=c.query_row(
        "SELECT v.id,t.group_id,t.agent_member_id,m.sender_member_id,CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.reportId') END
         FROM task_runs t JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
         JOIN run_events e ON e.run_id=t.id AND e.kind='version_precheck'
         JOIN run_events b ON b.run_id=t.id AND b.kind='version_binding'
           AND NOT EXISTS(SELECT 1 FROM run_events other WHERE other.run_id=b.run_id
             AND other.kind=b.kind AND other.rowid<>b.rowid)
         JOIN project_versions v ON v.group_id=t.group_id
           AND v.id=CASE WHEN json_valid(b.payload) THEN json_extract(b.payload,'$.versionId') END
           AND v.id=CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.versionId') END
         WHERE t.id=?1 AND t.parent_run_id IS NULL AND m.parent_run_id IS NULL
           AND t.depth=0 AND m.status='completed' AND v.status='awaiting_acceptance'",
        [id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))
    ).optional().map_err(|e|e.to_string())?;
    let Some((version, group, admin, sender, report)) = link else {
        return Ok(None);
    };
    let Ok(v) = versions::require_current(c, &version) else {
        return Ok(None);
    };
    let Some(entry) = load(c, &v)? else {
        return Ok(None);
    };
    let r = &entry.result;
    Ok((r.status == "checking"
        && r.report_id == report
        && r.run_id.as_deref() == Some(id)
        && r.admin_member_id == admin
        && entry.group == group
        && entry.sender == sender
        && fresh(c, &v, &entry)?)
    .then_some(entry))
}

pub(crate) fn active(c: &Connection, id: &str) -> AppResult<Option<Acceptance>> {
    Ok(candidate(c, id)?.map(|entry| entry.result))
}
pub(crate) fn transfer(c: &Connection, old: &str, new: &str) -> AppResult<()> {
    let mut entry = candidate(c, old)?.ok_or(STALE)?;
    entry.result.run_id = Some(new.into());
    store(c, &entry)?;
    if candidate(c, new)?.is_none() {
        return Err(STALE.into());
    }
    Ok(())
}

// The report deliberately excludes its own verification. Protect the
// manager's exact reviewed answer separately, including its originating run.
fn verdict_digest(c: &Connection, s: &Snapshot) -> AppResult<Option<String>> {
    use sha2::{Digest, Sha256};
    let a = &s.result;
    let content:Option<(String,String)>=c.query_row(
         "SELECT m.id,m.content FROM task_runs t JOIN messages m
            ON m.id=t.output_message_id AND m.parent_run_id=t.id AND m.sender_member_id=t.agent_member_id AND m.group_id=t.group_id
          JOIN run_events e ON e.run_id=t.id AND e.kind='version_precheck'
          JOIN run_events b ON b.run_id=t.id AND b.kind='version_binding'
            AND NOT EXISTS(SELECT 1 FROM run_events other WHERE other.run_id=b.run_id
              AND other.kind=b.kind AND other.rowid<>b.rowid)
          WHERE t.id=?1 AND t.group_id=?2 AND t.agent_member_id=?3 AND m.status='completed'
          AND t.status='completed' AND (t.review_status IS NULL OR t.review_status='approved')
          AND CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.versionId')=?4 AND json_extract(e.payload,'$.reportId')=?5 END
          AND CASE WHEN json_valid(b.payload) THEN json_extract(b.payload,'$.versionId')=?4 END
          AND NOT EXISTS(SELECT 1 FROM run_events x WHERE x.run_id=t.id AND x.kind='queue_terminated')",
        params![a.run_id,s.group,a.admin_member_id,a.version_id,a.report_id],
        |r|Ok((r.get(0)?,r.get(1)?))
    ).optional().map_err(|e|e.to_string())?;
    content
        .map(|pair| {
            let raw = serde_json::to_vec(&(&a.run_id, pair)).map_err(|e| e.to_string())?;
            Ok(format!("{:x}", Sha256::digest(raw)))
        })
        .transpose()
}

pub(crate) fn finish(
    c: &Connection,
    id: &str,
    pass: bool,
    reason: &str,
    issues: Vec<String>,
    risks: Vec<String>,
) -> AppResult<()> {
    let Some(mut entry) = candidate(c, id)? else {
        return Ok(());
    };
    if pass {
        let Some(digest) = verdict_digest(c, &entry)? else {
            return Ok(());
        };
        entry.verdict_digest = Some(digest);
    }
    let result = &mut entry.result;
    result.status = if pass { "pending" } else { "blocked" }.into();
    result.reason = reason.into();
    result.issues = issues;
    result.risks = risks;
    store(c, &entry)
}

pub(crate) fn decide(
    c: &Connection,
    group: &Group,
    v: &ProjectVersion,
    sender: &str,
    action: &str,
    report_id: Option<&str>,
    reason: Option<&str>,
) -> AppResult<Acceptance> {
    let v = versions::require_current(c, &v.id)?;
    let g = db::get_group(c, &v.group_id)?;
    if g.id != group.id {
        return Err(STALE.into());
    }
    access::require_step_owner(c, &g, sender)?;
    finished(c, &v)?;
    let current = load(c, &v)?;
    if current.as_ref().map(|s| s.result.report_id.as_str()) != report_id {
        return Err(STALE.into());
    }
    if action == "recheck" {
        if let Some(s) = &current {
            if !matches!(s.result.status.as_str(), "blocked" | "rejected") && fresh(c, &v, s)? {
                return Err("已有有效的验收报告，不能重复发起预验收。".into());
            }
        }
        return begin(c, &g, &v, sender);
    }
    let mut entry = current.ok_or(STALE)?;
    if v.status != "awaiting_acceptance"
        || entry.result.status != "pending"
        || !fresh(c, &v, &entry)?
    {
        return Err(STALE.into());
    }
    version_binding::ensure_settled(c, &v.id)?;
    match action {
        "approve" => {
            entry.result.status = "approved".into();
            c.execute(
                "UPDATE project_versions SET status='awaiting_release',updated_at=?1 WHERE id=?2",
                params![db::now(), v.id],
            )
            .map_err(|e| e.to_string())?;
        }
        "reject" => {
            let reason = reason.unwrap_or("").trim();
            if reason.is_empty() || reason.chars().count() > 2000 {
                return Err("请填写 1 到 2000 字的驳回理由。".into());
            }
            entry.result.status = "rejected".into();
            entry.result.reason = reason.into();
        }
        _ => return Err("未知的验收操作。".into()),
    }
    entry.result.decided_by = Some(sender.to_owned());
    store(c, &entry)?;
    Ok(entry.result)
}

pub(super) fn require_approved(c: &Connection, v: &ProjectVersion) -> AppResult<Acceptance> {
    finished(c, v)?;
    let entry = load(c, v)?.ok_or("请先由管理员预验收并通过用户终验。")?;
    if v.status != "awaiting_release"
        || entry.result.status != "approved"
        || entry.result.decided_by.is_none()
        || !fresh(c, v, &entry)?
    {
        return Err(STALE.into());
    }
    version_binding::ensure_settled(c, &v.id)?;
    Ok(entry.result)
}
