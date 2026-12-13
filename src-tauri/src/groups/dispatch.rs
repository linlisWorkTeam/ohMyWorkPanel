//! A user message and all of its queue entries have one commit point.
//! Only after commit may a transport notify clients or wake the scheduler.
use crate::db;
use crate::models::{Message, SendResult};
use crate::{release_drain, workflow};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

#[derive(Debug)]
pub(crate) enum SendError {
    Invalid(String),
    Denied(String),
    Missing(String),
    Storage(String),
}

impl SendError {
    pub(super) fn target(error: String) -> Self {
        if error == crate::adapters::RETIRED || error == db::UNAVAILABLE {
            Self::Invalid(error)
        } else {
            Self::Storage(error)
        }
    }
}

impl From<rusqlite::Error> for SendError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.to_string())
    }
}

#[derive(Debug)]
pub(crate) struct Dispatch {
    pub result: SendResult,
    pub slash_reply_id: Option<String>,
    pub drain_active: bool,
}

// Validate the original selection before filtering out human recipients.
// A stale second target must not turn a batch into a different request.
pub(super) fn require_active_mentions(
    c: &Connection,
    group: &str,
    mentions: &[String],
) -> Result<(), SendError> {
    if mentions.is_empty() {
        return Ok(());
    }
    let mut visible = c.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM members WHERE group_id=?1 AND id=?2
            AND is_active=1 AND roster_hidden=0)",
    )?;
    for id in mentions {
        if !visible.query_row(params![group, id], |r| r.get::<_, bool>(0))? {
            return Err(SendError::Invalid(
                "提及的成员已不可用，请重新选择。".into(),
            ));
        }
        if super::retirement::pending(c, id).map_err(SendError::Storage)? {
            return Err(SendError::Invalid(super::retirement::RETIRING.into()));
        }
    }
    Ok(())
}

fn insert_message(
    tx: &Transaction<'_>,
    group_id: &str,
    sender: &str,
    content: String,
) -> Result<Message, SendError> {
    let message = Message {
        id: db::id(),
        group_id: group_id.to_string(),
        sender_member_id: sender.to_string(),
        parent_run_id: None,
        content,
        status: "completed".into(),
        created_at: db::now(),
        has_thinking: false,
        has_artifact: false,
    };
    tx.execute(
        "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
         VALUES(?1,?2,?3,NULL,?4,?5,?6)",
        params![
            message.id,
            group_id,
            sender,
            message.content,
            message.status,
            message.created_at
        ],
    )?;
    Ok(message)
}

// Older clients send the retired command through ordinary chat. Only
// inspect the first token of the request, never the quoted message itself.
pub(super) fn reject_retired_command(content: &str) -> Result<(), SendError> {
    let text = content.trim_start();
    let body = if super::conversation::quote_id(text).is_some() {
        text.split_once('\n').map_or("", |(_, body)| body)
    } else {
        text
    };
    if body.split_whitespace().next() == Some("/market") {
        return Err(SendError::Invalid("该命令已停用。".into()));
    }
    Ok(())
}

pub(crate) fn send(
    conn: &mut Connection,
    group_id: &str,
    sender: &str,
    content: String,
    mentions: &[String],
    web_user: Option<&str>,
) -> Result<Dispatch, SendError> {
    send_using(
        conn,
        group_id,
        sender,
        content,
        mentions,
        web_user,
        crate::agents::availability::preflight,
    )
}

// Protocol fixtures supply their own CLI replies. Keep real credentials,
// authorization and dispatch checks and replace only installation lookup.
#[cfg(test)]
pub(crate) fn send_with_fixture_cli(
    conn: &mut Connection,
    group_id: &str,
    sender: &str,
    content: String,
    mentions: &[String],
    web_user: Option<&str>,
) -> Result<Dispatch, SendError> {
    send_using(
        conn,
        group_id,
        sender,
        content,
        mentions,
        web_user,
        crate::agents::availability::fixture_cli,
    )
}

type InstallationCheck = fn(&Connection, &str, bool) -> db::AppResult<()>;

fn send_using(
    conn: &mut Connection,
    group_id: &str,
    sender: &str,
    content: String,
    mentions: &[String],
    web_user: Option<&str>,
    installed: InstallationCheck,
) -> Result<Dispatch, SendError> {
    // Serialize writers before reading membership, the default responder or
    // queue state. Concurrent messages can never interleave their run rows.
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let sent = send_in_tx(
        installed, &tx, group_id, sender, content, mentions, web_user,
    )?;
    tx.commit()?;
    Ok(sent)
}

// Resuming a private request must remove the saved copy at the exact
// same commit point as the message, mentions and all ordered tasks.
pub(super) fn send_in_tx(
    installed: InstallationCheck,
    tx: &Transaction<'_>,
    group_id: &str,
    sender: &str,
    content: String,
    mentions: &[String],
    web_user: Option<&str>,
) -> Result<Dispatch, SendError> {
    use SendError::{Denied, Invalid, Missing, Storage};
    if content.trim().is_empty() {
        return Err(Invalid("消息不能为空。".into()));
    }
    if let Some(user) = web_user {
        db::require_group_access(tx, user, group_id).map_err(Denied)?;
    }
    let (sender_kind, auth_user): (String, Option<String>) = tx
        .query_row(
            "SELECT kind,auth_user_id FROM members WHERE id=?1 AND group_id=?2 AND is_active=1",
            params![sender, group_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| Denied("发送者不属于该群或已被移除。".into()))?;
    if let Some(user) = web_user {
        if auth_user.as_deref() != Some(user) && !db::is_admin_user(tx, user).map_err(Storage)? {
            return Err(Denied("只能以本人成员身份发言".into()));
        }
    }
    let group = db::get_group(tx, group_id).map_err(Missing)?;
    if group.archived {
        return Err(Denied("本群已归档，仅可查看历史。".into()));
    }
    let actor = web_user.unwrap_or("seed-user-root");
    // Existing Web administrators may relay a member's ordinary message.
    // Only the authenticated speaker can open or advance a clarification.
    if web_user.is_none()
        && group.group_kind == "project"
        && sender_kind == "user"
        && auth_user
            .as_deref()
            .is_some_and(|user| !user.is_empty() && user != actor)
    {
        return Err(Denied("只能以本人成员身份发言".into()));
    }
    require_active_mentions(tx, group_id, mentions)?;
    reject_retired_command(&content)?;
    let message = insert_message(tx, group_id, sender, content)?;
    for mentioned in mentions {
        tx.execute(
            "INSERT INTO mentions(message_id,member_id)
             SELECT ?1,id FROM members WHERE id=?2 AND group_id=?3
             ON CONFLICT(message_id,member_id) DO NOTHING",
            params![message.id, mentioned, group_id],
        )?;
    }

    let drain_active = release_drain::is_enabled(tx).map_err(Storage)?;
    let mut slash_reply_id = None;
    let mut run_ids = Vec::new();
    let admin = group.admin_member_id.as_deref();
    if let Some(text) = workflow::try_slash_command(
        tx,
        group_id,
        &group.group_kind,
        &sender_kind,
        &message.content,
        sender,
        web_user,
    )
    .map_err(Invalid)?
    {
        slash_reply_id = Some(insert_message(tx, group_id, admin.unwrap_or(sender), text)?.id);
    } else if !drain_active {
        // Explicit mentions of only humans must not fall back to the administrator.
        let targets = db::resolve_target_agent_ids(tx, group_id, admin, mentions)
            .map_err(SendError::target)?;
        let planning = targets.len() == 1
            && admin == Some(&targets[0])
            && auth_user.as_deref() == Some(actor)
            && mentions.iter().all(|id| Some(id.as_str()) == admin);
        let knowledge = group.group_kind == "project"
            && !group.is_system
            && sender_kind == "user"
            && targets.len() == 1
            && admin == Some(&targets[0])
            && mentions.len() <= 1
            && mentions.iter().all(|id| Some(id.as_str()) == admin)
            && super::knowledge::requested(&message.content);
        let mut version = None;
        for agent_id in targets {
            if workflow::ask_allows_agent_run(tx, group_id, sender, &agent_id, mentions, false)
                .map_err(Storage)?
            {
                installed(tx, &agent_id, web_user.is_some()).map_err(SendError::target)?;
                // Only actual runs need a version. Human-only messages, Ask
                // suppression, slash replies and release drain keep working.
                if group.group_kind == "project" && !group.is_system && version.is_none() {
                    workflow::versions::ensure_initial(tx, group_id).map_err(Storage)?;
                    let current = workflow::versions::current(tx, group_id)
                        .map_err(Invalid)?
                        .ok_or_else(|| {
                            Invalid("当前项目没有活动版本，请先创建新版本，再发送需求。".into())
                        })?;
                    version = Some(current);
                }
                let run = db::create_task_run(tx, group_id, &message.id, &agent_id, None, 0)
                    .map_err(SendError::target)?;
                if let Some(user) = web_user {
                    super::personal_runs::record(tx, user, &message, &run, &agent_id)
                        .map_err(Storage)?;
                } else if sender_kind == "user" {
                    // The local operator can represent a legacy unlinked seat.
                    // Keep this separate from authenticated Web history grants.
                    let proof = serde_json::json!({"user":actor,"run":run,"group":group_id,
                        "agent":agent_id,"root":message.id,"sender":sender});
                    let _ = db::insert_run_event(tx, &run, "monitor_desktop", &proof.to_string());
                }
                if let Some(version_id) = &version {
                    super::version_binding::bind(tx, &run, version_id).map_err(Storage)?;
                }
                if sender_kind == "user" && group.group_kind == "project" {
                    db::insert_run_event(tx, &run, "user_dispatch", "{}").map_err(Storage)?;
                    if knowledge {
                        super::knowledge::capture(tx, &run, web_user).map_err(Invalid)?;
                        run_ids.push(run);
                        continue;
                    }
                    if planning && version.is_some() {
                        workflow::ask::pin(tx, &run).map_err(Storage)?;
                        if mentions.len() <= 1
                            && crate::goals::scheduler_adapter::intervention::eligible(
                                &message.content,
                            )
                            && !workflow::ask::followup(tx, &run).map_err(Storage)?
                            && crate::goals::service::can_manage_conn(tx, actor, group_id)
                                .map_err(Storage)?
                        {
                            crate::goals::changes::capture(tx, &run, web_user).map_err(Storage)?;
                        }
                    }
                    if version.is_some() && auth_user.as_deref() == Some(actor) {
                        if mentions.len() <= 1 && mentions.iter().all(|id| id == &agent_id) {
                            super::knowledge::lookup::grant(tx, &run, web_user).map_err(Storage)?;
                        }
                        super::git_actions::grant(tx, &run, web_user).map_err(Storage)?;
                    }
                }
                if sender_kind == "user" && auth_user.as_deref() == Some(actor) {
                    super::collaboration::grant(tx, &run, web_user).map_err(Storage)?;
                }
                run_ids.push(run);
            }
        }
    }
    Ok(Dispatch {
        result: SendResult { message, run_ids },
        slash_reply_id,
        drain_active,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
             VALUES ('g','Group','','owner','codex',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at)
             VALUES ('owner','g','user','Owner','#000','',1,1),
                    ('guest','g','user','Guest','#000','',1,2),
                    ('codex','g','agent','Codex','#000','',1,3),
                    ('claude','g','agent','Claude Code','#000','',1,4),
                    ('removed','g','agent','Removed','#000','',0,5);
             INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
             VALUES ('codex','mock','ready',1), ('claude','mock','ready',1);",
        ).unwrap();
        (file, conn)
    }

    fn post(conn: &mut Connection, sender: &str, text: &str, mentions: &[&str]) -> Dispatch {
        let ids: Vec<_> = mentions.iter().map(|id| id.to_string()).collect();
        send(conn, "g", sender, text.into(), &ids, None).unwrap()
    }

    fn queued(conn: &Connection, message: &Message) -> Vec<String> {
        conn.prepare(
            "SELECT agent_member_id FROM task_runs
             WHERE root_message_id=?1 AND status='queued' AND parent_run_id IS NULL ORDER BY rowid",
        )
        .unwrap()
        .query_map([&message.id], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
    }

    #[test]
    fn retired_command_never_becomes_a_message_or_model_request() {
        let (_file, mut conn) = setup();
        conn.execute(
            "UPDATE members SET auth_user_id='seed-user-root' WHERE id='owner'",
            [],
        )
        .unwrap();
        for kind in ["project", "chat"] {
            conn.execute("UPDATE groups SET group_kind=?1 WHERE id='g'", [kind])
                .unwrap();
            for (actor, text) in [
                (None, "/market"),
                (None, "   /market  plan\nnext "),
                (Some("seed-user-root"), "[引用消息 q]\n/market"),
                (
                    Some("seed-user-root"),
                    "  [引用消息 q]\r\n\t/market\t--draft",
                ),
            ] {
                let result = send(
                    &mut conn,
                    "g",
                    "owner",
                    text.into(),
                    &["claude".into()],
                    actor,
                );
                assert!(
                    matches!(result, Err(SendError::Invalid(ref reason)) if reason == "该命令已停用。"),
                    "{kind}: {result:?}"
                );
            }
        }
        let counts: (i64, i64, i64, i64) = conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM messages WHERE group_id='g'),
                    (SELECT COUNT(*) FROM mentions),
                    (SELECT COUNT(*) FROM task_runs WHERE group_id='g'),
                    (SELECT COUNT(*) FROM run_events)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(counts, (0, 0, 0, 0));
    }

    #[test]
    fn retired_command_does_not_match_paths_or_discussion() {
        let (_file, mut conn) = setup();
        for text in [
            "解释 /market 命令",
            "/marketplace",
            "/market/docs",
            "/market.md",
            "/MARKET",
            "[引用消息 q]\n请检查 /market",
            "第一段\n/market",
        ] {
            let sent = post(&mut conn, "owner", text, &["claude"]);
            assert_eq!(sent.result.message.content, text);
            assert_eq!(queued(&conn, &sent.result.message), ["claude"]);
        }
    }

    #[test]
    fn availability_gate_rejects_mixed_and_default_requests_atomically_and_keeps_history() {
        let (_file, mut c) = setup();
        let run = post(&mut c, "owner", "history", &["codex"])
            .result
            .run_ids
            .remove(0);
        c.execute_batch(
            "UPDATE task_runs SET status='failed' WHERE group_id='g';
            UPDATE agent_profiles SET runtime_status='unavailable' WHERE member_id='codex'",
        )
        .unwrap();
        for list in [
            vec![],
            vec!["codex".into()],
            vec!["claude".into(), "codex".into(), "claude".into()],
        ] {
            assert!(
                matches!(send(&mut c,"g","owner","blocked".into(),&list,None),Err(SendError::Invalid(e)) if e==db::UNAVAILABLE)
            );
        }
        assert_eq!(db::retry_run(&c, &run).unwrap_err(), db::UNAVAILABLE);
        let counts:(u32,u32)=c.query_row("SELECT (SELECT COUNT(*) FROM messages WHERE group_id='g'), (SELECT COUNT(*) FROM task_runs WHERE group_id='g')",[],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
        assert_eq!(counts, (1, 1));
        assert!(post(&mut c, "owner", "human only", &["guest"])
            .result
            .run_ids
            .is_empty());
        c.execute(
            "UPDATE agent_profiles SET runtime_status='unknown' WHERE member_id='codex'",
            [],
        )
        .unwrap();
        assert_eq!(
            post(&mut c, "owner", "manual recovery", &[])
                .result
                .run_ids
                .len(),
            1
        );
    }

    #[test]
    fn stale_mentions_reject_the_entire_message_even_with_a_valid_first_target() {
        let (_file, mut c) = setup();
        c.execute("UPDATE members SET roster_hidden=1 WHERE id='codex'", [])
            .unwrap();
        for stale in ["removed", "codex", "seed-member-owner-root", "missing"] {
            for list in [
                vec!["claude".into(), stale.into()],
                vec![stale.into()],
                vec![stale.into(), "claude".into()],
            ] {
                let result = send(&mut c, "g", "owner", "must not run".into(), &list, None);
                assert!(
                    matches!(result, Err(SendError::Invalid(_))),
                    "{list:?}: {result:?}"
                );
                let counts: (u32, u32, u32) = c
                    .query_row(
                        "SELECT (SELECT COUNT(*) FROM messages WHERE group_id='g'),
                     (SELECT COUNT(*) FROM mentions),
                     (SELECT COUNT(*) FROM task_runs WHERE group_id='g')",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .unwrap();
                assert_eq!(counts, (0, 0, 0));
            }
        }
        let ok = post(&mut c, "owner", "updated", &["guest", "claude", "claude"]);
        assert_eq!(queued(&c, &ok.result.message), ["claude"]);
    }

    #[test]
    fn explicit_targets_preserve_first_mention_order_and_never_fall_back() {
        let (_file, mut conn) = setup();
        for (ids, expected, mention_count) in [
            (&[][..], &["codex"][..], 0),
            (&["claude"], &["claude"], 1),
            (&["guest"], &[], 1),
            (&["guest", "owner"], &[], 2),
            (
                &["claude", "guest", "codex", "claude"],
                &["claude", "codex"],
                3,
            ),
        ] {
            let sent = post(&mut conn, "owner", "request", ids);
            assert_eq!(queued(&conn, &sent.result.message), expected);
            assert_eq!(sent.result.run_ids.len(), expected.len());
            let mentions: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM mentions WHERE message_id=?1",
                    [&sent.result.message.id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(mentions, mention_count);
        }
    }

    #[test]
    fn simultaneous_senders_commit_whole_batches_in_message_order() {
        let (file, conn) = setup();
        let barrier = std::sync::Barrier::new(2);
        let mut writers = [
            db::open_db(file.path()).unwrap(),
            db::open_db(file.path()).unwrap(),
        ];
        std::thread::scope(|scope| {
            for (writer, sender) in writers.iter_mut().zip(["owner", "guest"]) {
                let start = &barrier;
                scope.spawn(move || {
                    start.wait();
                    let sent = post(writer, sender, "work", &["claude", "codex"]);
                    assert_eq!(sent.result.run_ids.len(), 2);
                });
            }
        });
        let rows: Vec<(String, String)> = conn.prepare(
            "SELECT m.sender_member_id,r.agent_member_id FROM task_runs r JOIN messages m ON m.id=r.root_message_id ORDER BY r.rowid",
        ).unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
            .collect::<rusqlite::Result<_>>().unwrap();
        let senders: Vec<String> = conn
            .prepare("SELECT sender_member_id FROM messages WHERE group_id='g' ORDER BY rowid")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(senders.len(), 2);
        assert_ne!(senders[0], senders[1]);
        assert_eq!(
            rows,
            vec![
                (senders[0].clone(), "claude".into()),
                (senders[0].clone(), "codex".into()),
                (senders[1].clone(), "claude".into()),
                (senders[1].clone(), "codex".into()),
            ]
        );
    }

    #[test]
    fn mention_failure_rolls_back_the_message_without_poisoning_next_send() {
        let (_file, mut conn) = setup();
        conn.execute_batch(
            "CREATE TRIGGER broken_mention BEFORE INSERT ON mentions WHEN NEW.member_id='claude'
             BEGIN SELECT RAISE(ABORT,'test mention failed'); END;",
        )
        .unwrap();
        let failed = send(
            &mut conn,
            "g",
            "owner",
            "fail".into(),
            &["codex".into(), "claude".into()],
            None,
        );
        assert!(matches!(failed,Err(SendError::Storage(e)) if e.contains("test mention failed")));
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
        let sent = post(&mut conn, "owner", "next", &["codex"]);
        assert_eq!(queued(&conn, &sent.result.message), ["codex"]);
    }

    #[test]
    fn ask_drain_and_slash_keep_messages_but_gate_dispatch() {
        let (_file, mut conn) = setup();
        workflow::ensure_workflow_tables(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO project_versions(id,group_id,name,kind,status,requester_member_id,created_at,updated_at)
             VALUES('v','g','Version','virtual','asking','owner',1,1)",
        ).unwrap();
        assert!(post(&mut conn, "guest", "chatter", &[])
            .result
            .run_ids
            .is_empty());
        assert_eq!(
            post(&mut conn, "guest", "@Codex", &["codex"])
                .result
                .run_ids
                .len(),
            1
        );
        assert_eq!(
            post(&mut conn, "owner", "answer", &[]).result.run_ids.len(),
            1
        );
        let slash = post(&mut conn, "owner", "/board", &["claude"]);
        assert!(slash.slash_reply_id.is_some() && slash.result.run_ids.is_empty());
        release_drain::set_enabled(&conn, true).unwrap();
        let paused = post(&mut conn, "owner", "during release", &["claude"]);
        assert!(paused.drain_active && paused.result.run_ids.is_empty());
        let stored: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE group_id='g'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored, 6);
    }
}
