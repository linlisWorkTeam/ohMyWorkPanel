use super::{marker, Item, Target, MAX_ITEMS};
use crate::{
    db::{self, AppResult},
    groups::version_binding,
    workflow::{acceptance, access, versions},
};
use rusqlite::{params, Transaction};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Decision {
    sender_member_id: String,
    record: acceptance::Acceptance,
}

fn pending(tx: &Transaction<'_>, user: Option<&str>, id: &str) -> AppResult<Decision> {
    let v = versions::require_current(tx, id)?;
    let g = db::get_group(tx, &v.group_id)?;
    let sender: String = tx
        .query_row(
            "SELECT MIN(id) FROM members WHERE group_id=?1 AND auth_user_id=?2
          AND kind='user' AND is_active=1 AND roster_hidden=0 HAVING COUNT(*)=1",
            params![g.id, user.unwrap_or("seed-user-root")],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    access::require_manager(tx, &g, user, Some(&sender))?;
    version_binding::ensure_settled(tx, id)?;
    let record = acceptance::board(tx, &[v])?
        .pop()
        .filter(|r| r.status == "pending" && r.decided_by.is_none())
        .ok_or("验收报告已失效。")?;
    Ok(Decision {
        sender_member_id: sender,
        record,
    })
}

pub(super) fn list(tx: &Transaction<'_>, user: Option<&str>, key: &str) -> AppResult<Vec<Item>> {
    let mut stmt = tx
        .prepare(
            "SELECT v.id,g.id,g.name,COALESCE(t.completed_at,v.updated_at) AS at
         FROM project_versions v JOIN groups g ON g.id=v.group_id AND g.archived=0
         JOIN app_settings a ON a.key='version.acceptance.'||v.id
         JOIN app_settings s ON s.key='version.report.'||a.value
         JOIN task_runs t ON t.group_id=g.id AND t.id=CASE WHEN json_valid(s.value)
            THEN json_extract(s.value,'$.result.runId') END
         WHERE v.status='awaiting_acceptance' AND v.released_at IS NULL
           AND EXISTS(SELECT 1 FROM members WHERE group_id=g.id AND auth_user_id=?1
              AND kind='user' AND is_active=1 AND roster_hidden=0)
         ORDER BY at DESC,v.id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([user.unwrap_or("seed-user-root")], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut items = vec![];
    for row in rows {
        let (id, group_id, group_name, created_at) = row.map_err(|e| e.to_string())?;
        // A stale report cannot invalidate unrelated notifications.
        let Ok(decision) = pending(tx, user, &id) else {
            continue;
        };
        let kind = "version_acceptance";
        items.push(Item {
            id: marker(key, kind, &group_id, &id, &decision.record.report_id),
            kind: kind.into(),
            group_id,
            group_name,
            object_id: Some(id),
            run_id: None,
            message_id: None,
            created_at,
            read: false,
        });
        if items.len() >= MAX_ITEMS {
            break;
        }
    }
    Ok(items)
}
pub(super) fn detail(
    tx: &Transaction<'_>,
    user: Option<&str>,
    item: Item,
) -> AppResult<Option<Target>> {
    let Some(id) = item.object_id.as_deref() else {
        return Ok(None);
    };
    let decision = pending(tx, user, id)?;
    Ok(Some(Target {
        object_id: item.object_id,
        version: Some(Box::new(decision)),
        id: item.id,
        group_id: item.group_id,
        run_id: None,
        message_id: None,
        actor: "版本终验".into(),
        body: String::new(),
        status: item.kind,
        decision_id: None,
        created_at: item.created_at,
    }))
}
