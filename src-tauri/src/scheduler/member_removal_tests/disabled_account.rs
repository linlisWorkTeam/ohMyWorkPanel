use super::{claim_next_run, db, finish, fixture, post, status};
use crate::groups::queue::withdrawal::cancel_account;
use rusqlite::{Connection, TransactionBehavior};

fn change(c: &mut Connection, disabled: bool) -> db::AppResult<Vec<String>> {
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    if disabled {
        tx.execute(
            "INSERT INTO app_settings(key,value) VALUES('web_account_status:alice','disabled')",
            [],
        )
        .unwrap();
    }
    let wakes = cancel_account(&tx, "alice")?;
    if !disabled {
        tx.execute(
            "DELETE FROM app_settings WHERE key='web_account_status:alice'",
            [],
        )
        .unwrap();
    }
    tx.commit().unwrap();
    Ok(wakes)
}

#[test]
fn disable_keeps_running_and_membership_and_enable_clears_late_work_in_all_groups() {
    let (_file, mut c) = fixture();
    let running = post(&mut c, "project", "alice");
    assert_eq!(
        claim_next_run(&mut c, "project").unwrap().unwrap().0,
        running
    );
    let chat = post(&mut c, "chat", "alice");
    let another = post(&mut c, "chat", "alice");
    let project = post(&mut c, "project", "alice");
    let peer = post(&mut c, "chat", "bob");
    let peer_project = post(&mut c, "project", "bob");
    assert_eq!(change(&mut c, true).unwrap(), ["chat", "project"]);
    assert_eq!(status(&c, &running), "running");
    assert_eq!(status(&c, &peer), "queued");
    assert_eq!(status(&c, &peer_project), "queued");
    for id in [&chat, &another, &project] {
        assert_eq!(status(&c, id), "cancelled");
    }

    finish(&mut c, &running, "kept");
    let (late, _) = db::retry_run(&c, &chat).unwrap().unwrap();
    assert_eq!(change(&mut c, false).unwrap(), ["chat"]);
    assert_eq!(status(&c, &late), "cancelled");
    assert_eq!(status(&c, &running), "completed");
    assert_eq!(claim_next_run(&mut c, "chat").unwrap().unwrap().0, peer);
    assert_eq!(
        claim_next_run(&mut c, "project").unwrap().unwrap().0,
        peer_project
    );
    finish(&mut c, &peer, "ok");
    let fresh = post(&mut c, "chat", "alice");
    assert_eq!(claim_next_run(&mut c, "chat").unwrap().unwrap().0, fresh);
    assert!(db::user_can_access_group(&c, "alice", "project").unwrap());
}

#[test]
fn disabled_accounts_late_delegation_and_retry_are_retired_before_claim() {
    let (_file, mut c) = fixture();
    let parent = post(&mut c, "project", "alice");
    claim_next_run(&mut c, "project").unwrap().unwrap();
    let chat = post(&mut c, "chat", "alice");
    claim_next_run(&mut c, "chat").unwrap().unwrap();
    assert!(change(&mut c, true).unwrap().is_empty());
    finish(&mut c, &parent, "answer\n!delegate @Review");
    finish(&mut c, &chat, "answer");
    let child: String = c
        .query_row(
            "SELECT id FROM task_runs WHERE parent_run_id=?1",
            [&parent],
            |r| r.get(0),
        )
        .unwrap();
    let (retry, _) = db::retry_run(&c, &chat).unwrap().unwrap();
    for (group, stale) in [("chat", retry), ("project", child)] {
        let peer = post(&mut c, group, "bob");
        assert_eq!(claim_next_run(&mut c, group).unwrap().unwrap().0, peer);
        assert_eq!(status(&c, &stale), "cancelled");
        assert!(!c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE parent_run_id=?1)",
                [&stale],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
    }
}

#[test]
fn disabled_chat_recovery_never_requeues_an_interrupted_run() {
    let (file, mut c) = fixture();
    let chat = post(&mut c, "chat", "alice");
    claim_next_run(&mut c, "chat").unwrap().unwrap();
    change(&mut c, true).unwrap();
    let (late, _) = db::retry_run(&c, &chat).unwrap().unwrap();
    drop(c);
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    assert_eq!(status(&c, &chat), "cancelled");
    assert_eq!(status(&c, &late), "cancelled");
}

#[test]
fn cancellation_error_rolls_back_account_and_every_group() {
    let (_file, mut c) = fixture();
    let chat = post(&mut c, "chat", "alice");
    let project = post(&mut c, "project", "alice");
    c.execute_batch(
        "CREATE TRIGGER block_second BEFORE INSERT ON run_events
             WHEN NEW.kind='cancelled' AND EXISTS(SELECT 1 FROM run_events WHERE kind='cancelled')
             BEGIN SELECT RAISE(ABORT,'injected failure'); END;",
    )
    .unwrap();
    assert!(change(&mut c, true).is_err());
    assert_eq!(status(&c, &chat), "queued");
    assert_eq!(status(&c, &project), "queued");
    assert!(!c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM app_settings WHERE key='web_account_status:alice')
       OR EXISTS(SELECT 1 FROM run_events WHERE kind='cancelled')",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}
