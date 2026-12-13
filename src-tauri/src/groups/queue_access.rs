//! Resolve the caller and the task's original requester inside the same write
//! transaction as the decision. Legacy run endpoints use this boundary too.
use super::{
    guide_access,
    queue::{self, QueueAction},
};
use crate::{
    db::{self, CancelRunInfo},
    models::ChatEvent,
    scheduler::{self, SchedulerState},
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

#[derive(Debug)]
pub(crate) enum Error {
    Forbidden(String),
    Invalid(String),
    Missing(String),
    Storage(String),
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

impl From<String> for Error {
    fn from(error: String) -> Self {
        Self::Storage(error)
    }
}

impl From<Error> for String {
    fn from(error: Error) -> Self {
        match error {
            Error::Forbidden(e) | Error::Invalid(e) | Error::Missing(e) | Error::Storage(e) => e,
        }
    }
}

// None is only passed by the local desktop. For Web, the creator is the
// active human owner, not the Agent selected to administer the group.
fn manager(conn: &Connection, group: &str, user: Option<&str>) -> Result<bool, Error> {
    guide_access::require_visible(conn, group).map_err(Error::Forbidden)?;
    let archived: bool = conn
        .query_row(
            "SELECT COALESCE(archived,0) FROM groups WHERE id=?1",
            [group],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| Error::Missing("找不到群组。".into()))?;
    let all = match user {
        None => true,
        Some(user) if crate::auth::account_blocked(conn, user)? => {
            return Err(Error::Forbidden("无权访问该群组。".into()));
        }
        Some(user) if db::is_admin_user(conn, user)? => true,
        Some(user) => conn
            .query_row(
                "SELECT m.id=g.owner_member_id FROM members m JOIN groups g ON g.id=m.group_id
             WHERE m.group_id=?1 AND m.auth_user_id=?2 AND m.kind='user'
               AND m.is_active=1 AND m.roster_hidden=0
             ORDER BY m.id=g.owner_member_id DESC LIMIT 1",
                params![group, user],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::Forbidden("无权访问该群组。".into()))?,
    };
    if archived {
        return Err(Error::Forbidden(db::ARCHIVED_WORK.into()));
    }
    Ok(all)
}

fn require_requester(
    conn: &Connection,
    group: &str,
    user: Option<&str>,
    run: &str,
) -> Result<(), Error> {
    let requester = queue::requester(conn, run).map_err(Error::Forbidden)?;
    let belongs: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM members WHERE group_id=?1 AND id=?2
           AND auth_user_id=?3 AND kind='user' AND is_active=1 AND roster_hidden=0)",
        params![group, requester, user],
        |r| r.get(0),
    )?;
    if !belongs {
        return Err(Error::Forbidden("只能处理自己发起的任务。".into()));
    }
    Ok(())
}

// Validate the actual replacement recorded by the queue, after authorization
// and before the transaction publishes the new attempt or resolves its parent.
fn preflight_run(c: &Connection, run: &str, web: bool) -> Result<(), Error> {
    let agent: String = c.query_row(
        "SELECT agent_member_id FROM task_runs WHERE id=?1",
        [run],
        |row| row.get(0),
    )?;
    crate::agents::availability::preflight(c, &agent, web).map_err(|e| {
        if e == db::UNAVAILABLE {
            Error::Invalid(e)
        } else {
            Error::Storage(e)
        }
    })
}

pub(crate) fn act(
    conn: &mut Connection,
    user: Option<&str>,
    action: &QueueAction,
) -> Result<Option<String>, Error> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let group = &action.group_id;
    let all = manager(&tx, group, user)?;
    if matches!(action.action.as_str(), "collab_retry" | "collab_end") {
        // Chat and guide requests also carry authenticated grants. Their
        // source need not be a project queue task with a user_dispatch event.
        let run = action
            .run_id
            .as_deref()
            .ok_or_else(|| Error::Invalid("缺少原始任务。".into()))?;
        // An administrator without a local human membership is represented
        // by the recipient Agent on forwarded questions. That synthetic sender
        // confers no personal permission on another group member.
        let requester: Option<Option<String>> = tx
            .query_row(
                "SELECT CASE WHEN u.kind='user' THEN u.auth_user_id END FROM task_runs t
               JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
               JOIN members u ON u.id=m.sender_member_id AND u.group_id=t.group_id
              WHERE t.id=?1 AND t.group_id=?2 AND t.parent_run_id IS NULL AND t.depth=0
                AND m.parent_run_id IS NULL AND u.is_active=1 AND u.roster_hidden=0
                AND ((u.kind='user' AND u.auth_user_id IS NOT NULL) OR
                    (u.kind IN ('agent','chatbot') AND u.id=t.agent_member_id AND EXISTS(
                      SELECT 1 FROM run_events WHERE run_id=t.id AND kind='collab_request')))
                AND EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='collab_sent')",
                params![run, group],
                |r| r.get(0),
            )
            .optional()?;
        let actor = requester.ok_or_else(|| Error::Missing("找不到本群协作请求。".into()))?;
        if !all && (actor.is_none() || user != actor.as_deref()) {
            return Err(Error::Forbidden("只能处理自己发起的协作请求。".into()));
        }
        super::collaboration::decide(&tx, action, user.is_some()).map_err(Error::Invalid)?;
        tx.commit()?;
        return Ok(None);
    }
    if !all && matches!(action.action.as_str(), "jump" | "reorder" | "clear") {
        return Err(Error::Forbidden(
            "仅群创建者和平台管理员可插队、重排或清空队列。".into(),
        ));
    }
    if !matches!(action.action.as_str(), "reorder" | "clear") {
        let run = action
            .run_id
            .as_deref()
            .ok_or_else(|| Error::Invalid("缺少任务。".into()))?;
        let here: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM task_runs WHERE id=?1 AND group_id=?2)",
            params![run, group],
            |r| r.get(0),
        )?;
        if !here || !db::is_ordinary_run(&tx, run)? {
            return Err(Error::Missing("找不到本群队列任务。".into()));
        }
        if crate::goals::scheduler_adapter::related(&tx, run)? {
            if !all {
                return Err(Error::Forbidden(
                    "仅群主或平台管理员可管理目标任务。".into(),
                ));
            }
            if !matches!(
                action.action.as_str(),
                "jump" | "cancel" | "continue_waiting"
            ) {
                return Err(Error::Invalid(
                    "目标任务仅能在目标页暂停、恢复或终止。".into(),
                ));
            }
        }
        if !matches!(
            action.action.as_str(),
            "jump" | "cancel" | "continue_waiting"
        ) && super::collaboration::isolated(&tx, run)?
        {
            return Err(Error::Invalid(
                "跨群协作不允许修改指令、暂停、转派或重试。".into(),
            ));
        }
        if !all {
            require_requester(&tx, group, user, run)?;
        }
    }
    if action.action == "allow_conflict" && !super::rules::creator(&tx, group, user)? {
        return Err(Error::Forbidden("仅群创建者能单次放行。".into()));
    }
    let result = match action.action.as_str() {
        "allow_conflict" | "revise_conflict" | "cancel_conflict" => {
            super::rule_conflicts::decide(&tx, user, action).map_err(Error::Invalid)?
        }
        "pause" | "append" | "continue_waiting" => {
            super::run_control::apply(&tx, action).map_err(Error::Invalid)?;
            None
        }
        _ => queue::apply(&tx, action).map_err(Error::Invalid)?,
    };
    if let Some(id) = result.as_deref() {
        preflight_run(&tx, id, user.is_some())?;
    } else if matches!(action.action.as_str(), "jump" | "append") {
        preflight_run(
            &tx,
            action
                .run_id
                .as_deref()
                .ok_or_else(|| Error::Invalid("缺少任务。".into()))?,
            user.is_some(),
        )?;
    }
    tx.commit()?;
    Ok(result)
}

// Chat dispatches predate the project queue and have no user_dispatch
// marker. Only a direct run and its completed, same-group human root can
// establish ownership. A background task never inherits it by group access.
fn require_chat_requester(conn: &Connection, run: &str, user: Option<&str>) -> Result<(), Error> {
    let owns: bool = conn.query_row(
        "SELECT EXISTS(
           SELECT 1 FROM task_runs t
           JOIN groups g ON g.id=t.group_id AND g.group_kind='chat'
           JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
           JOIN members sender ON sender.id=m.sender_member_id AND sender.group_id=t.group_id
           JOIN users u ON u.id=sender.auth_user_id
           JOIN members agent ON agent.id=t.agent_member_id AND agent.group_id=t.group_id
           WHERE t.id=?1 AND t.parent_run_id IS NULL AND t.depth=0
             AND m.parent_run_id IS NULL AND m.status='completed'
             AND sender.kind='user' AND sender.is_active=1 AND sender.roster_hidden=0
             AND u.id=?2 AND agent.kind IN ('agent','chatbot'))",
        params![run, user],
        |row| row.get(0),
    )?;
    if !owns {
        return Err(Error::Forbidden("只能处理自己发起的任务。".into()));
    }
    Ok(())
}

// Shared by the inbox projection and the actual queue decision. The latter
// always repeats this check with the write lock held.
pub(crate) fn authorize_run(
    tx: &Connection,
    group: &str,
    user: Option<&str>,
    run: &str,
) -> Result<bool, Error> {
    let all = manager(tx, group, user)?;
    let ordinary = db::is_ordinary_run(tx, run)?;
    if !all && crate::goals::scheduler_adapter::related(tx, run)? {
        return Err(Error::Forbidden(
            "仅群主或平台管理员可管理目标任务。".into(),
        ));
    }
    if !all {
        if ordinary {
            require_requester(tx, group, user, run)?;
        } else {
            require_chat_requester(tx, run, user)?;
        }
    }
    Ok(ordinary)
}

fn legacy<T>(
    conn: &mut Connection,
    user: Option<&str>,
    run: &str,
    change: impl FnOnce(&Connection, String, bool, &str) -> Result<Option<T>, Error>,
) -> Result<Option<T>, Error> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let row: Option<(String, String)> = tx
        .query_row(
            "SELECT group_id,status FROM task_runs WHERE id=?1",
            [run],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((group, status)) = row else {
        return if user.is_some() {
            Err(Error::Missing("找不到任务。".into()))
        } else {
            Ok(None)
        };
    };
    let ordinary = authorize_run(&tx, &group, user, run)?;
    let result = change(&tx, group, ordinary, &status)?;
    tx.commit()?;
    Ok(result)
}

pub(crate) fn human_review(
    conn: &mut Connection,
    user: &str,
    run: &str,
    decision: &str,
) -> Result<bool, Error> {
    // A human review can release a blocked review task. Authorize it under
    // the same write lock as a direct decision on that queue entry.
    legacy(conn, Some(user), run, |tx, _, _, _| {
        Ok(Some(super::completion::human_review_in_tx(
            tx, run, decision,
        )?))
    })
    .map(|changed| changed.unwrap_or(false))
}

pub(crate) fn retry(
    conn: &mut Connection,
    user: Option<&str>,
    run: &str,
) -> Result<Option<(String, String)>, Error> {
    legacy(conn, user, run, |tx, group, ordinary, _| {
        if !ordinary {
            let created = db::retry_run_in_tx(tx, run).map_err(|e| {
                if e == db::UNAVAILABLE {
                    Error::Invalid(e)
                } else {
                    Error::Storage(e)
                }
            })?;
            if let Some((id, _)) = &created {
                preflight_run(tx, id, user.is_some())?;
            }
            return Ok(created);
        }
        let input = QueueAction {
            group_id: group.clone(),
            action: "retry".into(),
            run_id: Some(run.into()),
            ..Default::default()
        };
        let id = queue::apply(tx, &input)
            .map_err(Error::Invalid)?
            .ok_or_else(|| Error::Invalid("任务不在待决队列。".into()))?;
        preflight_run(tx, &id, user.is_some())?;
        Ok(Some((id, group)))
    })
}

pub(crate) fn cancel(
    conn: &mut Connection,
    user: Option<&str>,
    run: &str,
) -> Result<Option<CancelRunInfo>, Error> {
    legacy(conn, user, run, |tx, group, ordinary, status| {
        if !ordinary || status != "queued" {
            return Ok(db::cancel_run_in_tx(tx, run)?);
        }
        let input = QueueAction {
            group_id: group.clone(),
            action: "cancel".into(),
            run_id: Some(run.into()),
            ..Default::default()
        };
        queue::apply(tx, &input).map_err(Error::Invalid)?;
        Ok(Some(CancelRunInfo {
            group_id: group,
            output_message_id: None,
        }))
    })
}

pub(crate) fn after_action(state: SchedulerState, action: QueueAction) {
    // Signal the interrupted attempt only after SQLite commits. A rollback
    // must not stop an executor, and a later attempt will have its own id.
    if action.action == "pause" {
        if let Some(id) = action.run_id {
            let tokens = state
                .cancellations
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(token) = tokens.get(&id) {
                token.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
    }
    refresh(state, action.group_id);
}

pub(crate) fn refresh(state: SchedulerState, group: String) {
    scheduler::emit(&state, ChatEvent::bare("refresh", &group));
    scheduler::schedule_group(state, group);
}

#[cfg(test)]
mod chat;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::guide::GROUP;

    #[test]
    fn desktop_queue_and_legacy_controls_obey_first_run_visibility() {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        let owner = db::get_group(&conn, GROUP).unwrap().owner_member_id;
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
             VALUES('task',?1,?2,'test','completed',1)",
            [GROUP, &owner],
        )
        .unwrap();
        let run = db::create_task_run(&conn, GROUP, "task", "seed-member-codex", None, 0).unwrap();
        db::insert_run_event(&conn, &run, "user_dispatch", "{}").unwrap();
        db::set_setting_str(&conn, "desktop_guide_access", "empty").unwrap();
        let clear = QueueAction {
            group_id: GROUP.into(),
            action: "clear".into(),
            ..Default::default()
        };
        assert!(matches!(
            act(&mut conn, None, &clear),
            Err(Error::Forbidden(_))
        ));
        assert!(matches!(
            cancel(&mut conn, None, &run),
            Err(Error::Forbidden(_))
        ));
        assert!(matches!(
            retry(&mut conn, None, &run),
            Err(Error::Forbidden(_))
        ));
        db::set_setting_str(&conn, "desktop_guide_access", "project").unwrap();
        assert_eq!(db::get_runs(&conn, GROUP).unwrap()[0].status, "queued");
    }
}
