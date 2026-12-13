use super::{marker, Item, Target, MAX_ITEMS};
use crate::{
    db::AppResult,
    goals::{service, store},
};
use rusqlite::Transaction;

pub(super) fn list(tx: &Transaction<'_>, user: Option<&str>, key: &str) -> AppResult<Vec<Item>> {
    // Existing pending evidence has a real round timestamp. Older terminal
    // records lack a reliable completion time and must not be replayed.
    let mut stmt=tx.prepare(
        "WITH linked AS (
          SELECT t.id,t.group_id,g.name,t.status,
             CASE WHEN json_valid(s.value) THEN s.value ELSE '{}' END AS data
          FROM goals t JOIN groups g ON t.group_id=g.id AND g.archived=0 AND g.group_kind='project'
          JOIN app_settings s ON s.key='goal.state.'||t.id
          WHERE t.status IN ('completed','aborted','awaiting_acceptance')
         )
         SELECT id,group_id,name,status,
           CASE WHEN status='awaiting_acceptance' THEN (
              SELECT finished_at FROM goal_rounds WHERE goal_id=linked.id
              AND idx=json_extract(data,'$.acceptance.roundIndex')
           ) ELSE json_extract(data,'$.ended_at') END AS at,
           CASE WHEN status='awaiting_acceptance' THEN json_extract(data,'$.acceptance.decisionId') END
         FROM linked WHERE json_extract(data,'$.id')=id AND json_extract(data,'$.group')=group_id
         ORDER BY at DESC,id"
    ).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut items = vec![];
    for row in rows {
        let (id, group_id, group_name, status, at, ticket) = row.map_err(|e| e.to_string())?;
        let Some(created_at) = at else { continue };
        let kind = match status.as_str() {
            "completed" => "goal_completed",
            "aborted" => "goal_aborted",
            "awaiting_acceptance" if ticket.as_deref().is_some_and(|v| !v.is_empty()) => {
                "goal_acceptance"
            }
            _ => continue,
        };
        if !service::can_manage_conn(tx, user.unwrap_or("seed-user-root"), &group_id)? {
            continue;
        }
        items.push(Item {
            id: marker(key, kind, &group_id, &id, ticket.as_deref().unwrap_or("")),
            kind: kind.into(),
            group_id,
            group_name,
            run_id: None,
            message_id: None,
            object_id: Some(id),
            created_at,
            read: false,
        });
        if items.len() >= MAX_ITEMS {
            break;
        }
    }
    Ok(items)
}

pub(super) fn detail(tx: &Transaction<'_>, item: Item) -> AppResult<Option<Target>> {
    let Some(id) = item.object_id.as_deref() else {
        return Ok(None);
    };
    let Some(goal) = store::load_goal_conn(tx, id)? else {
        return Ok(None);
    };
    if goal.group_id != item.group_id {
        return Ok(None);
    }
    let mut body = goal.objective;
    let mut decision_id = None;
    if let Some(evidence) = goal.acceptance {
        if item.kind == "goal_acceptance" {
            decision_id = Some(evidence.decision_id);
        }
        if item.kind != "goal_aborted" {
            body.push_str("\n\n验收证据\n");
            body.push_str(&evidence.evidence.join("\n"));
        }
    }
    Ok(Some(Target {
        version: None,
        id: item.id,
        group_id: item.group_id,
        object_id: item.object_id,
        run_id: None,
        message_id: None,
        actor: "项目目标".into(),
        body,
        status: item.kind,
        decision_id,
        created_at: item.created_at,
    }))
}
