//! Legacy chat controls operate on real direct dispatches, which do not
//! carry a project queue's user_dispatch event.
use super::{cancel, db, human_review, retry, Error};
use crate::groups::dispatch;
use rusqlite::Connection;
use tempfile::NamedTempFile;

fn direct() -> (NamedTempFile, Connection, String) {
    let file = NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let mut c = db::open_db(file.path()).unwrap();
    c.execute_batch(
        "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES
            ('alice','alice','!',1,0),('bob','bob','!',1,0),('creator','creator','!',1,0);
         INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,group_kind,created_at)
            VALUES('chat','Chat','','owner','bot','chat',1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
            VALUES ('owner','chat','user','Owner','','',1,'creator'),
                   ('a','chat','user','Alice','','',1,'alice'),
                   ('b','chat','user','Bob','','',1,'bob'),
                   ('bot','chat','chatbot','Bot','','',1,NULL);",
    ).unwrap();
    let result = dispatch::send(
        &mut c,
        "chat",
        "a",
        "@Bot task".into(),
        &["bot".into()],
        Some("alice"),
    )
    .unwrap()
    .result;
    let [run]: [String; 1] = result.run_ids.try_into().unwrap();
    assert!(!db::is_ordinary_run(&c, &run).unwrap());
    (file, c, run)
}

fn count(c: &Connection) -> (i64, i64) {
    c.query_row(
        "SELECT (SELECT count(*) FROM task_runs),(SELECT count(*) FROM run_events)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .unwrap()
}

fn forbidden<T>(result: Result<T, Error>) -> bool {
    matches!(result, Err(Error::Forbidden(_)))
}

#[test]
fn another_chat_member_cannot_stop_or_retry_the_request() {
    let (_file, mut c, run) = direct();
    c.execute("UPDATE task_runs SET status='running' WHERE id=?1", [&run])
        .unwrap();
    let before = count(&c);
    let stopped = cancel(&mut c, Some("bob"), &run);
    let retried = retry(&mut c, Some("bob"), &run);
    assert_eq!(count(&c), before);
    assert_eq!(db::get_runs(&c, "chat").unwrap()[0].status, "running");
    assert!(forbidden(stopped) && forbidden(retried));
    assert!(cancel(&mut c, Some("alice"), &run).unwrap().is_some());
    let (next, _) = retry(&mut c, Some("alice"), &run).unwrap().unwrap();
    assert!(forbidden(cancel(&mut c, Some("bob"), &next)));
    assert!(cancel(&mut c, Some("alice"), &next).unwrap().is_some());
}

#[test]
fn only_sender_or_manager_can_decide_a_pending_chat_review() {
    let (_file, mut c, run) = direct();
    c.execute(
        "UPDATE task_runs SET status='awaiting_review',review_status='pending' WHERE id=?1",
        [&run],
    )
    .unwrap();
    let before = count(&c);
    let approved = human_review(&mut c, "bob", &run, "approved");
    let rejected = human_review(&mut c, "bob", &run, "rejected");
    let task = &db::get_runs(&c, "chat").unwrap()[0];
    assert_eq!(task.status, "awaiting_review");
    assert_eq!(task.review_status.as_deref(), Some("pending"));
    assert_eq!(count(&c), before);
    assert!(forbidden(approved) && forbidden(rejected));
    assert!(human_review(&mut c, "alice", &run, "approved").unwrap());
}

#[test]
fn stale_or_untrusted_chat_roots_never_delegate_control_to_a_member() {
    for change in [
        "UPDATE members SET is_active=0 WHERE id='a'",
        "UPDATE members SET roster_hidden=1 WHERE id='a'",
        "DELETE FROM users WHERE id='alice'",
        "UPDATE messages SET status='streaming' WHERE group_id='chat'",
        "UPDATE messages SET parent_run_id='prior' WHERE group_id='chat'",
        "UPDATE messages SET sender_member_id='bot' WHERE group_id='chat'",
        "UPDATE messages SET group_id='seed-group-ohmyworkpanel' WHERE group_id='chat'",
        "UPDATE task_runs SET agent_member_id='a' WHERE group_id='chat'",
        "UPDATE task_runs SET depth=1 WHERE group_id='chat'",
        "UPDATE task_runs SET parent_run_id='prior' WHERE group_id='chat'",
        "UPDATE groups SET group_kind='project' WHERE id='chat'",
    ] {
        // Persist each malformed fixture independently to exercise the same
        // top-level IMMEDIATE transaction as the HTTP controls.
        let (_case, mut fixture, id) = direct();
        fixture.execute(change, []).unwrap();
        let before = count(&fixture);
        assert!(
            forbidden(cancel(&mut fixture, Some("alice"), &id)),
            "{change}"
        );
        assert!(
            forbidden(retry(&mut fixture, Some("alice"), &id)),
            "{change}"
        );
        assert!(
            forbidden(human_review(&mut fixture, "alice", &id, "approved")),
            "{change}"
        );
        assert_eq!(count(&fixture), before);
    }
}

#[test]
fn background_controls_remain_available_to_creator_admin_and_desktop() {
    let (_file, mut c, run) = direct();
    c.execute("UPDATE groups SET group_kind='project' WHERE id='chat'", [])
        .unwrap();
    assert!(cancel(&mut c, Some("creator"), &run).unwrap().is_some());
    let (next, _) = retry(&mut c, Some("seed-user-root"), &run)
        .unwrap()
        .unwrap();
    assert!(cancel(&mut c, None, &next).unwrap().is_some());
}

#[test]
fn restart_without_dispatch_marker_preserves_chat_and_requires_explicit_retry() {
    let (file, mut c, run) = direct();
    c.execute(
        "INSERT INTO messages VALUES('partial','chat','bot',?1,'already generated','streaming',5)",
        [&run],
    )
    .unwrap();
    c.execute("UPDATE task_runs SET started_at=4,status='running',output_message_id='partial' WHERE id=?1",[&run]).unwrap();
    let queued = dispatch::send(
        &mut c,
        "chat",
        "a",
        "@Bot waiting".into(),
        &["bot".into()],
        Some("alice"),
    )
    .unwrap()
    .result
    .run_ids[0]
        .clone();
    drop(c);
    for _ in 0..2 {
        db::init_db(file.path()).unwrap();
        let c = db::open_db(file.path()).unwrap();
        let rows = db::get_runs(&c, "chat").unwrap();
        let old = rows.iter().find(|r| r.id == run).unwrap();
        assert_eq!(old.status, "interrupted");
        assert_eq!(old.output_message_id.as_deref(), Some("partial"));
        assert_eq!(old.started_at, Some(4));
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|r| r.id == queued && r.status == "queued"));
        let saved:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE id='partial' AND status='interrupted'
            AND content='already generated') AND (SELECT count(*) FROM run_events WHERE run_id=?1 AND kind='interrupted')=1",
            [&run],|r|r.get(0)).unwrap();
        assert!(saved);
    }
    let mut c = db::open_db(file.path()).unwrap();
    assert!(forbidden(retry(&mut c, Some("bob"), &run)));
    let (next, _) = retry(&mut c, Some("alice"), &run).unwrap().unwrap();
    assert_ne!(next, run);
    assert!(db::get_runs(&c, "chat")
        .unwrap()
        .iter()
        .any(|r| r.id == next && r.status == "queued"));
}

#[test]
fn revoked_chat_recovery_cannot_cancel_a_different_groups_archived_output() {
    let (file, c, run) = direct();
    c.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,group_kind,created_at,archived)
            VALUES('history','History','','former','chat',1,1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
            VALUES('old-bot','history','chatbot','Former','','',1);
         INSERT INTO messages VALUES('foreign','history','old-bot',NULL,'original','streaming',1);
         UPDATE members SET is_active=0 WHERE id='a';",
    )
    .unwrap();
    c.execute(
        "UPDATE task_runs SET status='running',output_message_id='foreign' WHERE id=?1",
        [&run],
    )
    .unwrap();
    drop(c);
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    assert_eq!(db::get_runs(&c, "chat").unwrap()[0].status, "cancelled");
    let status: String = c
        .query_row("SELECT status FROM messages WHERE id='foreign'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(status, "streaming");
}
