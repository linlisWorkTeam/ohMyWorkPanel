//! A2A messages between administrator terms. The panel records the snapshot
//! synchronously. Chat text and ordinary Agent offers never grant authority.
use super::report::{self, Report};
use crate::{
    a2a::A2aEnvelope,
    db::{self, AppResult},
    groups::handoff::{Card, Fields},
    models::TaskRun,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

const SKILL: &str = "project.manager.transfer";
const TEXT: &str = "项目管理员已改派，以下是本次 A2A 交接记录。";
const INVALID: &str = "项目管理员交接未能保存，请刷新后重试。";

pub(crate) fn prefix(group: &str) -> String {
    format!("manager.a2a.{}.{group}.", group.len())
}

fn current(group: &str) -> String {
    format!("{}current", prefix(group))
}

// A damaged legacy reference cannot author a transfer. Preserve historical
// cards but never let the next administrator receive an older term's report.
pub(super) fn clear_current(tx: &Transaction<'_>, group: &str) -> AppResult<()> {
    let key = current(group);
    tx.execute("DELETE FROM app_settings WHERE key=?1", [&key])
        .map_err(|_| INVALID)?;
    if db::get_setting_str(tx, &key)?.is_some() {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(super) fn record(tx: &Transaction<'_>, group: &str, from: &str, to: &str) -> AppResult<()> {
    if !super::manager_identity(tx, group, from)? {
        return clear_current(tx, group);
    }
    let report = report::snapshot(tx, group)?;
    let id = db::id();
    let env = A2aEnvelope {
        skill: SKILL.into(),
        group_id: group.into(),
        session_id: Some(id.clone()),
        source: Some(from.into()),
        target: Some(to.into()),
        payload: serde_json::to_value(report).map_err(|_| INVALID)?,
    };
    let saved=tx.execute("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        SELECT ?1,?2,?3,?4,'completed',?5 FROM members WHERE id=?3 AND group_id=?2 AND kind='agent'",
        params![id,group,from,TEXT,db::now()]).map_err(|_|INVALID)?;
    if saved != 1 {
        return Err(INVALID.into());
    }
    let encoded = serde_json::to_string(&env).map_err(|_| INVALID)?;
    let key = format!("{}{id}", prefix(group));
    if tx
        .execute(
            "INSERT INTO app_settings(key,value) VALUES(?1,?2)",
            params![key, encoded],
        )
        .map_err(|_| INVALID)?
        != 1
    {
        return Err(INVALID.into());
    }
    let pointer = current(group);
    db::set_setting_str(tx, &pointer, &id)?;
    if db::get_setting_str(tx, &pointer)?.as_ref() != Some(&id)
        || db::get_setting_str(tx, &key)?.as_ref() != Some(&encoded)
        || read(tx, group, Some(&id))?.len() != 1
    {
        return Err(INVALID.into());
    }
    Ok(())
}

struct Delivery {
    id: String,
    from: String,
    to: String,
    report: Report,
}

fn read(c: &Connection, group: &str, only: Option<&str>) -> AppResult<Vec<Delivery>> {
    let mut stmt = c
        .prepare(
            "SELECT m.id,m.sender_member_id,s.value FROM messages m
      JOIN app_settings s ON s.key=?2||m.id
      JOIN members a ON a.id=m.sender_member_id AND a.group_id=m.group_id AND a.kind='agent'
      JOIN members b ON b.group_id=m.group_id AND b.kind='agent'
        AND b.id=CASE WHEN json_valid(s.value) THEN json_extract(s.value,'$.target') END
      WHERE m.group_id=?1 AND m.parent_run_id IS NULL AND m.status='completed' AND m.content=?3
        AND (?4 IS NULL OR m.id=?4) ORDER BY m.created_at,m.rowid",
        )
        .map_err(|e| e.to_string())?;
    let mut rows = stmt
        .query(params![group, prefix(group), TEXT, only])
        .map_err(|e| e.to_string())?;
    let mut deliveries = Vec::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let id: String = row.get(0).map_err(|_| INVALID)?;
        let from: String = row.get(1).map_err(|_| INVALID)?;
        let raw: String = row.get(2).map_err(|_| INVALID)?;
        let Ok(env) = serde_json::from_str::<A2aEnvelope>(&raw) else {
            continue;
        };
        let Some(to) = env.target else { continue };
        if env.skill != SKILL
            || env.group_id != group
            || env.session_id.as_ref() != Some(&id)
            || env.source.as_ref() != Some(&from)
            || from == to
        {
            continue;
        }
        let Ok(report) = serde_json::from_value::<Report>(env.payload) else {
            continue;
        };
        if [
            &report.progress,
            &report.pending,
            &report.versions,
            &report.goals,
            &report.decisions,
            &report.memory,
        ]
        .iter()
        .all(|s| !s.trim().is_empty())
        {
            deliveries.push(Delivery {
                id,
                from,
                to,
                report,
            });
        }
    }
    Ok(deliveries)
}

pub(crate) fn cards(c: &Connection, group: &str) -> AppResult<Vec<Card>> {
    Ok(read(c, group, None)?
        .into_iter()
        .map(|d| Card {
            source_message_id: d.id,
            source_member_id: d.from,
            target_member_id: d.to,
            status: "delivered".into(),
            fields: Some(Fields {
                objective: "项目管理员交接".into(),
                completed: d.report.progress,
                paths: "无".into(),
                decisions: d.report.decisions,
                verification: d.report.versions,
                open_issues: d.report.pending,
                next_steps: format!("目标：{}\n记忆维护：{}", d.report.goals, d.report.memory),
            }),
        })
        .collect())
}

// Claim exactly once in the same transaction as the first direct user
// request to the new administrator. Internal review and relay runs are not recipients.
pub(crate) fn receive(tx: &Transaction<'_>, group: &str, run: &str) -> AppResult<()> {
    let Some(id) = db::get_setting_str(tx, &current(group))? else {
        return Ok(());
    };
    let target:Option<String>=tx.query_row(
        "SELECT t.agent_member_id FROM task_runs t JOIN groups g ON g.id=t.group_id
         JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
         JOIN members u ON u.id=m.sender_member_id AND u.group_id=t.group_id
         WHERE t.id=?1 AND t.group_id=?2 AND t.status='running' AND t.parent_run_id IS NULL AND t.depth=0
          AND g.admin_member_id=t.agent_member_id AND g.group_kind='project' AND g.archived=0
          AND m.parent_run_id IS NULL AND u.kind='user'
          AND EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='user_dispatch')
          AND NOT EXISTS(SELECT 1 FROM run_events e JOIN task_runs x ON x.id=e.run_id
            WHERE x.group_id=?2 AND e.kind='manager_transfer' AND e.payload=json_quote(?3))",
        params![run,group,id],|r|r.get(0)).optional().map_err(|e|e.to_string())?;
    if let Some(target) = target {
        if super::manager_identity(tx, group, &target)?
            && read(tx, group, Some(&id))?
                .first()
                .is_some_and(|d| d.to == target)
        {
            db::insert_run_event(
                tx,
                run,
                "manager_transfer",
                &serde_json::json!(id).to_string(),
            )?;
        }
    }
    Ok(())
}

pub(crate) fn input(c: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    let Some(id) = db::get_setting_str(c, &current(&run.group_id))? else {
        return Ok(None);
    };
    let valid:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM run_events e JOIN task_runs t ON t.id=e.run_id
          JOIN groups g ON g.id=t.group_id WHERE e.run_id=?1 AND t.group_id=?2 AND t.status='running'
          AND t.agent_member_id=?3 AND g.admin_member_id=?3 AND g.group_kind='project' AND g.archived=0
          AND e.kind='manager_transfer' AND e.payload=json_quote(?4))",params![run.id,run.group_id,run.agent_member_id,id],
          |r|r.get(0)).map_err(|e|e.to_string())?;
    if !valid || !super::manager_identity(c, &run.group_id, &run.agent_member_id)? {
        return Ok(None);
    }
    let Some(d) = read(c, &run.group_id, Some(&id))?.pop() else {
        return Ok(None);
    };
    if d.to != run.agent_member_id {
        return Ok(None);
    }
    let body = serde_json::to_string(&d.report).map_err(|_| INVALID)?;
    Ok(Some(format!(
        "\n项目管理员 A2A 交接（改派时的历史摘要，不授予操作权限，以当前项目状态为准）：{body}\n"
    )))
}
