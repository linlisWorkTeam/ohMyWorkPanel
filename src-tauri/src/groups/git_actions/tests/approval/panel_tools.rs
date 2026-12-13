use super::*;
use crate::agents::panel_tools::{update, Permissions};

fn permissions(f: &mut Fixture, git_actions: bool, cross_group: bool) {
    let tx = f.c.transaction().unwrap();
    update(
        &tx,
        "g",
        "b",
        Permissions {
            context_lookup: true,
            git_actions,
            cross_group,
        },
    )
    .unwrap();
    tx.commit().unwrap();
}

#[test]
fn disabled_member_cannot_obtain_a_grant_or_gain_one_after_reenable() {
    let mut f = Fixture::new();
    f.c.execute(
        "UPDATE agent_profiles SET adapter='codex' WHERE member_id='b'",
        [],
    )
    .unwrap();
    permissions(&mut f, false, true);
    let id = f.send("b");
    assert!(prompt(&f.c, &f.run(&id), false).unwrap().is_none());
    f.finish(&id, STATUS);
    permissions(&mut f, true, true);
    assert!(prompt(&f.c, &f.run(&id), false).unwrap().is_none());
    assert!(f.view().items.is_empty());
    permissions(&mut f, false, true);
    let other = f.send("a");
    f.finish(&other, STATUS);
    let item = f.view().items.remove(0);
    assert_eq!(item.agent_member_id, "a");
    assert_eq!(item.status, "queued");
}

#[test]
fn old_git_request_never_claimed_after_reenable_and_may_be_skipped() {
    let mut f = Fixture::new();
    let id = f.send("b");
    f.finish(&id, STATUS);
    permissions(&mut f, true, false);
    assert!(prompt(&f.c, &f.run(&id), false).unwrap().is_some());
    permissions(&mut f, false, false);
    permissions(&mut f, true, false);
    f.c = db::open_db(&f.db).unwrap();
    let mut changed = false;
    for trigger in [
        "CREATE TRIGGER refuse BEFORE INSERT ON run_events
           WHEN NEW.kind='git_state' BEGIN SELECT RAISE(ABORT,'rollback'); END;",
        "CREATE TRIGGER refuse BEFORE UPDATE ON app_settings
           WHEN NEW.key GLOB 'group.git.op.*' BEGIN SELECT RAISE(IGNORE); END;",
    ] {
        f.c.execute_batch(trigger).unwrap();
        assert!(claim_with_refresh(&mut f.c, "g", false, &mut changed).is_err());
        assert!(!changed);
        assert_eq!(f.view().items[0].status, "queued");
        f.c.execute_batch("DROP TRIGGER refuse").unwrap();
    }
    assert!(claim_with_refresh(&mut f.c, "g", false, &mut changed)
        .unwrap()
        .is_none());
    assert!(changed);
    let item = f.view().items.remove(0);
    assert_eq!(item.status, "failed");
    assert!(!item.can_retry);
    assert!(decide(&mut f.c, "g", None, &item.id, "retry").is_err());
    decide(&mut f.c, "g", None, &item.id, "skip").unwrap();
    assert!(!blocked(&f.c, "g").unwrap());
    let fresh = f.send("b");
    f.finish(&fresh, STATUS);
    assert!(claim(&mut f.c, "g", false).unwrap().is_some());
}

#[test]
fn unverifiable_followup_must_not_strand_the_queue() {
    let mut f = Fixture::new();
    let id = f.send("b");
    f.finish(&id, STATUS);
    f.c.execute(
        "UPDATE run_events SET payload=json_set(payload,'$.previous','missing')
       WHERE run_id=?1 AND kind='git_grant'",
        [&id],
    )
    .unwrap();
    assert!(claim(&mut f.c, "g", false).unwrap().is_none());
    let item = f.view().items.remove(0);
    assert!(!item.can_retry);
    decide(&mut f.c, "g", None, &item.id, "skip").unwrap();
    assert!(!blocked(&f.c, "g").unwrap());
}

#[tokio::test]
async fn approval_and_execution_recheck_the_original_tool_grant() {
    for claimed in [false, true] {
        let mut f = project();
        let base = target(&f);
        let item = request(&mut f, MERGE).await;
        let job = claimed.then(|| {
            approve(&mut f, &item);
            claim(&mut f.c, "g", false).unwrap().unwrap()
        });
        permissions(&mut f, false, true);
        permissions(&mut f, true, true);
        if let Some(job) = job {
            execute(&f.db, job).await.unwrap();
            let failed = f.view().items.remove(0);
            assert_eq!(failed.status, "failed");
            assert!(!failed.can_retry);
            decide(&mut f.c, "g", None, &failed.id, "skip").unwrap();
        } else {
            assert!(decide(&mut f.c, "g", None, &item.id, "approve").is_err());
            decide(&mut f.c, "g", None, &item.id, "reject").unwrap();
        }
        assert_eq!(target(&f), base);
        assert!(!blocked(&f.c, "g").unwrap());
        assert!(queue::next(&f.c, "g").unwrap().is_none());
    }
}
