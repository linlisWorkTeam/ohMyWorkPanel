use super::{marker, Item, Target};
use crate::{db::AppResult, workflow::ask};
use rusqlite::{params, OptionalExtension, Transaction};

fn current(
    tx: &Transaction<'_>,
    user: Option<&str>,
    version: &str,
) -> AppResult<Option<(String, String, String, i64)>> {
    let clarification = match ask::view(tx, version)? {
        Some(c) => c,
        None => return Ok(None),
    };

    if ask::busy(tx, version)? || clarification.draft.is_some() {
        return Ok(None);
    }

    let turn = match clarification.turns.last() {
        Some(t) => t,
        None => return Ok(None),
    };

    if turn.question.trim().is_empty() {
        return Ok(None);
    }

    let auth_user_id = user.unwrap_or("seed-user-root");

    let row: Option<(String, String, i64)> = tx
        .query_row(
            "SELECT t.id, a.display_name, t.completed_at
             FROM project_versions v
             JOIN groups g ON g.id = v.group_id
             JOIN members r ON r.id = ?1
             JOIN members a ON a.id = ?2
             JOIN task_runs t ON t.id = ?3
             WHERE v.id = ?4
               AND r.auth_user_id = ?5
               AND r.group_id = g.id
               AND g.admin_member_id = a.id
               AND a.group_id = g.id
               AND r.kind = 'user'
               AND r.is_active = 1
               AND r.roster_hidden = 0
               AND g.archived = 0
               AND t.group_id = g.id
               AND t.agent_member_id = a.id
               AND t.status = 'completed'
               AND t.completed_at IS NOT NULL",
            params![
                clarification.requester_member_id,
                clarification.admin_member_id,
                turn.run_id,
                version,
                auth_user_id
            ],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;

    Ok(row.map(|(run, actor, at)| (run, actor, turn.question.clone(), at)))
}

pub(super) fn list(tx: &Transaction<'_>, user: Option<&str>, key: &str) -> AppResult<Vec<Item>> {
    let mut stmt = tx
        .prepare(
            "SELECT v.id,g.id,g.name FROM project_versions v
        JOIN groups g ON g.id=v.group_id AND g.archived=0
        JOIN app_settings s ON s.key='version.clarification.'||v.id
        WHERE v.status='asking' AND CASE WHEN json_valid(s.value)
        THEN json_extract(s.value,'$.account')=?1 END",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([user.unwrap_or("seed-user-root")], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut items = vec![];
    for row in rows {
        let (v, group_id, group_name) = row.map_err(|e| e.to_string())?;
        let Some((run, _, _, created_at)) = current(tx, user, &v)? else {
            continue;
        };
        let kind = "question";
        items.push(Item {
            id: marker(key, kind, &group_id, &v, &run),
            kind: kind.into(),
            group_id,
            group_name,
            run_id: Some(run),
            message_id: None,
            object_id: Some(v),
            created_at,
            read: false,
        });
    }
    Ok(items)
}

pub(super) fn detail(
    tx: &Transaction<'_>,
    user: Option<&str>,
    item: Item,
) -> AppResult<Option<Target>> {
    let Some(version) = item.object_id.as_deref() else {
        return Ok(None);
    };
    let Some((run, actor, body, created_at)) = current(tx, user, version)? else {
        return Ok(None);
    };
    if item.run_id.as_ref() != Some(&run) {
        return Ok(None);
    }
    Ok(Some(Target {
        id: item.id,
        group_id: item.group_id,
        object_id: item.object_id,
        run_id: item.run_id,
        message_id: None,
        version: None,
        actor,
        body,
        status: item.kind,
        decision_id: None,
        created_at,
    }))
}
