//! Removal, claim, dispatch and recovery all operate on one temporary database.
mod disabled_account;
mod retiring;

use super::claim_next_run;
use crate::{
    db,
    groups::{admin, completion, dispatch},
};
use rusqlite::{params, Connection, TransactionBehavior};
use tempfile::NamedTempFile;

fn fixture() -> (NamedTempFile, Connection) {
    let file = NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch(
        "INSERT INTO users(id,username,password_hash,created_at,is_admin)
           VALUES ('alice','alice','!',1,0), ('bob','bob','!',1,0);
         INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,group_kind,created_at)
           VALUES ('chat','Chat','','co','ca','chat',1), ('project','Project','.','po','pa','project',1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
           VALUES ('co','chat','user','Owner','','',1,'seed-user-root'),
                  ('po','project','user','Owner','','',1,'seed-user-root'),
                  ('chat-alice','chat','user','Alice','','',1,'alice'),
                  ('chat-bob','chat','user','Bob','','',1,'bob'),
                  ('project-alice','project','user','Alice','','',1,'alice'),
                  ('project-bob','project','user','Bob','','',1,'bob'),
                  ('ca','chat','chatbot','Bot','','',1,NULL),
                  ('pa','project','agent','Agent','','',1,NULL),
                  ('pb','project','agent','Review','','',1,NULL);"
    ).unwrap();
    (file, c)
}

fn post(c: &mut Connection, group: &str, user: &str) -> String {
    let agent = if group == "project" { "pa" } else { "ca" };
    let message = dispatch::send(
        c,
        group,
        &format!("{group}-{user}"),
        "task".into(),
        &[agent.into()],
        Some(user),
    )
    .unwrap();
    let [run]: [String; 1] = message.result.run_ids.try_into().unwrap();
    run
}

fn remove(c: &mut Connection, group: &str, purge: bool) -> db::AppResult<()> {
    let member = format!("{group}-alice");
    if purge {
        return db::hard_delete_member(c, group, &member);
    }
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    admin::deactivate(&tx, group, &member)?;
    tx.commit().map_err(|e| e.to_string())
}

fn status(c: &Connection, run: &str) -> String {
    c.query_row("SELECT status FROM task_runs WHERE id=?1", [run], |row| {
        row.get(0)
    })
    .unwrap()
}

fn finish(c: &mut Connection, run: &str, text: &str) {
    c.execute(
        "UPDATE messages SET content=?1 WHERE parent_run_id=?2",
        params![text, run],
    )
    .unwrap();
    assert!(completion::finish(c, run).unwrap().is_some());
}

#[test]
fn removal_only_cancels_that_members_waiting_work_in_one_group() {
    for (group, other) in [("chat", "project"), ("project", "chat")] {
        for purge in [false, true] {
            let (file, mut c) = fixture();
            let running = post(&mut c, group, "alice");
            let (claimed, output) = claim_next_run(&mut c, group).unwrap().unwrap();
            assert_eq!(claimed, running);
            let waiting = post(&mut c, group, "alice");
            let peer = post(&mut c, group, "bob");
            let elsewhere = post(&mut c, other, "alice");
            remove(&mut c, group, purge).unwrap();
            assert_eq!(status(&c, &running), "running");
            assert_eq!(status(&c, &waiting), "cancelled", "{group}, purge={purge}");
            assert_eq!(status(&c, &peer), "queued");
            assert_eq!(status(&c, &elsewhere), "queued");
            finish(&mut c, &running, "kept");
            assert_eq!(status(&c, &running), "completed");
            assert!(c
                .query_row(
                    "SELECT content='kept' AND status='completed' FROM messages WHERE id=?1",
                    [output],
                    |r| r.get::<_, bool>(0)
                )
                .unwrap());
            drop(c);
            db::init_db(file.path()).unwrap();
            let mut c = db::open_db(file.path()).unwrap();
            assert_eq!(status(&c, &waiting), "cancelled");
            assert_eq!(claim_next_run(&mut c, group).unwrap().unwrap().0, peer);
            assert_eq!(
                c.query_row(
                    "SELECT count(*) FROM run_events WHERE run_id=?1 AND kind='cancelled'",
                    [waiting],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                1
            );
        }
    }
}

#[test]
fn queued_delegates_and_late_children_use_the_original_requester() {
    for early in [true, false] {
        let (_file, mut c) = fixture();
        let parent = post(&mut c, "project", "alice");
        claim_next_run(&mut c, "project").unwrap().unwrap();
        if early {
            remove(&mut c, "project", true).unwrap();
        }
        finish(&mut c, &parent, "kept\n!delegate @Review");
        let child: String = c
            .query_row(
                "SELECT id FROM task_runs WHERE parent_run_id=?1",
                [&parent],
                |r| r.get(0),
            )
            .unwrap();
        if !early {
            remove(&mut c, "project", false).unwrap();
            assert_eq!(status(&c, &child), "cancelled");
        }
        let peer = post(&mut c, "project", "bob");
        assert_eq!(claim_next_run(&mut c, "project").unwrap().unwrap().0, peer);
        assert_eq!(status(&c, &child), "cancelled");
        assert_eq!(status(&c, &parent), "completed");
    }
}

#[test]
fn recovery_and_late_retries_never_run_as_the_departed_chat_member() {
    let (file, mut c) = fixture();
    let old = post(&mut c, "chat", "alice");
    claim_next_run(&mut c, "chat").unwrap().unwrap();
    remove(&mut c, "chat", true).unwrap();
    assert_eq!(status(&c, &old), "running");
    drop(c);
    db::init_db(file.path()).unwrap();
    let mut c = db::open_db(file.path()).unwrap();
    assert_eq!(status(&c, &old), "cancelled");
    let (retry, _) = db::retry_run(&c, &old).unwrap().unwrap();
    let peer = post(&mut c, "chat", "bob");
    assert_eq!(claim_next_run(&mut c, "chat").unwrap().unwrap().0, peer);
    assert_eq!(status(&c, &old), "cancelled");
    assert_eq!(status(&c, &retry), "cancelled");
    assert!(!c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE parent_run_id=?1)",
            [retry],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}

#[test]
fn two_writers_either_claim_before_removal_or_cancel_without_starting() {
    for group in ["project", "chat"] {
        let (file, mut c) = fixture();
        let run = post(&mut c, group, "alice");
        let mut claimant = db::open_db(file.path()).unwrap();
        let barrier = std::sync::Barrier::new(2);
        let claimed = std::thread::scope(|workers| {
            let gate = &barrier;
            let handle = workers.spawn(move || {
                gate.wait();
                claim_next_run(&mut claimant, group).unwrap()
            });
            barrier.wait();
            remove(&mut c, group, true).unwrap();
            handle.join().unwrap()
        });
        let result:(String,i64,i64,i64)=c.query_row(
            "SELECT status, (SELECT count(*) FROM run_events WHERE kind='started' AND run_id=t.id),
                    (SELECT count(*) FROM run_events WHERE kind='cancelled' AND run_id=t.id),
                    (SELECT count(*) FROM messages WHERE parent_run_id=t.id)
             FROM task_runs t WHERE id=?1",[&run],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))
        ).unwrap();
        match claimed {
            Some((id, _)) => {
                assert_eq!(id, run);
                assert_eq!(result, ("running".into(), 1, 0, 1));
                finish(&mut c, &run, "done");
            }
            None => assert_eq!(result, ("cancelled".into(), 0, 1, 0)),
        }
    }
}

#[test]
fn chat_uses_the_registered_origin_not_text_mentions_or_other_workflows() {
    let (_file, mut c) = fixture();
    c.execute_batch(
        "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES
         ('history','chat','chat-alice','[[MARKETING_INTERNAL:fake:planning]]','completed',1),
         ('peer','chat','chat-bob','@Alice','completed',2),
         ('marketing','chat','chat-alice','[[MARKETING_INTERNAL:job:planning]]','completed',3),
         ('legacy','project','project-alice','background','completed',4),
         ('notice','chat','ca','answer','completed',5);
         INSERT INTO mentions(message_id,member_id) VALUES('peer','chat-alice');",
    )
    .unwrap();
    let history = db::create_task_run(&c, "chat", "history", "ca", None, 0).unwrap();
    let peer = db::create_task_run(&c, "chat", "peer", "ca", None, 0).unwrap();
    let marketing = db::create_task_run(&c, "chat", "marketing", "ca", None, 0).unwrap();
    c.execute("INSERT INTO content_campaigns(id,group_id,requested_by,planner_agent_id,writer_agent_id,status,
                source_mode,head_ref,snapshot_json,planner_run_id,created_at,updated_at)
                VALUES('job','chat','chat-alice','ca','ca','planning','local','ref','{}',?1,1,1)",[&marketing]).unwrap();
    let legacy = db::create_task_run(&c, "project", "legacy", "pa", None, 0).unwrap();
    let foreign = db::create_task_run(&c, "chat", "legacy", "ca", None, 0).unwrap();
    let system = db::create_task_run(&c, "chat", "notice", "ca", None, 0).unwrap();
    remove(&mut c, "chat", true).unwrap();
    remove(&mut c, "project", true).unwrap();
    assert_eq!(status(&c, &history), "cancelled");
    for id in [peer, marketing, legacy, foreign, system] {
        assert_eq!(status(&c, &id), "queued");
    }
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM messages WHERE sender_member_id='chat-alice'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        2
    );
}

#[test]
fn selected_agent_and_jump_order_never_replace_the_real_requester() {
    use crate::groups::queue::{self, QueueAction};
    let (_file, mut c) = fixture();
    let first = post(&mut c, "project", "bob");
    let own = post(&mut c, "project", "alice");
    let other = post(&mut c, "project", "bob");
    for id in [&other, &own] {
        queue::apply(
            &c,
            &QueueAction {
                group_id: "project".into(),
                run_id: Some(id.clone()),
                action: "jump".into(),
                ..Default::default()
            },
        )
        .unwrap();
    }
    remove(&mut c, "project", false).unwrap();
    assert_eq!(status(&c, &own), "cancelled");
    let queue = queue::snapshot(&c, "project").unwrap();
    assert_eq!(queue.waiting.len(), 2);
    assert_eq!(queue.waiting[0].run_id, other);
    assert!(queue.waiting[0].priority);
    assert_eq!(queue.waiting[1].run_id, first);
    assert!(!queue.waiting[1].priority);
    assert!(queue.pending.is_empty());
}

#[test]
fn cancellation_failure_rolls_back_membership_and_every_waiting_task() {
    for purge in [false, true] {
        let (_file, mut c) = fixture();
        let a = post(&mut c, "project", "alice");
        let b = post(&mut c, "project", "alice");
        c.execute_batch(
            "CREATE TRIGGER block_second BEFORE INSERT ON run_events
             WHEN NEW.kind='cancelled' AND EXISTS(SELECT 1 FROM run_events WHERE kind='cancelled')
             BEGIN SELECT RAISE(ABORT,'injected failure'); END;",
        )
        .unwrap();
        assert!(remove(&mut c, "project", purge).is_err());
        assert!(db::user_can_access_group(&c, "alice", "project").unwrap());
        assert_eq!(status(&c, &a), "queued");
        assert_eq!(status(&c, &b), "queued");
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM run_events WHERE kind='cancelled'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }
}
