//! Account history follows authenticated Web dispatches, not display names,
//! the apparent speaker of a relayed message, or broad administrator access.
use crate::{
    db::{self, AppResult},
    models::Message,
};
use rusqlite::{params, Connection, Row, Transaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

#[cfg(test)]
mod tests;

// This is the same membership test at dispatch and at read time. A user may
// leave and rejoin with the same login, but the new seat has a different ID.
const SEATS: &str = "SELECT m.group_id,MIN(m.id) AS member
    FROM members m JOIN users u ON u.id=m.auth_user_id
    WHERE m.auth_user_id=?1 AND m.kind='user' AND m.is_active=1 AND m.roster_hidden=0
      AND NOT EXISTS(SELECT 1 FROM app_settings WHERE key='web_account_status:'||?1
          AND value IN ('disabled','deleted'))
    GROUP BY m.group_id HAVING count(*)=1";

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Receipt {
    user: String,
    member: Option<String>,
    group: String,
    run: String,
    root: String,
    sender: String,
    agent: String,
}

pub(super) fn record(
    tx: &Transaction<'_>,
    user: &str,
    message: &Message,
    run: &str,
    agent: &str,
) -> AppResult<()> {
    // Record an explicit null for a missing or ambiguous seat. Such a dispatch
    // must not later acquire an identity through the legacy grant fallback.
    let seat: Option<String> = tx
        .query_row(
            &format!("SELECT (SELECT member FROM ({SEATS}) WHERE group_id=?2)"),
            params![user, message.group_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let proof = serde_json::to_string(&Receipt {
        user: user.into(),
        member: seat,
        group: message.group_id.clone(),
        run: run.into(),
        root: message.id.clone(),
        sender: message.sender_member_id.clone(),
        agent: agent.into(),
    })
    .map_err(|e| e.to_string())?;
    db::insert_run_event(tx, run, "personal_dispatch", &proof)
}

#[derive(Deserialize)]
struct LegacyGrant {
    web: bool,
    user: String,
    run: String,
    root: String,
    content: String,
    source: Endpoint,
}

#[derive(Deserialize)]
struct Endpoint {
    group: String,
    member: String,
    agent: String,
}

fn direct(row: &Row<'_>, user: &str, id: &str) -> rusqlite::Result<bool> {
    let member: String = row.get("member")?;
    let group: String = row.get("group_id")?;
    let root: String = row.get("root_message_id")?;
    let sender: String = row.get("sender_member_id")?;
    let agent: String = row.get("agent_member_id")?;
    if let rusqlite::types::ValueRef::Text(raw) = row.get_ref("proof")? {
        let expected = Receipt {
            user: user.into(),
            member: Some(member),
            group,
            run: id.into(),
            root,
            sender,
            agent,
        };
        return Ok(serde_json::from_slice::<Receipt>(raw).is_ok_and(|p| p == expected));
    }
    // Before personal receipts existed, only a Web collab_grant bound an
    // ordinary sender to the actual login, message, responder and group.
    let Ok(raw) = row.get_ref("legacy")?.as_str() else {
        return Ok(false);
    };
    let Ok(grant) = serde_json::from_str::<LegacyGrant>(raw) else {
        return Ok(false);
    };
    Ok(grant.web
        && grant.user == user
        && grant.run == id
        && grant.root == root
        && grant.source.group == group
        && grant.source.member == member
        && member == sender
        && grant.source.agent == agent
        && row
            .get_ref("content")?
            .as_str()
            .is_ok_and(|s| grant.content == format!("{:x}", Sha256::digest(s))))
}

// Scan event markers once. A retry is a sibling with the same input and
// parent, even when reassigned. A delegated run must consume the parent's
// actual completed output. Both predecessors must already exist in this
// account's verified chain (rowid order matches creation, not display order).
const HISTORY: &str = "
, markers AS (
    SELECT e.run_id,
        MAX(e.payload) FILTER(WHERE e.kind='personal_dispatch') AS proof,
        MAX(e.payload) FILTER(WHERE e.kind='collab_grant') AS legacy,
        MAX(e.payload) FILTER(WHERE e.kind='retry_of') AS retry,
        MAX(e.kind) FILTER(WHERE e.kind IN ('delegated','delegation_summary','review_request','review_decision')) AS child,
        MAX(e.payload) FILTER(WHERE e.kind='delegated') AS delegation
    FROM run_events e JOIN task_runs t ON t.id=e.run_id JOIN seats ON seats.group_id=t.group_id
    WHERE e.kind IN ('personal_dispatch','collab_grant','retry_of','delegated','delegation_summary','review_request','review_decision')
    GROUP BY e.run_id
    HAVING COUNT(*) FILTER(WHERE e.kind='personal_dispatch')<=1
       AND COUNT(*) FILTER(WHERE e.kind='collab_grant')<=1
       AND COUNT(*) FILTER(WHERE e.kind='retry_of')<=1
       AND COUNT(*) FILTER(WHERE e.kind IN ('delegated','delegation_summary','review_request','review_decision'))<=1
       AND MIN(typeof(e.payload)='text')=1
)
SELECT t.id,t.created_at,t.group_id,t.agent_member_id,t.root_message_id,m.sender_member_id,
       seats.member,x.proof,x.legacy,
       CASE WHEN x.proof IS NULL AND x.legacy IS NOT NULL THEN m.content END AS content,
       old.id AS retry_of,p.id AS parent,x.delegation
FROM markers x JOIN task_runs t ON t.id=x.run_id
JOIN seats ON seats.group_id=t.group_id
JOIN groups g ON g.id=t.group_id
JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
       AND m.parent_run_id IS t.parent_run_id AND m.status='completed'
JOIN members sender ON sender.id=m.sender_member_id AND sender.group_id=t.group_id
JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id AND a.kind IN ('agent','chatbot')
LEFT JOIN task_runs p ON p.id=t.parent_run_id AND p.group_id=t.group_id AND p.depth+1=t.depth
       AND p.output_message_id=m.id AND p.agent_member_id=m.sender_member_id
LEFT JOIN task_runs old ON old.id=CASE WHEN json_valid(x.retry) THEN json_extract(x.retry,'$.runId') END
       AND old.group_id=t.group_id AND old.root_message_id=t.root_message_id
       AND old.parent_run_id IS t.parent_run_id AND old.depth=t.depth
WHERE (x.retry IS NULL OR old.id IS NOT NULL)
  AND ((x.child IS NULL AND t.depth=0 AND t.parent_run_id IS NULL)
       OR (x.child IS NOT NULL AND p.id IS NOT NULL))
  AND ((x.proof IS NULL AND x.legacy IS NULL) OR (x.retry IS NULL AND x.child IS NULL))
ORDER BY t.rowid";

pub(crate) fn owned(conn: &Connection, user: &str) -> AppResult<Vec<String>> {
    collect(conn, user).map_err(|e| e.to_string())
}

fn collect(conn: &Connection, user: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(&format!("WITH seats AS ({SEATS}) {HISTORY}"))?;
    let mut rows = stmt.query([user])?;
    let mut roots = HashMap::<String, String>::new();
    let mut runs = Vec::new();
    while let Some(row) = rows.next()? {
        let id: String = row.get("id")?;
        let retry: Option<String> = row.get("retry_of")?;
        if retry
            .as_ref()
            .is_some_and(|prior| !roots.contains_key(prior))
        {
            continue;
        }
        let origin = if let Some(parent) = row.get::<_, Option<String>>("parent")? {
            let Some(root) = roots.get(&parent) else {
                continue;
            };
            if let Some(raw) = row.get::<_, Option<String>>("delegation")? {
                if !serde_json::from_str::<serde_json::Value>(&raw)
                    .is_ok_and(|p| p["userRunId"].as_str() == Some(root))
                {
                    continue;
                }
            }
            root.clone()
        } else if retry.is_some() || direct(row, user, &id)? {
            id.clone()
        } else {
            continue;
        };
        roots.insert(id.clone(), origin);
        runs.push((row.get::<_, i64>("created_at")?, id));
    }
    runs.sort_unstable_by(|a, b| b.cmp(a));
    Ok(runs.into_iter().map(|(_, id)| id).collect())
}
