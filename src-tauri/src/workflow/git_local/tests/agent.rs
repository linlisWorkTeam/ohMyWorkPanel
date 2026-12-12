use super::{fs, git, setup, stage, Group, Path};
use crate::workflow::git_local::agent::*;

fn branch(name: &str) -> Request {
    Request::Branch { name: name.into() }
}
fn commit() -> Request {
    Request::Commit {
        message: "feat: 提交暂存内容".into(),
    }
}
async fn run(g: &Group, db: &Path, request: &Request) -> String {
    let p = prepare(g, db, false, request).await.unwrap();
    let json = serde_json::to_string(&p).unwrap();
    let restored: Prepared = serde_json::from_str(&json).unwrap();
    assert_eq!(p, restored);
    apply(g, db, false, &restored, || Ok(())).await.unwrap()
}

#[test]
fn protocol_is_closed_even_for_read_only_actions() {
    for invalid in [
        r#"{"action":"status","args":[]}"#,
        r#"{"action":"diff","path":"hidden"}"#,
        r#"{"action":"log","max":5}"#,
        r#"{"action":"branch","name":"sample","checkout":true}"#,
        r#"{"action":"commit","message":"ok","all":true}"#,
        r#"{"action":"push"}"#,
        r#"{"action":"merge"}"#,
        r#"{"action":"reset"}"#,
        r#"{"action":"delete"}"#,
        r#"{"action":"log","action":"status"}"#,
        r#"{"action":"branch","name":"a","name":"b"}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(invalid).is_err(),
            "{invalid}"
        );
    }
    for op in [
        Request::Status,
        Request::Diff,
        Request::Log,
        branch("topic/new"),
        commit(),
    ] {
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), op);
        assert_eq!(op.writes(), matches!(op.action(), "branch" | "commit"));
    }
}

#[tokio::test]
async fn status_diff_log_never_execute_filters_or_expose_untracked_contents() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    stage(dir, "dir/keep.txt", "staged\n");
    fs::write(dir.join("dir/keep.txt"), "unstaged\n").unwrap();
    fs::remove_file(dir.join("dir/delete.txt")).unwrap();
    fs::write(dir.join("untracked.txt"), "untracked-secret").unwrap();
    fs::write(dir.join("ignored.txt"), "ignored-secret").unwrap();
    fs::write(
        dir.join(".gitattributes"),
        "*.txt filter=guard diff=guard\n",
    )
    .unwrap();
    for key in [
        "filter.guard.clean",
        "filter.guard.process",
        "diff.guard.textconv",
        "diff.external",
        "core.fsmonitor",
    ] {
        git(dir, &["config", key, "echo triggered > hook-fired; exit 1"]);
    }
    git(dir, &["config", "filter.guard.required", "true"]);
    let index = fs::read(dir.join(".git/index")).unwrap();
    let before = git(dir, &["rev-parse", "HEAD"]);
    let status = run(&g, &db, &Request::Status).await;
    let diff = run(&g, &db, &Request::Diff).await;
    let log = run(&g, &db, &Request::Log).await;
    assert!(
        status.contains("dir/keep.txt")
            && status.contains("dir/delete.txt")
            && status.contains("untracked.txt"),
        "{status}"
    );
    assert!(!status.contains("ignored.txt"));
    assert!(
        diff.contains("+staged")
            && diff.contains("-staged")
            && diff.contains("+unstaged")
            && diff.contains("-base"),
        "{diff}"
    );
    assert!(log.contains(&before) && log.contains("base"));
    for text in [status, diff, log] {
        assert!(!text.contains("-secret"));
    }
    assert!(!dir.join("hook-fired").exists());
    assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
    assert_eq!(git(dir, &["rev-parse", "HEAD"]), before);
}

#[tokio::test]
async fn clean_status_and_bounded_ordinary_unstaged_diff_without_any_staged_content() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let status = run(&g, &db, &Request::Status).await;
    assert!(!status.contains("dir/"), "{status}");
    let text = "内容\n".repeat(5000);
    fs::write(dir.join("dir/keep.txt"), text).unwrap();
    let diff = run(&g, &db, &Request::Diff).await;
    assert!(diff.contains("+内容") && diff.contains("已截断") && diff.len() <= 16 * 1024);
    assert!(prepare(&g, &db, false, &commit()).await.is_err());
}

#[tokio::test]
async fn replaced_request_or_changed_source_is_never_applied_or_recovered() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let mut p = prepare(&g, &db, false, &branch("topic")).await.unwrap();
    let initial = p.clone();
    p.request = branch("different");
    assert!(apply(&g, &db, false, &p, || panic!()).await.is_err());
    assert!(reconcile(&g, &db, false, &p).await.is_err());
    git(dir, &["branch", "peer"]);
    git(dir, &["symbolic-ref", "HEAD", "refs/heads/peer"]);
    assert!(apply(&g, &db, false, &initial, || panic!()).await.is_err());
    assert!(reconcile(&g, &db, false, &initial).await.is_err());
    assert_eq!(
        git(dir, &["for-each-ref", "--format=%(refname)", "refs/heads/"]),
        "refs/heads/main\nrefs/heads/peer"
    );
}

#[tokio::test]
async fn branch_creation_locks_authorization_and_preserves_the_checkout() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let before = git(dir, &["rev-parse", "HEAD"]);
    for bad in [
        "HEAD",
        "main",
        "-b",
        "topic\nextra",
        "../x",
        "refs/heads/foo",
        "a/b.lock",
        "@{1}",
        "topic;exit",
    ] {
        assert!(
            prepare(&g, &db, false, &branch(bad)).await.is_err(),
            "{bad}"
        );
    }
    let request = branch("topic/new");
    let p = prepare(&g, &db, false, &request).await.unwrap();
    let path = dir.join(".git/refs/heads/topic/new");
    assert!(!path.exists());
    assert!(apply(&g, &db, false, &p, || {
        assert!(path.with_extension("lock").exists());
        assert!(dir.join(".git/refs/heads/main.lock").exists());
        Err("revoked".into())
    })
    .await
    .is_err());
    assert!(!path.exists());
    assert_eq!(reconcile(&g, &db, false, &p).await.unwrap(), None);
    let result = apply(&g, &db, false, &p, || Ok(())).await.unwrap();
    assert!(result.contains(&before));
    assert_eq!(git(dir, &["rev-parse", "refs/heads/topic/new"]), before);
    assert_eq!(git(dir, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(git(dir, &["rev-parse", "HEAD"]), before);
    assert_eq!(reconcile(&g, &db, false, &p).await.unwrap(), Some(result));
    assert!(
        apply(&g, &db, false, &p, || panic!("no second authorization"))
            .await
            .is_err()
    );
    assert!(prepare(&g, &db, false, &request).await.is_err());
}

#[tokio::test]
async fn writes_recheck_staging_group_and_mode_then_recover_without_replaying() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    assert!(prepare(&g, &db, false, &commit()).await.is_err());
    stage(dir, "dir/keep.txt", "first");
    let a = prepare(&g, &db, false, &branch("topic")).await.unwrap();
    let c = prepare(&g, &db, false, &commit()).await.unwrap();
    stage(dir, "dir/keep.txt", "second");
    for stale in [a, c] {
        assert!(apply(&g, &db, false, &stale, || panic!()).await.is_err());
        assert!(reconcile(&g, &db, false, &stale).await.is_err());
    }
    let p = prepare(&g, &db, false, &commit()).await.unwrap();
    let mut other = g.clone();
    other.id.push('2');
    assert!(apply(&other, &db, false, &p, || panic!()).await.is_err());
    assert!(apply(&g, &db, true, &p, || panic!()).await.is_err());
    assert_eq!(reconcile(&g, &db, false, &p).await.unwrap(), None);
    fs::write(dir.join("dir/keep.txt"), "local").unwrap();
    let successful = apply(&g, &db, false, &p, || Ok(())).await.unwrap();
    assert_eq!(git(dir, &["show", "HEAD:dir/keep.txt"]), "second");
    assert_eq!(
        git(dir, &["log", "-1", "--format=%s"]),
        "feat: 提交暂存内容"
    );
    assert_eq!(
        fs::read_to_string(dir.join("dir/keep.txt")).unwrap(),
        "local"
    );
    assert_eq!(
        reconcile(&g, &db, false, &p).await.unwrap(),
        Some(successful)
    );
    assert!(apply(&g, &db, false, &p, || panic!("no second commit"))
        .await
        .is_err());
    assert_eq!(git(dir, &["rev-list", "--count", "HEAD"]), "2");
}
