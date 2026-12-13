use super::*;

mod panel_tools;

const MERGE: &str = r#"!git {"action":"merge","target":"delivery"}"#;
fn project() -> Fixture {
    let f = Fixture::new();
    repo(&f);
    git(&f.repo, &["branch", "delivery"]);
    git(&f.repo, &["commit", "--allow-empty", "-m", "advance"]);
    f
}
async fn step(f: &mut Fixture) {
    let job = claim(&mut f.c, "g", false).unwrap().expect("queued");
    execute(&f.db, job).await.unwrap();
}
async fn request(f: &mut Fixture, text: &str) -> Item {
    let id = f.send("b");
    f.finish(&id, text);
    step(f).await;
    let item = f.view().items.remove(0);
    assert_eq!(item.status, "awaitingApproval", "{}", item.reason);
    assert!(item.approval.is_some());
    assert!(claim(&mut f.c, "g", false).unwrap().is_none());
    item
}
fn target(f: &Fixture) -> String {
    git(&f.repo, &["rev-parse", "refs/heads/delivery"])
}
fn approve(f: &mut Fixture, item: &Item) {
    decide(&mut f.c, "g", None, &item.id, "approve").unwrap();
}
#[tokio::test]
async fn signed_off_merge_needs_a_distinct_single_use_approval() {
    let mut f = project();
    let base = target(&f);
    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    let item = request(&mut f, MERGE).await;
    let a = item.approval.as_ref().unwrap();
    assert_eq!(a.source_branch, "main");
    assert_eq!(a.target_branch, "delivery");
    assert_eq!(a.target_sha.as_deref(), Some(base.as_str()));
    assert_eq!(a.source_sha, head);
    assert!(a.destination.is_none());
    assert_eq!(target(&f), base);
    let visible = list(&f.c, "g", Some("guest")).unwrap();
    assert!(visible.items[0].approval.is_none());
    assert!(!encode(&visible).unwrap().contains(f.repo.to_str().unwrap()));
    for d in ["approve", "reject", "retry", "skip"] {
        assert!(matches!(
            decide(&mut f.c, "g", Some("guest"), &item.id, d),
            Err(SendError::Denied(_))
        ));
    }
    for d in ["retry", "skip"] {
        assert!(decide(&mut f.c, "g", None, &item.id, d).is_err())
    }
    assert!(decide(&mut f.c, "h", None, &item.id, "approve").is_err());
    assert!(!completion::human_review(&f.c, &item.run_id, "approved").unwrap());
    let _ = f.send("a");
    assert!(queue::next(&f.c, "g").unwrap().is_none());
    approve(&mut f, &item);
    assert!(decide(&mut f.c, "g", Some("admin"), &item.id, "approve").is_err());
    assert_eq!(target(&f), base);
    step(&mut f).await;
    assert_eq!(target(&f), head);
    assert_eq!(f.view().items[0].status, "completed");
    assert!(decide(&mut f.c, "g", None, &item.id, "approve").is_err());
}

#[tokio::test]
async fn approval_cannot_survive_reboot_even_if_already_claimed() {
    for claimed in [false, true] {
        let mut f = project();
        let base = target(&f);
        let item = request(&mut f, MERGE).await;
        approve(&mut f, &item);
        if claimed {
            drop(claim(&mut f.c, "g", false).unwrap().unwrap())
        }
        f.c = db::open_db(&f.db).unwrap();
        crate::groups::queue_lifecycle::recover(&f.c).unwrap();
        let fresh = f.view().items.remove(0);
        assert_eq!(fresh.status, "awaitingApproval");
        assert_ne!(fresh.id, item.id);
        assert!(decide(&mut f.c, "g", None, &item.id, "approve").is_err());
        assert!(claim(&mut f.c, "g", false).unwrap().is_none());
        assert_eq!(target(&f), base);
        approve(&mut f, &fresh);
        step(&mut f).await;
        assert_ne!(target(&f), base);
    }
}

#[tokio::test]
async fn rejecting_a_merge_cannot_implicitly_request_it_again() {
    let mut f = project();
    let base = target(&f);
    let item = request(&mut f, MERGE).await;
    let view = decide(&mut f.c, "g", Some("admin"), &item.id, "reject").unwrap();
    assert_eq!(view.items[0].status, "rejected");
    assert!(!view.items[0].can_retry);
    let (next, actor) = queue::next(&f.c, "g").unwrap().unwrap();
    assert_eq!(actor, "b");
    let (text, private) = prompt(&f.c, &f.run(&next), false).unwrap().unwrap();
    assert!(private && text.contains("拒绝") && !text.contains("!git"));
    f.finish(&next, MERGE);
    assert!(claim(&mut f.c, "g", false).unwrap().is_none());
    assert_eq!(f.view().items.len(), 1);
    assert_eq!(target(&f), base);
}

#[tokio::test]
async fn two_simultaneous_authorizations_cannot_share_or_replay_the_same_ticket() {
    let mut f = project();
    let item = request(&mut f, MERGE).await;
    let path = &f.db;
    let start = std::sync::Barrier::new(2);
    let submit = |user| {
        let mut c = db::open_db(path).unwrap();
        start.wait();
        decide(&mut c, "g", user, &item.id, "approve").is_ok()
    };
    let results = std::thread::scope(|scope| {
        let a = scope.spawn(|| submit(None));
        let b = scope.spawn(|| submit(Some("admin")));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_ne!(results.0, results.1);
    step(&mut f).await;
    let count: i64 =
        f.c.query_row(
            "SELECT COUNT(*) FROM run_events WHERE run_id=?1 AND kind='git_attempt'",
            [&item.run_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn revoking_either_principal_or_moving_the_head_invalidates_the_approval() {
    for change in ["reviewer", "sender", "head"] {
        let mut f = project();
        let base = target(&f);
        let item = request(&mut f, MERGE).await;
        decide(&mut f.c, "g", Some("admin"), &item.id, "approve").unwrap();
        let job = claim(&mut f.c, "g", false).unwrap().unwrap();
        match change {
            "reviewer" => {
                f.c.execute("UPDATE users SET is_admin=0 WHERE id='admin'", [])
                    .unwrap();
            }
            "sender" => {
                f.c.execute("UPDATE members SET is_active=0 WHERE id='u'", [])
                    .unwrap();
            }
            _ => {
                git(&f.repo, &["commit", "--allow-empty", "-m", "other changes"]);
            }
        }
        execute(&f.db, job).await.unwrap();
        let fail = f.view().items.remove(0);
        assert_eq!(fail.status, "failed", "{change}");
        assert_eq!(target(&f), base, "{change}");
        if change == "sender" {
            assert!(!fail.can_retry);
            continue;
        }
        assert!(fail.can_retry);
        decide(&mut f.c, "g", None, &fail.id, "retry").unwrap();
        step(&mut f).await;
        let new = f.view().items.remove(0);
        assert_eq!(new.status, "awaitingApproval");
        assert_ne!(new.id, item.id);
        assert_ne!(new.id, fail.id);
        if change == "head" {
            assert_ne!(
                new.approval.as_ref().unwrap().source_sha,
                item.approval.as_ref().unwrap().source_sha
            );
        }
        assert!(decide(&mut f.c, "g", None, &item.id, "approve").is_err());
        assert_eq!(target(&f), base);
        approve(&mut f, &new);
        step(&mut f).await;
        assert_eq!(target(&f), git(&f.repo, &["rev-parse", "HEAD"]));
    }
}

const PUSH: &str = r#"!git {"action":"push","target":"shipping"}"#;
fn register(f: &Fixture) -> PathBuf {
    agent::bare(&db::get_group(&f.c, "g").unwrap(), &f._root)
}
fn pushed(repo: &Path) -> String {
    git(
        repo,
        &[
            "for-each-ref",
            "--format=%(objectname)",
            "refs/heads/shipping",
        ],
    )
}
#[tokio::test]
async fn push_is_private_and_does_not_advance_a_remote_before_explicit_consent() {
    for accepted in [false, true] {
        let mut f = project();
        let bare = register(&f);
        let item = request(&mut f, PUSH).await;
        let details = item.approval.as_ref().unwrap();
        assert_eq!(details.source_branch, "main");
        assert_eq!(details.target_branch, "shipping");
        assert!(details.target_sha.is_none());
        let address = details.destination.as_ref().unwrap();
        assert!(address.starts_with("https://"));
        assert!(!encode(&list(&f.c, "g", Some("guest")).unwrap())
            .unwrap()
            .contains(address));
        assert!(pushed(&bare).is_empty());
        if accepted {
            approve(&mut f, &item);
            assert!(pushed(&bare).is_empty());
            step(&mut f).await;
            assert_eq!(f.view().items[0].status, "completed");
            assert_eq!(pushed(&bare), details.source_sha);
            assert!(claim(&mut f.c, "g", false).unwrap().is_none());
        } else {
            decide(&mut f.c, "g", None, &item.id, "reject").unwrap();
            assert!(pushed(&bare).is_empty());
        }
        let raw: String =
            f.c.query_row(
                "SELECT GROUP_CONCAT(payload) FROM run_events WHERE kind LIKE 'git_%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!raw.contains(address));
    }
}
#[tokio::test]
async fn after_crash_only_a_merge_can_be_reconciled_locally() {
    for operation in [MERGE, PUSH] {
        let mut f = project();
        let bare = register(&f);
        let item = request(&mut f, operation).await;
        approve(&mut f, &item);
        f.c.execute_batch(
            "CREATE TRIGGER fail_signal BEFORE UPDATE ON app_settings
            WHEN NEW.key LIKE 'group.git.op.%' AND json_extract(NEW.value,'$.status')='completed'
            BEGIN SELECT RAISE(ABORT,'interrupted'); END;",
        )
        .unwrap();
        let job = claim(&mut f.c, "g", false).unwrap().unwrap();
        assert!(execute(&f.db, job).await.is_err());
        f.c.execute_batch("DROP TRIGGER fail_signal").unwrap();
        f.c = db::open_db(&f.db).unwrap();
        crate::groups::queue_lifecycle::recover(&f.c).unwrap();
        let head = git(&f.repo, &["rev-parse", "HEAD"]);
        if operation == PUSH {
            let failed = f.view().items.remove(0);
            assert_eq!(failed.status, "failed");
            assert!(failed.reason.contains("远端核对"));
            assert!(!failed.can_retry);
            assert!(wakeups(&f.c, false).unwrap().is_empty());
            assert!(decide(&mut f.c, "g", None, &failed.id, "retry").is_err());
            assert_eq!(pushed(&bare), head);
        } else {
            step(&mut f).await;
            assert_eq!(f.view().items[0].status, "completed");
            assert_eq!(target(&f), head);
        }
        assert!(claim(&mut f.c, "g", false).unwrap().is_none());
        assert_eq!(
            f.c.query_row(
                "SELECT COUNT(*) FROM run_events WHERE run_id=?1 AND kind='git_attempt'",
                [&item.run_id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
    }
}

#[tokio::test]
async fn replacing_the_target_even_with_an_ancestor_needs_another_approval() {
    let mut f = project();
    git(&f.repo, &["commit", "--allow-empty", "-m", "newer"]);
    let item = request(&mut f, MERGE).await;
    approve(&mut f, &item);
    let changed = git(&f.repo, &["rev-parse", "HEAD^"]);
    let old = target(&f);
    git(
        &f.repo,
        &["update-ref", "refs/heads/delivery", &changed, &old],
    );
    step(&mut f).await;
    assert_eq!(target(&f), changed);
    let failed = f.view().items.remove(0);
    assert_eq!(failed.status, "failed");
    assert!(failed.can_retry);
    decide(&mut f.c, "g", None, &failed.id, "retry").unwrap();
    step(&mut f).await;
    let preview = f.view().items.remove(0);
    assert_eq!(preview.status, "awaitingApproval");
    assert_ne!(preview.id, item.id);
    assert_eq!(
        preview.approval.unwrap().target_sha.as_deref(),
        Some(changed.as_str())
    );
}

#[tokio::test]
async fn a_queued_flag_alone_cannot_authorize_writing_the_branch() {
    let mut f = project();
    let old = target(&f);
    let _item = request(&mut f, MERGE).await;
    let mut op = actions(&f.c, "g", true).unwrap().remove(0);
    op.status = "queued".into();
    op.save(&f.c, None).unwrap();
    step(&mut f).await;
    assert_eq!(target(&f), old);
    assert_eq!(f.view().items[0].status, "failed");
    assert_eq!(
        f.c.query_row(
            "SELECT COUNT(*) FROM run_events WHERE kind='git_attempt'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[tokio::test]
async fn uncertain_network_boundary_never_queues_a_push_on_reboot() {
    let mut f = project();
    let bare = register(&f);
    let item = request(&mut f, PUSH).await;
    approve(&mut f, &item);
    let job = claim(&mut f.c, "g", false).unwrap().unwrap();
    let op = actions(&f.c, "g", true).unwrap().remove(0);
    // Crash after recording intent, while the outcome is unknowable.
    op.before_write(&f.c).unwrap();
    assert!(op.before_write(&f.c).is_err());
    // Keep another handle to the same open file description alive. Recovery
    // must respect the owner, then proceed as soon as the owner releases it.
    let duplicate = job.duplicate_handle();
    crate::groups::queue_lifecycle::recover(&f.c).unwrap();
    assert_eq!(f.view().items[0].status, "running");
    drop(job);
    crate::groups::queue_lifecycle::recover(&f.c).unwrap();
    let failed = f.view().items.remove(0);
    assert_eq!(failed.status, "failed");
    drop(duplicate);
    assert!(!failed.can_retry);
    assert!(decide(&mut f.c, "g", None, &failed.id, "approve").is_err());
    assert!(claim(&mut f.c, "g", false).unwrap().is_none());
    assert!(pushed(&bare).is_empty());
    let skipped = decide(&mut f.c, "g", None, &failed.id, "skip").unwrap();
    assert_eq!(skipped.items[0].status, "skipped");
    assert!(skipped.items[0].reason.contains("核对"));
}

#[tokio::test]
async fn old_local_git_history_without_approval_fields_stays_readable() {
    let mut f = project();
    let id = f.send("b");
    f.finish(&id, STATUS);
    step(&mut f).await;
    f.c.execute(
        "UPDATE app_settings SET value=json_remove(value,'$.permit','$.prepared.destination')
        WHERE key LIKE 'group.git.op.%'",
        [],
    )
    .unwrap();
    let item = f.view().items.remove(0);
    assert_eq!(item.status, "completed");
    assert!(item.approval.is_none());
    assert!(decide(&mut f.c, "g", None, &item.id, "approve").is_err());
}
