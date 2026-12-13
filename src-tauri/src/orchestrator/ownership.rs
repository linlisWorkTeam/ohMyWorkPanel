//! The group stored on the entity is authoritative. Never infer ownership
//! from the shared directory, the caller's current group, or a cursor alone.
use super::*;
use crate::workflow::access::require_manager;

pub(super) const DENIED: &str = "无权管理此项目编排。";

pub(super) fn authorize(c: &Connection, group: &Group, user: Option<&str>) -> AppResult<()> {
    // Both entry points load the group inside the write transaction. Desktop
    // actions and old callbacks without a Web controller must also stay read-only.
    if group.archived {
        return Err(DENIED.into());
    }
    if let Some(user) = user {
        // A stale token must not remain a creator if its account has gone.
        let exists: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE id=?1)",
                [user],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !exists || require_manager(c, group, Some(user), None).is_err() {
            return Err(DENIED.into());
        }
    }
    Ok(())
}

// Legacy rows can contain foreign cursors despite having a local group_id.
// The same check guards Web list projection, mutation and automatic chaining.
pub(crate) fn belongs(c: &Connection, orch: &RoadmapOrchestration) -> AppResult<bool> {
    c.query_row(
        "SELECT EXISTS(
           SELECT 1 FROM roadmap_items r JOIN groups g ON g.id=r.group_id
           WHERE r.group_id=?1 AND r.id=?2
             AND (?3 IS NULL OR EXISTS(
               SELECT 1 FROM features f
               WHERE f.id=?3 AND f.group_id=r.group_id AND f.target_roadmap_item_id=r.id
                 AND (NULLIF(TRIM(f.assignee_member_id),'') IS NULL OR EXISTS(
                   SELECT 1 FROM members a WHERE a.id=f.assignee_member_id
                     AND a.group_id=g.id AND a.is_active=1 AND a.roster_hidden=0
                     AND (a.kind<>'user' OR a.auth_user_id IS NOT NULL)))))
             AND (?4 IS NULL OR EXISTS(
               SELECT 1 FROM feature_tasks WHERE id=?4 AND feature_id=?3))
             AND (?5 IS NULL OR EXISTS(
               SELECT 1 FROM task_runs t
               JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
               JOIN members s ON s.id=m.sender_member_id AND s.group_id=t.group_id
               JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
               WHERE t.id=?5 AND t.group_id=g.id AND t.depth=0 AND t.parent_run_id IS NULL
                 AND m.parent_run_id IS NULL AND m.status='completed' AND s.kind='user'
                 AND a.kind IN ('agent','chatbot') AND ?3 IS NOT NULL AND ?4 IS NOT NULL)))",
        params![
            orch.group_id,
            orch.roadmap_item_id,
            orch.cursor_feature_id,
            orch.cursor_task_id,
            orch.current_run_id
        ],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(super) fn require_bound(c: &Connection, orch: &RoadmapOrchestration) -> AppResult<()> {
    if !belongs(c, orch)? {
        return Err(DENIED.into());
    }
    Ok(())
}

// Existing installations predate controller receipts. Keep those local runs
// readable, but never infer Web permissions for a new or resumed execution.
pub(super) fn controller(c: &Connection, run: &str) -> AppResult<Option<String>> {
    let value: Option<String> = c
        .query_row(
            "SELECT payload FROM run_events WHERE run_id=?1 AND kind='roadmap_manager'
           ORDER BY seq DESC,rowid DESC LIMIT 1",
            [run],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    match value {
        None => Ok(None),
        Some(raw) => serde_json::from_str(&raw).map_err(|_| DENIED.into()),
    }
}

pub(super) fn record(c: &Connection, run: &str, user: Option<&str>) -> AppResult<()> {
    if controller(c, run)?.as_deref() != user {
        crate::db::insert_run_event(c, run, "roadmap_manager", &json!(user).to_string())?;
    }
    Ok(())
}
