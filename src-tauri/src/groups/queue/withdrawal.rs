//! Retire queued work by human author or assigned executor. The caller holds the same
//! SQLite transaction that changes membership, disables an account or claims work.
use crate::{db::AppResult, groups::rework};
use rusqlite::{OptionalExtension, Transaction};

enum Scope<'a> {
    Member(&'a str, &'a str),
    Claim(&'a str, &'a str),
    Recovery,
    InterruptedChat,
}

// As in queue::REQUESTS, a parent link counts only when its output message,
// author, group and depth match. Walk up from queued rows so a single claim
// never has to traverse the group's full task history.
fn waiting(tx: &Transaction<'_>, scope: Scope<'_>) -> AppResult<Vec<String>> {
    let unavailable = "u.is_active=0 OR u.roster_hidden=1 OR EXISTS (
        SELECT 1 FROM app_settings s
        WHERE s.key='web_account_status:'||u.auth_user_id AND s.value IN ('disabled','deleted'))";
    let status = if matches!(scope, Scope::InterruptedChat) {
        "running"
    } else {
        "queued"
    };
    let (candidates, author) = match scope {
        Scope::InterruptedChat => (
            "t.group_id IN (SELECT id FROM groups WHERE archived=0 AND group_kind='chat')",
            unavailable,
        ),
        Scope::Member(..) => ("t.group_id=?1", "u.id=?2"),
        Scope::Claim(..) => ("t.group_id=?1 AND t.id=?2", unavailable),
        Scope::Recovery => (
            "t.group_id IN (SELECT id FROM groups WHERE archived=0)",
            unavailable,
        ),
    };
    // Chat dispatches have no project marker. Exclude registered background
    // jobs by their stored IDs, never by user-controlled message text.
    // CASE is lazy in SQLite. Check event markers only for withdrawn authors,
    // since legacy databases have no run_events(run_id) index.
    let mut stmt = tx.prepare_cached(&format!(
        "WITH RECURSIVE lineage(waiting,id) AS (
            SELECT t.id,t.id FROM task_runs t WHERE t.status='{status}' AND {candidates}
            UNION
            SELECT l.waiting,p.id FROM lineage l
            JOIN task_runs child ON child.id=l.id
            JOIN task_runs p ON p.id=child.parent_run_id AND p.group_id=child.group_id
            JOIN messages out ON out.id=p.output_message_id AND out.group_id=p.group_id
            WHERE child.depth=p.depth+1 AND child.root_message_id=out.id
              AND out.parent_run_id=p.id AND out.sender_member_id=p.agent_member_id AND out.status='completed'
         )
         SELECT l.waiting FROM lineage l JOIN task_runs t ON t.id=l.id
         JOIN groups g ON g.id=t.group_id
         JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
         JOIN members u ON u.id=m.sender_member_id AND u.group_id=t.group_id
         JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
         WHERE t.parent_run_id IS NULL AND t.depth=0 AND m.parent_run_id IS NULL
           AND m.status='completed' AND u.kind='user' AND a.kind IN ('agent','chatbot')
           AND CASE WHEN ({author}) THEN
             ((g.group_kind='chat'
               AND NOT EXISTS(SELECT 1 FROM content_campaigns WHERE group_id=t.group_id
                    AND (planner_run_id=t.id OR writer_run_id=t.id))
               AND NOT EXISTS(SELECT 1 FROM roadmap_orchestrations WHERE group_id=t.group_id AND current_run_id=t.id))
              OR EXISTS (SELECT 1 FROM run_events e WHERE e.run_id=t.id AND e.kind IN ('user_dispatch','goal_round')))
             AND NOT EXISTS (
               SELECT 1 FROM lineage child WHERE child.waiting=l.waiting AND child.id<>t.id
                 AND NOT EXISTS (SELECT 1 FROM run_events e WHERE e.run_id=child.id
                   AND e.kind IN ('delegated','delegation_summary','review_request','review_decision')))
           ELSE 0 END"
    )).map_err(|e|e.to_string())?;
    let mut rows = match scope {
        Scope::Member(group, id) | Scope::Claim(group, id) => stmt.query([group, id]),
        Scope::Recovery | Scope::InterruptedChat => stmt.query([]),
    }
    .map_err(|e| e.to_string())?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        ids.push(row.get(0).map_err(|e| e.to_string())?);
    }
    Ok(ids)
}

fn cancel(tx: &Transaction<'_>, scope: Scope<'_>) -> AppResult<bool> {
    let ids = waiting(tx, scope)?;
    for id in &ids {
        // A previous cancellation may already have retired a related review.
        let queued: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM task_runs WHERE id=?1 AND status='queued')",
                [id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if queued {
            super::cancel_waiting(tx, id)?;
        }
    }
    Ok(!ids.is_empty())
}

pub(crate) fn cancel_member(tx: &Transaction<'_>, group: &str, member: &str) -> AppResult<()> {
    cancel(tx, Scope::Member(group, member)).map(|_| ())
}

// Called on both transitions: a run already in flight at disable time may
// enqueue a follow-up before the account is enabled again. Wake after commit.
pub(crate) fn cancel_account(tx: &Transaction<'_>, user: &str) -> AppResult<Vec<String>> {
    let members = tx
        .prepare("SELECT group_id,id FROM members WHERE auth_user_id=?1 AND kind='user' ORDER BY group_id,id")
        .and_then(|mut stmt| {
            stmt.query_map([user], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|e| e.to_string())?;
    let mut changed = Vec::new();
    for (group, member) in members {
        if cancel(tx, Scope::Member(&group, &member))? {
            changed.push(group);
        }
    }
    changed.dedup();
    Ok(changed)
}

pub(crate) fn retire_unavailable(tx: &Transaction<'_>, group: &str, run: &str) -> AppResult<bool> {
    cancel(tx, Scope::Claim(group, run))
}

// Only during startup: the previous worker has already stopped. Preserve
// withdrawal semantics without ever moving its attempt back into the queue.
pub(crate) fn revoked_chats(tx: &Transaction<'_>) -> AppResult<std::collections::HashSet<String>> {
    Ok(waiting(tx, Scope::InterruptedChat)?.into_iter().collect())
}

pub(crate) fn recover(tx: &Transaction<'_>) -> AppResult<()> {
    cancel(tx, Scope::Recovery).map(|_| ())
}

// An executor may also have chat, background or derived tasks outside the
// visible project queue. Do not terminate the request shared with siblings.
pub(crate) fn cancel_assigned(tx: &Transaction<'_>, group: &str, agent: &str) -> AppResult<()> {
    let ids = tx
        .prepare(
            "SELECT id FROM task_runs WHERE group_id=?1 AND agent_member_id=?2
             AND status='queued' ORDER BY created_at,rowid",
        )
        .and_then(|mut stmt| {
            stmt.query_map([group, agent], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|e| e.to_string())?;
    for id in ids {
        // A cancellation may already have retired a related review. Never
        // follow a stale output link to another run's streaming message.
        let safe: Option<bool> = tx
            .query_row(
                "SELECT t.output_message_id IS NULL OR EXISTS(
                 SELECT 1 FROM messages m WHERE m.id=t.output_message_id
                   AND m.group_id=t.group_id AND m.sender_member_id=t.agent_member_id
                   AND m.parent_run_id=t.id)
             FROM task_runs t WHERE t.id=?1 AND t.group_id=?2 AND t.agent_member_id=?3
               AND t.status='queued'",
                [&id, group, agent],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match safe {
            None => continue,
            Some(false) => return Err("等待任务的输出归属错误。".into()),
            Some(true) => super::cancel_waiting(tx, &id)?,
        }
        if rework::is_review(tx, &id)? {
            hand_back_review(tx, &id)?;
        }
    }
    Ok(())
}

// A queued review cannot report a verdict once its reviewer leaves. Preserve
// the original delivery for a human unless a live review still owns it.
fn hand_back_review(tx: &Transaction<'_>, id: &str) -> AppResult<()> {
    let parent: Option<String> = tx
        .query_row(
            "SELECT p.id FROM task_runs t JOIN task_runs p ON p.id=t.parent_run_id
           AND p.group_id=t.group_id AND p.output_message_id=t.root_message_id
           AND p.depth+1=t.depth AND p.reviewer_member_id=t.agent_member_id
         WHERE t.id=?1 AND p.status='awaiting_review' AND p.review_status='pending'
           AND NOT EXISTS(SELECT 1 FROM task_runs other
               JOIN run_events e ON e.run_id=other.id AND e.kind='review_request'
               WHERE other.parent_run_id=p.id AND other.group_id=p.group_id
                 AND other.agent_member_id=t.agent_member_id
                 AND other.status IN ('queued','running'))",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(parent) = parent {
        let reason = "审查成员已移除，请人工处理。";
        rework::manual(tx, &parent, reason)?;
        let manual: bool = tx
            .query_row(
                "SELECT reviewer_member_id IS NULL AND error_message IS ?2
             FROM task_runs WHERE id=?1",
                [&parent, reason],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !manual {
            return Err("未能转交人工审查。".into());
        }
    }
    Ok(())
}
