use super::*;
use std::fs;

fn reference(preview: &Preview) -> String {
    let wire = serde_json::to_value(preview).unwrap();
    assert_eq!(wire["mode"], "workspace");
    let name = wire["snapshotRef"].as_str().unwrap();
    let digest = name.strip_prefix("refs/ohmyworkpanel/releases/").unwrap();
    assert_eq!(digest.len(), 64);
    assert!(digest
        .bytes()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    name.to_owned()
}

#[tokio::test]
async fn workspace_requires_current_manager_even_after_journaling() {
    let f = fixture(true);
    let member = Versions {
        path: &f.path,
        user: Some("member"),
    };
    assert!(matches!(
        member.preview_git_release("v", "workspace").await,
        Err(Error::Denied(_))
    ));
    revoke_before_write("workspace").await;
}

#[tokio::test]
async fn shared_directory_has_independent_snapshots_without_changing_branch_index_or_disk() {
    let mut f = fixture(true);
    share_repository(&mut f);
    let base = f.head();
    let index = fs::read(f.repo.join(".git/index")).unwrap();
    fs::write(f.repo.join("staged.txt"), "on disk").unwrap();
    fs::write(f.repo.join("other.txt"), "another group").unwrap();
    fs::write(f.repo.join(".gitignore"), "*.local\n").unwrap();
    fs::write(f.repo.join("secret.local"), "private").unwrap();
    let api = f.api();
    let first = api.preview_git_release("v", "workspace").await.unwrap();
    let second = api
        .preview_git_release("second", "workspace")
        .await
        .unwrap();
    let a = reference(&first);
    let b = reference(&second);
    // Stable SHA-256 of the group/version pair ["g","v"], independent of paths and time.
    assert_eq!(a, "refs/ohmyworkpanel/releases/ff741eb6600cee6eaa2f71426533b5a13954afbfd0c43f7b7fd983b257bcbf1d");
    assert_ne!(a, b);
    assert_eq!(first.head.as_ref(), Some(&base));
    assert_eq!(first.branch.as_deref(), Some("main"));
    assert_eq!(first.files, second.files);
    assert!(first.files.iter().any(|s| s == "A other.txt"));
    assert!(!first.files.iter().any(|s| s.contains("secret.local")));
    assert!(api
        .confirm_git_release("v", &second.preview_id)
        .await
        .is_err());
    let guard = acquire(&f.path, "v").unwrap();
    api.confirm_git_release("second", &second.preview_id)
        .await
        .unwrap();
    drop(guard);
    api.confirm_git_release("v", &first.preview_id)
        .await
        .unwrap();
    assert!(api
        .confirm_git_release("v", &first.preview_id)
        .await
        .is_err());
    for name in [&a, &b] {
        assert_eq!(git(&f.repo, &["rev-parse", &format!("{name}^")]), base);
        assert_eq!(
            git(&f.repo, &["show", &format!("{name}:staged.txt")]),
            "on disk"
        );
        assert_eq!(
            git(&f.repo, &["show", &format!("{name}:other.txt")]),
            "another group"
        );
        assert!(!git(&f.repo, &["ls-tree", "-r", "--name-only", name]).contains("secret.local"));
    }
    let receipt = serde_json::to_value(f.receipt()).unwrap();
    assert_eq!(receipt["mode"], "workspace");
    assert_eq!(receipt["snapshotRef"], a);
    assert_eq!(receipt["commit"], git(&f.repo, &["rev-parse", &a]));
    let audited: i64 = f
        .conn
        .query_row(
            "SELECT COUNT(*) FROM app_settings WHERE key LIKE 'version.git-release.audit.%'
         AND json_extract(value, '$.versionId')='v'
         AND json_extract(value, '$.receipt.status')='released'
         AND json_extract(value, '$.receipt.snapshotRef')=?1
         AND json_extract(value, '$.expected')=?2
         AND json_extract(value, '$.head')=?3",
            [&a, receipt["commit"].as_str().unwrap(), &base],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audited, 1);
    assert_eq!(f.head(), base);
    assert_eq!(fs::read(f.repo.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read(f.repo.join("staged.txt")).unwrap(), b"on disk");
}

#[tokio::test]
async fn stale_disk_preview_is_consumed_and_existing_ref_is_never_replaced() {
    let f = fixture(true);
    let api = f.api();
    let preview = api.preview_git_release("v", "workspace").await.unwrap();
    let name = reference(&preview);
    fs::write(f.repo.join("staged.txt"), "unreviewed").unwrap();
    assert!(api
        .confirm_git_release("v", &preview.preview_id)
        .await
        .is_err());
    assert_eq!(f.receipt().status, "failed");
    fs::write(f.repo.join("staged.txt"), "preview").unwrap();
    assert!(api
        .confirm_git_release("v", &preview.preview_id)
        .await
        .is_err());
    let next = api.preview_git_release("v", "workspace").await.unwrap();
    assert_eq!(reference(&next), name);
    let base = f.head();
    git(&f.repo, &["update-ref", &name, &base]);
    assert!(api
        .confirm_git_release("v", &next.preview_id)
        .await
        .is_err());
    assert_eq!(git(&f.repo, &["rev-parse", &name]), base);
    assert_eq!(f.receipt().status, "pending");
    assert!(api.preview_git_release("v", "panel").await.is_err());
    f.waiting();
}

async fn interrupted_snapshot() -> (Fixture, String, String) {
    let f = fixture(true);
    let api = f.api();
    let preview = api.preview_git_release("v", "workspace").await.unwrap();
    let name = reference(&preview);
    f.conn
        .execute_batch(
            "CREATE TRIGGER interrupt_snapshot BEFORE UPDATE ON project_versions
        WHEN NEW.status='released' BEGIN SELECT RAISE(ABORT,'interrupt'); END;",
        )
        .unwrap();
    assert!(api
        .confirm_git_release("v", &preview.preview_id)
        .await
        .is_err());
    f.conn
        .execute_batch("DROP TRIGGER interrupt_snapshot")
        .unwrap();
    let op = read(&f.conn, &operation_key("v")).unwrap().unwrap();
    assert_eq!(op.status, "pending");
    assert_eq!(f.receipt().snapshot_ref, Some(name.clone()));
    let commit = op.expected.unwrap();
    assert_eq!(git(&f.repo, &["rev-parse", &name]), commit);
    assert_ne!(f.head(), commit);
    assert!(api.preview_git_release("v", "panel").await.is_err());
    assert!(api
        .confirm_git_release("v", &preview.preview_id)
        .await
        .is_err());
    f.waiting();
    (f, name, commit)
}

#[tokio::test]
async fn restart_checks_only_the_original_snapshot_and_never_advances_a_branch() {
    let (f, name, committed) = interrupted_snapshot().await;
    let api = f.api();
    let base = f.head();
    git(&f.repo, &["update-ref", &name, &base, &committed]);
    // Even an exact match on the original branch cannot substitute for the snapshot.
    git(
        &f.repo,
        &["update-ref", "refs/heads/main", &committed, &base],
    );
    assert!(api.recover_git_release("v").await.is_err());
    let pending = f.receipt();
    assert_eq!(pending.status, "pending");
    assert!(pending.reason.contains(&name) && pending.reason.contains(&committed));
    assert_eq!(git(&f.repo, &["rev-parse", &name]), base);
    git(
        &f.repo,
        &["update-ref", "refs/heads/main", &base, &committed],
    );
    git(&f.repo, &["update-ref", &name, &committed, &base]);
    stage(&f.repo, "later");
    assert_eq!(
        api.recover_git_release("v").await.unwrap().status,
        "released"
    );
    assert_eq!(f.receipt().commit.as_ref(), Some(&committed));
    assert_eq!(git(&f.repo, &["rev-parse", &name]), committed);
    assert_eq!(f.head(), base);
    assert_eq!(git(&f.repo, &["show", ":staged.txt"]), "later");
    assert!(api.recover_git_release("v").await.is_err());
}

#[tokio::test]
async fn missing_snapshot_closes_the_attempt_but_unreadable_repository_stays_pending() {
    let (f, name, committed) = interrupted_snapshot().await;
    let api = f.api();
    let git_dir = f.repo.join(".git");
    let hidden = f.repo.join("unavailable");
    fs::rename(&git_dir, &hidden).unwrap();
    assert!(api.recover_git_release("v").await.is_err());
    assert_eq!(f.receipt().status, "pending");
    assert!(f.receipt().reason.contains(&name));
    fs::rename(&hidden, &git_dir).unwrap();
    git(&f.repo, &["update-ref", "-d", &name, &committed]);
    assert!(api.recover_git_release("v").await.is_err());
    f.waiting();
    assert_eq!(f.receipt().status, "failed");
    assert!(git(&f.repo, &["for-each-ref", &name]).is_empty());
    assert!(api.recover_git_release("v").await.is_err());
    let fresh = api.preview_git_release("v", "workspace").await.unwrap();
    assert_eq!(reference(&fresh), name);
}

#[tokio::test]
async fn legacy_stage_and_panel_records_keep_their_original_scope() {
    let f = fixture(true);
    let api = f.api();
    let key = api.release_preview_key("v");
    let panel = api.preview_git_release("v", "panel").await.unwrap();
    assert!(panel.snapshot_ref.is_none());
    let preview = api.preview_git_release("v", "commit").await.unwrap();
    assert!(preview.snapshot_ref.is_none());
    let raw = db::get_setting_str(&f.conn, &key).unwrap().unwrap();
    let mut old: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let original: Stage = serde_json::from_value(old["stage"].clone()).unwrap();
    assert_eq!(original.head, f.head());
    old.as_object_mut().unwrap().remove("acknowledged");
    db::set_setting_str(&f.conn, &key, &old.to_string()).unwrap();
    fs::write(f.repo.join("staged.txt"), "must remain unstaged").unwrap();
    api.confirm_git_release("v", &preview.preview_id)
        .await
        .unwrap();
    assert_eq!(git(&f.repo, &["show", "HEAD:staged.txt"]), "preview");
    assert_eq!(f.receipt().mode, "commit");
    assert!(f.receipt().snapshot_ref.is_none());
    assert!(git(&f.repo, &["for-each-ref", "refs/ohmyworkpanel/releases/"]).is_empty());
}

#[tokio::test]
async fn foreign_or_unsafe_snapshot_references_cannot_change_a_preview_target() {
    let f = fixture(true);
    let api = f.api();
    let preview = api.preview_git_release("v", "workspace").await.unwrap();
    let key = api.release_preview_key("v");
    let raw = db::get_setting_str(&f.conn, &key).unwrap().unwrap();
    let mut record: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert!(serde_json::from_value::<Stage>(record["stage"].clone()).is_err());
    let mut other = read(&f.conn, &key).unwrap().unwrap().scope;
    other.group = "not-g".into();
    let old = f.head();
    for bad in ["refs/heads/main".into(), other.snapshot_ref().unwrap()] {
        record["stage"]["reference"] = serde_json::Value::String(bad);
        db::set_setting_str(&f.conn, &key, &record.to_string()).unwrap();
        assert!(api
            .confirm_git_release("v", &preview.preview_id)
            .await
            .is_err());
        f.waiting();
    }
    assert_eq!(f.head(), old);
    assert!(git(&f.repo, &["for-each-ref", "refs/ohmyworkpanel/releases/"]).is_empty());
}

#[tokio::test]
async fn a_replaced_workspace_preview_cannot_expand_a_later_staged_commit() {
    let f = fixture(true);
    let api = f.api();
    let old = f.head();
    fs::write(f.repo.join("new.txt"), "not staged").unwrap();
    let workspace = api.preview_git_release("v", "workspace").await.unwrap();
    let staged = api.preview_git_release("v", "commit").await.unwrap();
    assert!(api
        .confirm_git_release("v", &workspace.preview_id)
        .await
        .is_err());
    assert_eq!(f.head(), old);
    api.confirm_git_release("v", &staged.preview_id)
        .await
        .unwrap();
    assert_ne!(f.head(), old);
    assert!(f.receipt().snapshot_ref.is_none());
    assert_eq!(
        git(&f.repo, &["ls-tree", "-r", "--name-only", "HEAD"]),
        "staged.txt"
    );
    assert!(git(&f.repo, &["for-each-ref", "refs/ohmyworkpanel/releases/"]).is_empty());
}
