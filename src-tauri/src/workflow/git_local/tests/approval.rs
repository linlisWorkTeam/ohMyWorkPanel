use super::{fs, git, setup, stage, Path};
use crate::workflow::git_local::agent::*;

fn push(target: &str) -> Request {
    Request::Push {
        target: target.into(),
    }
}
fn merge(target: &str) -> Request {
    Request::Merge {
        target: target.into(),
    }
}
fn source(dir: &Path) -> (String, String) {
    let old = git(dir, &["rev-parse", "HEAD"]);
    git(dir, &["branch", "topic"]);
    git(dir, &["tag", "topic"]);
    stage(dir, "a", "source body");
    git(dir, &["commit", "-m", "next"]);
    (old, git(dir, &["rev-parse", "HEAD"]))
}

#[test]
fn no_protocol_url_or_force() {
    for raw in [
        r#"{"action":"push","target":"main","force":true}"#,
        r#"{"action":"push","target":"main","url":"file:///tmp/other"}"#,
        r#"{"action":"merge","target":"main","source":"other"}"#,
        r#"{"action":"push","target":"a","target":"b"}"#,
        r#"{"action":"merge"}"#,
    ] {
        assert!(serde_json::from_str::<Request>(raw).is_err(), "{raw}");
    }
    for r in [push("main"), merge("topic")] {
        assert!(r.writes() && r.needs_approval());
        assert_eq!(
            r,
            serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap()
        );
    }
}

#[tokio::test]
async fn merge_locks_and_updates_only_the_unchecked_out_local_branch() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let (old, head) = source(dir);
    stage(dir, "a", "staged");
    fs::write(dir.join("a"), "unstaged").unwrap();
    let index = fs::read(dir.join(".git/index")).unwrap();
    let p = prepare(&g, &db, false, &merge("topic")).await.unwrap();
    assert_eq!(
        p.approval().unwrap(),
        Approval {
            workspace_path: g.workspace_path.clone(),
            source_branch: "main".into(),
            source_sha: head.clone(),
            target_branch: "topic".into(),
            target_sha: Some(old.clone()),
            destination: None,
        }
    );
    assert!(apply(&g, &db, false, &p, || {
        assert!(dir.join(".git/refs/heads/main.lock").exists());
        assert!(dir.join(".git/refs/heads/topic.lock").exists());
        Err("cancel".into())
    })
    .await
    .is_err());
    assert_eq!(git(dir, &["rev-parse", "refs/heads/topic"]), old);
    assert_eq!(reconcile(&g, &db, false, &p).await.unwrap(), None);
    let result = apply(&g, &db, false, &p, || Ok(())).await.unwrap();
    assert_eq!(reconcile(&g, &db, false, &p).await.unwrap(), Some(result));
    assert_eq!(git(dir, &["rev-parse", "refs/heads/topic"]), head);
    assert_eq!(git(dir, &["rev-parse", "refs/tags/topic"]), old);
    assert_eq!(git(dir, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "unstaged");
    assert!(apply(&g, &db, false, &p, || panic!()).await.is_err());
}

#[tokio::test]
async fn a_divergent_or_replaced_target_and_a_new_checkout_cancel_the_merge() {
    let (root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let (old, head) = source(dir);
    git(
        dir,
        &["symbolic-ref", "refs/heads/alias", "refs/heads/topic"],
    );
    for name in [
        "alias",
        "main",
        "missing",
        "-option",
        "refs/heads/topic",
        "topic.lock",
    ] {
        assert!(
            prepare(&g, &db, false, &merge(name)).await.is_err(),
            "{name}"
        );
    }
    let p = prepare(&g, &db, false, &merge("topic")).await.unwrap();
    let tree = git(dir, &["rev-parse", "HEAD^{tree}"]);
    let divergent = git(dir, &["commit-tree", &tree, "-p", &old, "-m", "divergent"]);
    git(dir, &["update-ref", "refs/heads/topic", &divergent, &old]);
    assert!(apply(&g, &db, false, &p, || panic!()).await.is_err());
    assert!(reconcile(&g, &db, false, &p).await.is_err());
    assert!(prepare(&g, &db, false, &merge("topic")).await.is_err());
    // Local grafts must not trick a merge-base check into rewriting history.
    fs::write(
        dir.join(".git/info/grafts"),
        format!("{head} {divergent}\n"),
    )
    .unwrap();
    assert!(prepare(&g, &db, false, &merge("topic")).await.is_err());
    fs::remove_file(dir.join(".git/info/grafts")).unwrap();
    git(dir, &["branch", "other", &old]);
    let p = prepare(&g, &db, false, &merge("other")).await.unwrap();
    let linked = root.path().join("checkout");
    git(dir, &["worktree", "add", linked.to_str().unwrap(), "other"]);
    assert!(apply(&g, &db, false, &p, || panic!()).await.is_err());
    assert!(prepare(&g, &db, false, &merge("other")).await.is_err());
    assert_eq!(git(dir, &["rev-parse", "refs/heads/other"]), old);
}

#[tokio::test]
async fn push_is_exact_non_forced_approved_and_never_reconnected_on_recovery() {
    let (root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let (_old, head) = source(dir);
    let remote = bare(&g, &root);
    let trap = root.path().join("other.git");
    fs::create_dir(&trap).unwrap();
    git(&trap, &["init", "--bare"]);
    git(dir, &["config", "push.followTags", "true"]);
    git(dir, &["tag", "-a", "signed-name", "-m", "do not send"]);
    git(
        dir,
        &["config", "remote.origin.url", trap.to_str().unwrap()],
    );
    git(
        dir,
        &[
            "config",
            &format!("url.{}.insteadOf", trap.display()),
            remote.to_str().unwrap(),
        ],
    );
    git(dir, &["config", "core.hooksPath", ".git/hooks"]);
    fs::write(dir.join(".git/hooks/pre-push"), "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            dir.join(".git/hooks/pre-push"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    for bad in [
        "-force",
        "refs/heads/main",
        "+topic",
        "topic:other",
        "--mirror",
        "../other",
    ] {
        assert!(prepare(&g, &db, false, &push(bad)).await.is_err());
    }
    let p = prepare(&g, &db, false, &push("topic")).await.unwrap();
    let card = p.approval().unwrap();
    assert_eq!(card.target_sha, None);
    assert_eq!(
        card.destination.as_deref(),
        Some("https://fixture.invalid/repo.git")
    );
    assert_eq!(card.source_sha, head);
    assert!(apply(&g, &db, false, &p, || Err("refused".into()))
        .await
        .is_err());
    assert!(git(&remote, &["for-each-ref"]).is_empty());
    let result = apply(&g, &db, false, &p, || Ok(())).await.unwrap();
    assert!(
        result.contains(&head)
            && !result.contains("https://")
            && !result.contains(&g.workspace_path)
    );
    assert_eq!(
        git(
            &remote,
            &["for-each-ref", "--format=%(refname) %(objectname)"]
        ),
        format!("refs/heads/topic {head}")
    );
    assert!(git(&trap, &["for-each-ref"]).is_empty());
    // Independent remote progress makes a second attempted push non-fast-forward.
    let tree = git(&remote, &["rev-parse", "refs/heads/topic^{tree}"]);
    let ahead = git(
        &remote,
        &["commit-tree", &tree, "-p", &head, "-m", "remote"],
    );
    git(&remote, &["update-ref", "refs/heads/topic", &ahead, &head]);
    let fresh = prepare(&g, &db, false, &push("topic")).await.unwrap();
    let err = apply(&g, &db, false, &fresh, || Ok(())).await.unwrap_err();
    assert!(!err.contains(remote.to_str().unwrap()));
    assert_eq!(git(&remote, &["rev-parse", "refs/heads/topic"]), ahead);
    fs::rename(&remote, root.path().join("unavailable.git")).unwrap();
    assert!(reconcile(&g, &db, false, &p).await.is_err());
}
