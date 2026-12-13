//! Removal is a promise to retire after a final output, not cancellation.
use super::*;

fn retire(c: &mut Connection, g: &str, id: &str, purge: bool) -> db::AppResult<()> {
    if purge {
        return db::hard_delete_member(c, g, id);
    }
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    admin::deactivate(&tx, g, id)?;
    tx.commit().map_err(|e| e.to_string())
}

fn dispatch(c: &mut Connection, g: &str, id: &str) -> String {
    let msg = dispatch::send(
        c,
        g,
        &format!("{g}-alice"),
        "begin".into(),
        &[id.into()],
        Some("alice"),
    )
    .unwrap();
    let [run]: [String; 1] = msg.result.run_ids.try_into().unwrap();
    run
}

#[test]
fn retiring_an_agent_drains_one_active_task_and_excludes_new_work() {
    for (g, agent) in [("project", "pb"), ("chat", "ca")] {
        for purge in [false, true] {
            let (file, mut c) = fixture();
            let active = dispatch(&mut c, g, agent);
            let (id, out) = claim_next_run(&mut c, g).unwrap().unwrap();
            assert_eq!(id, active);
            let waiting = dispatch(&mut c, g, agent);
            let peer = (g == "project").then(|| post(&mut c, g, "bob"));
            retire(&mut c, g, agent, purge).unwrap();
            assert_eq!(status(&c, &active), "running");
            assert!(
                db::get_member(&c, agent).unwrap().is_active,
                "{g} purge={purge}"
            );
            assert_eq!(status(&c, &waiting), "cancelled");
            assert!(dispatch::send(
                &mut c,
                g,
                &format!("{g}-alice"),
                "late".into(),
                &[agent.into()],
                Some("alice")
            )
            .is_err());
            if let Some(peer) = peer {
                assert_eq!(status(&c, &peer), "queued");
            }
            finish(&mut c, &active, "final answer");
            assert_eq!(status(&c, &active), "completed");
            assert!(!db::get_member(&c, agent).unwrap().is_active);
            drop(c);
            db::init_db(file.path()).unwrap();
            let c = db::open_db(file.path()).unwrap();
            assert!(!db::get_member(&c, agent).unwrap().is_active);
            assert_eq!(status(&c, &waiting), "cancelled");
            let kept:bool=c.query_row("SELECT content='final answer' AND status='completed' FROM messages WHERE id=?1",[out],|r|r.get(0)).unwrap();
            assert!(kept);
        }
    }
}

#[test]
fn recovery_and_failure_both_finalize_pending_agent_removals() {
    for restart in [false, true] {
        let (file, mut c) = fixture();
        let active = dispatch(&mut c, "project", "pb");
        claim_next_run(&mut c, "project").unwrap().unwrap();
        retire(&mut c, "project", "pb", false).unwrap();
        assert!(db::get_member(&c, "pb").unwrap().is_active);
        if restart {
            drop(c);
            db::init_db(file.path()).unwrap();
            c = db::open_db(file.path()).unwrap();
        } else {
            crate::groups::queue_lifecycle::fail(&mut c, &active, "Offline")
                .unwrap()
                .unwrap();
        }
        assert!(!db::get_member(&c, "pb").unwrap().is_active);
        assert!(matches!(
            status(&c, &active).as_str(),
            "failed" | "interrupted"
        ));
    }
}

#[test]
fn ignored_retirement_or_cancellation_rolls_back_the_entire_request() {
    for sql in [
        "CREATE TRIGGER refuse BEFORE INSERT ON app_settings WHEN NEW.key='member.retiring.pb' BEGIN SELECT RAISE(IGNORE); END;",
        "CREATE TRIGGER refuse BEFORE UPDATE OF status ON task_runs WHEN NEW.status='cancelled' BEGIN SELECT RAISE(IGNORE); END;",
    ] {
        for purge in [false, true] {
            let (_file, mut c) = fixture();
            let active = dispatch(&mut c, "project", "pb");
            claim_next_run(&mut c, "project").unwrap().unwrap();
            let waiting = dispatch(&mut c, "project", "pb");
            c.execute_batch(sql).unwrap();
            assert!(retire(&mut c, "project", "pb", purge).is_err(),"{sql}");
            assert_eq!(status(&c, &active), "running");
            assert_eq!(status(&c, &waiting), "queued");
            assert!(db::get_member(&c, "pb").unwrap().is_active);
            assert!(!crate::groups::retirement::pending(&c, "pb").unwrap());
            finish(&mut c, &active, "saved");
            assert_eq!(claim_next_run(&mut c,"project").unwrap().unwrap().0, waiting);
        }
    }
}

#[test]
fn legacy_overlapping_workers_must_all_finish_before_retirement() {
    let (_file, mut c) = fixture();
    let active = dispatch(&mut c, "project", "pb");
    claim_next_run(&mut c, "project").unwrap().unwrap();
    let second = dispatch(&mut c, "project", "pb");
    c.execute(
        "UPDATE task_runs SET status='running' WHERE id=?1",
        [&second],
    )
    .unwrap();
    retire(&mut c, "project", "pb", true).unwrap();
    finish(&mut c, &active, "first");
    assert!(db::get_member(&c, "pb").unwrap().is_active);
    assert!(admin::set(&c, "project", Some("pb")).is_err());
    assert!(crate::groups::retirement::pending(&c, "pb").unwrap());
    crate::groups::queue_lifecycle::fail(&mut c, &second, "Offline")
        .unwrap()
        .unwrap();
    assert!(!db::get_member(&c, "pb").unwrap().is_active);
    assert!(!crate::groups::retirement::pending(&c, "pb").unwrap());
}
