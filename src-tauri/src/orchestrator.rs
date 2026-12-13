//! Roadmap item orchestration: serial checklist dispatch via chat @mentions.

use crate::db::{
    create_task_run, get_feature_tasks, get_features, get_group, get_members, id, now, open_db,
    AppResult,
};
use crate::models::{Feature, FeatureTask, Group, Member, RoadmapOrchestration};
use crate::scheduler::{self, SchedulerState};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use tokio::sync::broadcast;

pub fn resolve_assignee(
    feature: &Feature,
    admin_member_id: Option<&str>,
) -> Result<String, String> {
    if let Some(aid) = feature
        .assignee_member_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(aid.to_string());
    }
    if let Some(admin) = admin_member_id.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(admin.to_string());
    }
    Err(format!(
        "功能「{}」未指定 Agent，且群未设置管理员。",
        feature.title
    ))
}

/// Next undone checklist under roadmap-linked features (features then tasks by sort_order).
pub fn next_checklist<'a>(
    features: &'a [Feature],
    tasks: &'a [FeatureTask],
) -> Option<(&'a Feature, &'a FeatureTask)> {
    let mut feats: Vec<&Feature> = features.iter().collect();
    feats.sort_by_key(|f| (f.sort_order, f.created_at));
    for feature in feats {
        let mut mine: Vec<&FeatureTask> = tasks
            .iter()
            .filter(|t| t.feature_id == feature.id && !t.done)
            .collect();
        mine.sort_by_key(|t| (t.sort_order, t.created_at));
        if let Some(task) = mine.first() {
            return Some((feature, task));
        }
    }
    None
}

pub fn ensure_orchestrations_table(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS roadmap_orchestrations (
          id TEXT PRIMARY KEY,
          group_id TEXT NOT NULL,
          roadmap_item_id TEXT NOT NULL,
          status TEXT NOT NULL,
          cursor_feature_id TEXT,
          cursor_task_id TEXT,
          current_run_id TEXT,
          error_message TEXT,
          created_at INTEGER NOT NULL,
          updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_orch_group ON roadmap_orchestrations(group_id, updated_at);
        CREATE INDEX IF NOT EXISTS idx_orch_item_status ON roadmap_orchestrations(roadmap_item_id, status);
        "#,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn orch_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RoadmapOrchestration> {
    Ok(RoadmapOrchestration {
        id: row.get(0)?,
        group_id: row.get(1)?,
        roadmap_item_id: row.get(2)?,
        status: row.get(3)?,
        cursor_feature_id: row.get(4)?,
        cursor_task_id: row.get(5)?,
        current_run_id: row.get(6)?,
        error_message: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

const ORCH_SELECT: &str = "SELECT id,group_id,roadmap_item_id,status,cursor_feature_id,cursor_task_id,current_run_id,error_message,created_at,updated_at FROM roadmap_orchestrations";

pub fn get_orchestration(conn: &Connection, id: &str) -> AppResult<RoadmapOrchestration> {
    conn.query_row(
        &format!("{ORCH_SELECT} WHERE id=?1"),
        params![id],
        orch_from_row,
    )
    .map_err(|e| format!("编排不存在：{e}"))
}

pub fn list_orchestrations(
    conn: &Connection,
    group_id: &str,
) -> AppResult<Vec<RoadmapOrchestration>> {
    let mut stmt = conn
        .prepare(&format!(
            "{ORCH_SELECT} WHERE group_id=?1 ORDER BY updated_at DESC LIMIT 50"
        ))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![group_id], orch_from_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

mod ownership;
pub(crate) use ownership::belongs;
use ownership::{authorize, require_bound, DENIED};

fn active_orch_for_item(
    conn: &Connection,
    roadmap_item_id: &str,
) -> AppResult<Option<RoadmapOrchestration>> {
    conn.query_row(
        &format!("{ORCH_SELECT} WHERE roadmap_item_id=?1 AND status IN ('running','paused','failed') ORDER BY updated_at DESC LIMIT 1"),
        params![roadmap_item_id],
        orch_from_row,
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn emit_orch(tx: &broadcast::Sender<String>, orch: &RoadmapOrchestration) {
    let payload = json!({
        "kind": "orchestration_status",
        "groupId": orch.group_id,
        "group_id": orch.group_id,
        "orchestrationId": orch.id,
        "roadmapItemId": orch.roadmap_item_id,
        "status": orch.status,
        "cursorFeatureId": orch.cursor_feature_id,
        "cursorTaskId": orch.cursor_task_id,
        "currentRunId": orch.current_run_id,
        "error": orch.error_message,
    });
    let _ = tx.send(payload.to_string());
}

fn load_bound_work(
    conn: &Connection,
    group_id: &str,
    roadmap_item_id: &str,
) -> AppResult<(Vec<Feature>, Vec<FeatureTask>)> {
    let features: Vec<Feature> = get_features(conn, group_id)?
        .into_iter()
        .filter(|f| f.target_roadmap_item_id.as_deref() == Some(roadmap_item_id))
        .collect();
    if features.is_empty() {
        return Err("请先在看板把功能关联到该路线图项。".into());
    }
    let mut tasks = Vec::new();
    for f in &features {
        tasks.extend(get_feature_tasks(conn, &f.id)?);
    }
    if tasks.is_empty() {
        return Err("关联功能下还没有 checklist 子任务。".into());
    }
    Ok((features, tasks))
}

fn build_prompt(
    roadmap_title: &str,
    feature: &Feature,
    task: &FeatureTask,
    agent: &Member,
) -> String {
    format!(
        "@{agent} 【路线图闭环】{roadmap} / {feature} / {task}\n\
         请完成该 checklist 任务。工作区与群公告规则照常遵守。\n\
         完成后在最终回复中明确说明已完成（建议包含 TASK_DONE）。",
        agent = agent.display_name,
        roadmap = roadmap_title,
        feature = feature.title,
        task = task.title,
    )
}

fn write_one(result: rusqlite::Result<usize>) -> AppResult<()> {
    match result {
        Ok(1) => Ok(()),
        Ok(_) => Err("编排数据已变更，请刷新。".into()),
        Err(e) => Err(e.to_string()),
    }
}

fn save(c: &Connection, orch: &mut RoadmapOrchestration) -> AppResult<()> {
    orch.updated_at = now();
    write_one(c.execute(
        "UPDATE roadmap_orchestrations
         SET status=?1,cursor_feature_id=?2,cursor_task_id=?3,current_run_id=?4,
             error_message=?5,updated_at=?6
         WHERE id=?7 AND group_id=?8 AND roadmap_item_id=?9",
        params![
            orch.status,
            orch.cursor_feature_id,
            orch.cursor_task_id,
            orch.current_run_id,
            orch.error_message,
            orch.updated_at,
            orch.id,
            orch.group_id,
            orch.roadmap_item_id
        ],
    ))
}

fn dispatch_next(
    c: &Connection,
    group: &Group,
    orch: &mut RoadmapOrchestration,
    user: Option<&str>,
) -> AppResult<bool> {
    let (features, tasks) = load_bound_work(c, &group.id, &orch.roadmap_item_id)?;
    let Some((feature, task)) = next_checklist(&features, &tasks) else {
        return Ok(false);
    };
    let agent_id = resolve_assignee(feature, group.admin_member_id.as_deref())?;
    let members = get_members(c, &group.id)?;
    if !members
        .iter()
        .any(|m| m.id == group.owner_member_id && m.is_active && m.kind == "user")
    {
        return Err(DENIED.into());
    }
    let agent = members
        .iter()
        .find(|m| m.id == agent_id && m.is_active && matches!(m.kind.as_str(), "agent" | "chatbot"))
        .ok_or_else(|| DENIED.to_string())?;
    let title: String = c
        .query_row(
            "SELECT title FROM roadmap_items WHERE id=?1 AND group_id=?2",
            params![orch.roadmap_item_id, group.id],
            |r| r.get(0),
        )
        .map_err(|_| DENIED.to_string())?;
    let message = id();
    write_one(c.execute(
        "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
           VALUES(?1,?2,?3,NULL,?4,'completed',?5)",
        params![
            message,
            group.id,
            group.owner_member_id,
            build_prompt(&title, feature, task, agent),
            now()
        ],
    ))?;
    write_one(c.execute(
        "INSERT INTO mentions(message_id,member_id) VALUES(?1,?2)",
        params![message, agent.id],
    ))?;
    let run = create_task_run(c, &group.id, &message, &agent.id, None, 0)?;
    ownership::record(c, &run, user)?;
    orch.cursor_feature_id = Some(feature.id.clone());
    orch.cursor_task_id = Some(task.id.clone());
    orch.current_run_id = Some(run);
    orch.status = "running".into();
    orch.error_message = None;
    Ok(true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Start,
    Pause,
    Resume,
    Cancel,
}

fn start_or_resume(c: &Connection, group: &Group, item: &str) -> AppResult<RoadmapOrchestration> {
    let done: bool = c
        .query_row(
            "SELECT status='done' FROM roadmap_items WHERE id=?1 AND group_id=?2",
            params![item, group.id],
            |r| r.get(0),
        )
        .map_err(|_| DENIED.to_string())?;
    if done {
        return Err("该路线图项已完成。".into());
    }
    if let Some(existing) = active_orch_for_item(c, item)? {
        if existing.group_id != group.id {
            return Err(DENIED.into());
        }
        require_bound(c, &existing)?;
        if existing.status == "running" {
            return Err("该路线图项已有进行中的编排。".into());
        }
        return Ok(existing);
    }
    let ts = now();
    let orch = RoadmapOrchestration {
        id: id(),
        group_id: group.id.clone(),
        roadmap_item_id: item.into(),
        status: "running".into(),
        cursor_feature_id: None,
        cursor_task_id: None,
        current_run_id: None,
        error_message: None,
        created_at: ts,
        updated_at: ts,
    };
    write_one(c.execute(
        "INSERT INTO roadmap_orchestrations(id,group_id,roadmap_item_id,status,created_at,updated_at)
         VALUES(?1,?2,?3,'running',?4,?4)",
        params![orch.id,group.id,item,ts],
    ))?;
    write_one(c.execute(
        "UPDATE roadmap_items SET status='in_progress' WHERE id=?1 AND group_id=?2",
        params![item, group.id],
    ))?;
    Ok(orch)
}

fn continue_work(
    c: &Connection,
    group: &Group,
    orch: &mut RoadmapOrchestration,
    user: Option<&str>,
) -> AppResult<()> {
    if let Some(run) = &orch.current_run_id {
        // A pause stops chaining. It does not cancel the current worker.
        let status: String = c
            .query_row(
                "SELECT status FROM task_runs WHERE id=?1 AND group_id=?2",
                params![run, group.id],
                |r| r.get(0),
            )
            .map_err(|_| DENIED.to_string())?;
        if status == "completed" {
            return advance(c, group, orch, user);
        }
        if matches!(status.as_str(), "queued" | "running" | "awaiting_review") {
            ownership::record(c, run, user)?;
            orch.status = "running".into();
            orch.error_message = None;
            return Ok(());
        }
    }
    if !dispatch_next(c, group, orch, user)? {
        return Err("该路线图项下的 checklist 已全部完成。".into());
    }
    Ok(())
}

fn control(
    path: &std::path::Path,
    entity: &str,
    events: &broadcast::Sender<String>,
    sched: Option<SchedulerState>,
    user: Option<&str>,
    action: Action,
) -> AppResult<RoadmapOrchestration> {
    let mut conn = open_db(path)?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    ensure_orchestrations_table(&tx)?;
    let query = if action == Action::Start {
        "SELECT group_id FROM roadmap_items WHERE id=?1"
    } else {
        "SELECT group_id FROM roadmap_orchestrations WHERE id=?1"
    };
    let group_id: String = tx
        .query_row(query, [entity], |r| r.get(0))
        .map_err(|_| "路线图项或编排不存在。".to_string())?;
    let group = get_group(&tx, &group_id).map_err(|_| DENIED.to_string())?;
    authorize(&tx, &group, user)?;
    let mut orch = if action == Action::Start {
        start_or_resume(&tx, &group, entity)?
    } else {
        let orch = get_orchestration(&tx, entity)?;
        require_bound(&tx, &orch)?;
        orch
    };
    match action {
        Action::Pause => {
            if orch.status != "running" {
                return Err("只有进行中的编排可以暂停。".into());
            }
            orch.status = "paused".into();
            orch.error_message = Some("已手动暂停。".into());
        }
        Action::Cancel => {
            if matches!(orch.status.as_str(), "completed" | "cancelled") {
                return Err("编排已结束。".into());
            }
            orch.status = "cancelled".into();
            orch.current_run_id = None;
            orch.error_message = None;
        }
        Action::Resume if !matches!(orch.status.as_str(), "paused" | "failed") => {
            return Err("只有暂停/失败的编排可以继续。".into());
        }
        Action::Start | Action::Resume => continue_work(&tx, &group, &mut orch, user)?,
    }
    save(&tx, &mut orch)?;
    tx.commit().map_err(|e| e.to_string())?;
    emit_orch(events, &orch);
    if let Some(sched) = sched.filter(|_| orch.status == "running") {
        scheduler::schedule_group(sched, group_id);
    }
    Ok(orch)
}

pub(crate) fn start_roadmap_item_web(
    db_path: &std::path::Path,
    roadmap_item_id: &str,
    tx: &broadcast::Sender<String>,
    sched: SchedulerState,
    user: &str,
) -> AppResult<RoadmapOrchestration> {
    control(
        db_path,
        roadmap_item_id,
        tx,
        Some(sched),
        Some(user),
        Action::Start,
    )
}

pub fn start_roadmap_item(
    db_path: &std::path::Path,
    roadmap_item_id: &str,
    tx: &broadcast::Sender<String>,
    sched: SchedulerState,
) -> AppResult<RoadmapOrchestration> {
    control(
        db_path,
        roadmap_item_id,
        tx,
        Some(sched),
        None,
        Action::Start,
    )
}

pub(crate) fn pause_orchestration_web(
    db_path: &std::path::Path,
    orch_id: &str,
    tx: &broadcast::Sender<String>,
    user: &str,
) -> AppResult<RoadmapOrchestration> {
    control(db_path, orch_id, tx, None, Some(user), Action::Pause)
}

pub fn pause_orchestration(
    db_path: &std::path::Path,
    orch_id: &str,
    tx: &broadcast::Sender<String>,
) -> AppResult<RoadmapOrchestration> {
    control(db_path, orch_id, tx, None, None, Action::Pause)
}

pub(crate) fn cancel_orchestration_web(
    db_path: &std::path::Path,
    orch_id: &str,
    tx: &broadcast::Sender<String>,
    user: &str,
) -> AppResult<RoadmapOrchestration> {
    control(db_path, orch_id, tx, None, Some(user), Action::Cancel)
}

pub fn cancel_orchestration(
    db_path: &std::path::Path,
    orch_id: &str,
    tx: &broadcast::Sender<String>,
) -> AppResult<RoadmapOrchestration> {
    control(db_path, orch_id, tx, None, None, Action::Cancel)
}

pub(crate) fn resume_orchestration_web(
    db_path: &std::path::Path,
    orch_id: &str,
    tx: &broadcast::Sender<String>,
    sched: SchedulerState,
    user: &str,
) -> AppResult<RoadmapOrchestration> {
    control(
        db_path,
        orch_id,
        tx,
        Some(sched),
        Some(user),
        Action::Resume,
    )
}

pub fn resume_orchestration(
    db_path: &std::path::Path,
    orch_id: &str,
    tx: &broadcast::Sender<String>,
    sched: SchedulerState,
) -> AppResult<RoadmapOrchestration> {
    control(db_path, orch_id, tx, Some(sched), None, Action::Resume)
}

/// Called when a task_run reaches a terminal status.
pub fn on_run_terminal(
    db_path: &std::path::Path,
    run_id: &str,
    succeeded: bool,
    error: Option<&str>,
    tx: &broadcast::Sender<String>,
    sched: SchedulerState,
) {
    let result = (|| -> AppResult<()> {
        let mut conn = open_db(db_path)?;
        let write = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        ensure_orchestrations_table(&write)?;
        let Some(mut orch) = write
            .query_row(
                &format!("{ORCH_SELECT} WHERE current_run_id=?1 AND status='running'"),
                [run_id],
                orch_from_row,
            )
            .optional()
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        require_bound(&write, &orch)?;
        let group = get_group(&write, &orch.group_id)?;
        let actor = ownership::controller(&write, run_id)?;
        authorize(&write, &group, actor.as_deref())?;
        if succeeded {
            advance(&write, &group, &mut orch, actor.as_deref())?;
        } else {
            orch.status = "failed".into();
            orch.error_message = Some(
                error
                    .unwrap_or("任务失败，编排已暂停，可点「继续」重试。")
                    .into(),
            );
        }
        save(&write, &mut orch)?;
        write.commit().map_err(|e| e.to_string())?;
        emit_orch(tx, &orch);
        if orch.status == "running" {
            scheduler::schedule_group(sched, group.id);
        }
        Ok(())
    })();
    if let Err(e) = result {
        eprintln!("orchestrator on_run_terminal: {e}");
    }
}

// A worker can finish after pause committed but before a manager resumes.
// Consume exactly the same durable success as the normal callback.
fn advance(
    c: &Connection,
    group: &Group,
    orch: &mut RoadmapOrchestration,
    user: Option<&str>,
) -> AppResult<()> {
    let completed: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task_runs WHERE id=?1 AND group_id=?2
         AND status='completed' AND (review_status IS NULL OR review_status='approved'))",
            params![orch.current_run_id, group.id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !completed {
        return Err("任务尚未完成或审查尚未通过。".into());
    }
    mark_done(c, orch)?;
    if !dispatch_next(c, group, orch, user)? {
        orch.status = "completed".into();
        orch.current_run_id = None;
        orch.error_message = None;
        write_one(c.execute(
            "UPDATE roadmap_items SET status='done' WHERE id=?1 AND group_id=?2",
            params![orch.roadmap_item_id, group.id],
        ))?;
    }
    Ok(())
}

fn mark_done(c: &Connection, orch: &RoadmapOrchestration) -> AppResult<()> {
    let (Some(task), Some(feature)) = (&orch.cursor_task_id, &orch.cursor_feature_id) else {
        return Err(DENIED.into());
    };
    write_one(c.execute(
        "UPDATE feature_tasks SET done=1 WHERE id=?1 AND feature_id=?2",
        params![task, feature],
    ))?;
    c.execute(
        "UPDATE features SET status='done',updated_at=?1
         WHERE id=?2 AND group_id=?3 AND target_roadmap_item_id=?4
           AND NOT EXISTS(SELECT 1 FROM feature_tasks WHERE feature_id=?2 AND done=0)",
        params![now(), feature, orch.group_id, orch.roadmap_item_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod access_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn feature(id: &str, order: i64, assignee: Option<&str>) -> Feature {
        Feature {
            id: id.into(),
            group_id: "g".into(),
            title: id.into(),
            description: String::new(),
            status: "backlog".into(),
            priority: "medium".into(),
            area: String::new(),
            assignee_member_id: assignee.map(str::to_string),
            target_roadmap_item_id: Some("r1".into()),
            sort_order: order,
            created_at: order,
            updated_at: order,
        }
    }

    fn task(id: &str, feature_id: &str, order: i64, done: bool) -> FeatureTask {
        FeatureTask {
            id: id.into(),
            feature_id: feature_id.into(),
            title: id.into(),
            done,
            sort_order: order,
            created_at: order,
        }
    }

    #[test]
    fn assignee_prefers_feature_then_admin() {
        let f = feature("f1", 0, Some("agent-a"));
        assert_eq!(resolve_assignee(&f, Some("admin")).unwrap(), "agent-a");
        let f2 = feature("f2", 0, None);
        assert_eq!(resolve_assignee(&f2, Some("admin")).unwrap(), "admin");
        assert!(resolve_assignee(&f2, None).is_err());
    }

    #[test]
    fn checklist_is_serial_across_features() {
        let features = vec![feature("f1", 1, None), feature("f2", 0, None)];
        let tasks = vec![
            task("t1", "f1", 0, false),
            task("t2", "f2", 0, false),
            task("t3", "f2", 1, true),
        ];
        let (f, t) = next_checklist(&features, &tasks).unwrap();
        assert_eq!(f.id, "f2");
        assert_eq!(t.id, "t2");
    }
}
