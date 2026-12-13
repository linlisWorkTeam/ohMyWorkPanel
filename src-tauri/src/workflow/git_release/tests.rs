//! Real SQLite and isolated, local repositories only.
mod workspace;

use super::*;
use crate::{db, workflow as wf};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

struct Fixture {
    _root: tempfile::TempDir,
    path: PathBuf,
    repo: PathBuf,
    conn: Connection,
}
fn git(dir: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().to_uppercase().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    let output = cmd
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?} {:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}
fn fixture(with_git: bool) -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let repo = root.path().join("repo");
    let path = root.path().join("panel.sqlite");
    std::fs::create_dir(&repo).unwrap();
    db::init_db(&path).unwrap();
    let mut c = db::open_db(&path).unwrap();
    c.execute(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
      VALUES('g','group',?1,'u','a',1)",
        [repo.to_str().unwrap()],
    )
    .unwrap();
    c.execute_batch(
        "INSERT INTO users(id,username,password_hash,is_admin,created_at)
            VALUES('admin','manager','',1,1),('member','member','',0,1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
            ('u','g','user','Creator','','',1,'seed-user-root'),
            ('a','g','agent','Admin','','',1,NULL),('m','g','user','Member','','',1,'member');
         INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES('a','mock','ready',1);
         INSERT INTO project_versions(id,group_id,name,kind,status,what,created_at,updated_at)
              VALUES('v','g','v1','draft','awaiting_release','offline',1,1);"
    ).unwrap();
    let sha = if with_git {
        git(&repo, &["init", "-b", "main"]);
        git(&repo, &["commit", "--allow-empty", "-m", "initial"]);
        stage(&repo, "preview");
        git(&repo, &["rev-parse", "HEAD"])
    } else {
        "a".repeat(40)
    };
    wf::git_binding::save(
        &c,
        "v",
        Some(&wf::git_binding::Binding {
            kind: "branch".into(),
            value: "main".into(),
            sha,
        }),
    )
    .unwrap();
    wf::acceptance::approve_fixture(&mut c, "v", "u");
    Fixture {
        _root: root,
        path,
        repo,
        conn: c,
    }
}
fn stage(repo: &Path, content: &str) {
    std::fs::write(repo.join("staged.txt"), content).unwrap();
    git(repo, &["update-index", "--add", "--", "staged.txt"]);
}
impl Fixture {
    fn api(&self) -> Versions<'_> {
        Versions {
            path: &self.path,
            user: None,
        }
    }
    fn receipt(&self) -> Receipt {
        board(&self.conn, &wf::list_versions(&self.conn, "g").unwrap())
            .unwrap()
            .remove("v")
            .unwrap()
    }
    fn waiting(&self) {
        assert_eq!(
            wf::get_version(&self.conn, "v").unwrap().status,
            "awaiting_release"
        )
    }
    fn head(&self) -> String {
        git(&self.repo, &["rev-parse", "HEAD"])
    }
}

#[test]
fn confirmed_git_binding_rejects_the_old_release_path() {
    let f = fixture(false);
    for tag in [None, Some("manual".into())] {
        assert!(wf::mark_released(&f.conn, "v", tag).is_err());
    }
    f.waiting();
}

#[tokio::test]
async fn panel_needs_explicit_actor_scoped_authorization_but_no_git_or_runner() {
    let f = fixture(false);
    let member = Versions {
        path: &f.path,
        user: Some("member"),
    };
    let manager = Versions {
        path: &f.path,
        user: Some("admin"),
    };
    assert!(matches!(
        member.preview_git_release("v", "panel").await,
        Err(Error::Denied(_))
    ));
    assert!(manager.preview_git_release("v", "push").await.is_err());
    let p = manager.preview_git_release("v", "panel").await.unwrap();
    assert!(p.files.is_empty() && p.branch.is_none() && p.head.is_none());
    assert!(f
        .api()
        .confirm_git_release("v", &p.preview_id)
        .await
        .is_err());
    f.waiting();
    let released = manager
        .confirm_git_release("v", &p.preview_id)
        .await
        .unwrap();
    assert_eq!(released.status, "released");
    assert_eq!(f.receipt().mode, "panel");
    assert!(f.receipt().commit.is_none());
    assert!(manager
        .confirm_git_release("v", &p.preview_id)
        .await
        .is_err());
    assert!(!f.repo.join(".git").exists());
}

#[tokio::test]
async fn preview_cannot_follow_another_repository_binding_or_report() {
    for mutation in [
        "UPDATE groups SET workspace_path='different' WHERE id='g'",
        "UPDATE project_versions SET git_sha='different' WHERE id='v'",
        "UPDATE project_versions SET what='new requirement' WHERE id='v'",
        "DELETE FROM app_settings WHERE key='version.acceptance.v'",
        "UPDATE users SET is_admin=0 WHERE id='admin'",
    ] {
        let f = fixture(false);
        let manager = Versions {
            path: &f.path,
            user: Some("admin"),
        };
        let preview = manager.preview_git_release("v", "panel").await.unwrap();
        f.conn.execute_batch(mutation).unwrap();
        assert!(
            manager
                .confirm_git_release("v", &preview.preview_id)
                .await
                .is_err(),
            "{mutation}"
        );
        f.waiting();
    }
}

#[tokio::test]
async fn interrupted_publication_recovers_only_the_original_sha_without_recommitting() {
    let f = fixture(true);
    let p = f.api().preview_git_release("v", "commit").await.unwrap();
    let old = f.head();
    assert_eq!(p.head.as_ref(), Some(&old));
    assert_eq!(p.branch.as_deref(), Some("main"));
    assert_eq!(p.files.len(), 1);
    f.conn
        .execute_batch(
            "CREATE TRIGGER interrupt_release BEFORE UPDATE ON project_versions
        WHEN NEW.status='released' BEGIN SELECT RAISE(ABORT,'interrupt'); END;",
        )
        .unwrap();
    assert!(f
        .api()
        .confirm_git_release("v", &p.preview_id)
        .await
        .is_err());
    let committed = f.head();
    assert_ne!(committed, old);
    assert_eq!(f.receipt().status, "pending");
    assert!(f.receipt().commit.is_none());
    f.waiting();
    f.conn
        .execute_batch("DROP TRIGGER interrupt_release")
        .unwrap();
    assert!(f.api().preview_git_release("v", "panel").await.is_err());
    assert!(f.api().set_git("v", None).await.is_err());
    assert!(wf::mark_released(&f.conn, "v", None).is_err());
    assert!(f
        .api()
        .confirm_git_release("v", &p.preview_id)
        .await
        .is_err());
    git(&f.repo, &["commit", "--allow-empty", "-m", "external"]);
    assert!(f.api().recover_git_release("v").await.is_err());
    assert_eq!(f.receipt().status, "pending");
    f.waiting();
    let moved = f.head();
    git(
        &f.repo,
        &["update-ref", "refs/heads/main", &committed, &moved],
    );
    stage(&f.repo, "later changes");
    let released = f.api().recover_git_release("v").await.unwrap();
    assert_eq!(released.status, "released");
    assert_eq!(f.head(), committed);
    assert_eq!(f.receipt().commit.as_ref(), Some(&committed));
    assert_eq!(git(&f.repo, &["show", "HEAD:staged.txt"]), "preview");
    assert_eq!(git(&f.repo, &["show", ":staged.txt"]), "later changes");
    assert!(f.api().recover_git_release("v").await.is_err());
}
#[tokio::test]
async fn stale_staging_cannot_replay_even_after_restoring_the_same_bytes() {
    let f = fixture(true);
    let old = f.head();
    let p = f.api().preview_git_release("v", "commit").await.unwrap();
    stage(&f.repo, "other work");
    assert!(f
        .api()
        .confirm_git_release("v", &p.preview_id)
        .await
        .is_err());
    assert_eq!(f.head(), old);
    assert_eq!(f.receipt().status, "failed");
    assert!(f.receipt().commit.is_none());
    f.waiting();
    stage(&f.repo, "preview");
    assert!(f
        .api()
        .confirm_git_release("v", &p.preview_id)
        .await
        .is_err());
    let p = f.api().preview_git_release("v", "commit").await.unwrap();
    let a = f.api();
    let b = f.api();
    let (a, b) = tokio::join!(
        a.confirm_git_release("v", &p.preview_id),
        b.confirm_git_release("v", &p.preview_id)
    );
    assert_ne!(a.is_ok(), b.is_ok(), "{a:?} {b:?}");
    assert_eq!(git(&f.repo, &["rev-list", "--count", "HEAD"]), "2");
    assert_eq!(f.receipt().status, "released");
}

#[tokio::test]
async fn an_outdated_preview_cannot_be_replayed_even_if_the_workspace_returns() {
    let f = fixture(false);
    let api = f.api();
    let p = api.preview_git_release("v", "panel").await.unwrap();
    f.conn
        .execute("UPDATE groups SET workspace_path='other'", [])
        .unwrap();
    assert!(api.confirm_git_release("v", &p.preview_id).await.is_err());
    f.conn
        .execute(
            "UPDATE groups SET workspace_path=?1",
            [f.repo.to_str().unwrap()],
        )
        .unwrap();
    assert!(api.confirm_git_release("v", &p.preview_id).await.is_err());
    let p = api.preview_git_release("v", "panel").await.unwrap();
    api.confirm_git_release("v", &p.preview_id).await.unwrap();
    let n:i64=f.conn.query_row("SELECT COUNT(*) FROM app_settings WHERE key LIKE 'version.git-release.audit.%'
        AND json_extract(value,'$.actor')='seed-user-root' AND json_extract(value,'$.receipt.status')='released'",[],|r|r.get(0)).unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn unfinished_preparation_cannot_be_recovered_while_the_writer_is_alive() {
    let f = fixture(false);
    let api = f.api();
    api.preview_git_release("v", "panel").await.unwrap();
    let mut op = read(&f.conn, &api.release_preview_key("v"))
        .unwrap()
        .unwrap();
    op.stage = Some(Destination::Branch(Stage {
        branch: "main".into(),
        head: "a".repeat(40),
        digest: "digest".into(),
        files: vec!["A file".into()],
    }));
    op.status = "pending".into();
    op.persist(&f.conn, None).unwrap();
    discard(&f.conn, "v").unwrap();
    let guard = acquire(&f.path, "v").unwrap();
    assert!(api.recover_git_release("v").await.is_err());
    assert_eq!(f.receipt().status, "pending");
    assert!(api.preview_git_release("v", "panel").await.is_err());
    drop(guard);
    f.conn
        .execute("UPDATE groups SET workspace_path='moved' WHERE id='g'", [])
        .unwrap();
    assert!(api.recover_git_release("v").await.is_err());
    assert_eq!(f.receipt().status, "failed");
    f.waiting();
    assert!(api.preview_git_release("v", "panel").await.is_ok());
}

#[tokio::test]
async fn failure_to_persist_the_intended_commit_cannot_change_a_branch() {
    let f = fixture(true);
    let api = f.api();
    let p = api.preview_git_release("v", "commit").await.unwrap();
    let before = f.head();
    f.conn.execute_batch("CREATE TRIGGER disk_full BEFORE UPDATE ON app_settings
        WHEN NEW.key='version.git-release.operation.v' AND json_extract(NEW.value,'$.expected') IS NOT NULL
        BEGIN SELECT RAISE(ABORT,'disk full'); END;").unwrap();
    assert!(api.confirm_git_release("v", &p.preview_id).await.is_err());
    assert_eq!(f.head(), before);
    f.waiting();
    f.conn.execute_batch("DROP TRIGGER disk_full").unwrap();
    assert!(api.recover_git_release("v").await.is_err());
    assert_eq!(f.receipt().status, "failed");
    assert_eq!(f.head(), before);
    let p = api.preview_git_release("v", "panel").await.unwrap();
    api.confirm_git_release("v", &p.preview_id).await.unwrap();
    assert_eq!(f.head(), before);
    assert_eq!(f.receipt().status, "released");
    assert_eq!(f.receipt().mode, "panel");
}

#[tokio::test]
async fn a_different_branch_with_the_same_head_still_requires_rebinding() {
    let f = fixture(true);
    let initial = f.head();
    git(&f.repo, &["branch", "other", &initial]);
    git(&f.repo, &["symbolic-ref", "HEAD", "refs/heads/other"]);
    assert!(f.api().preview_git_release("v", "commit").await.is_err());
    f.waiting();
    let panel = f.api().preview_git_release("v", "panel").await.unwrap();
    f.api()
        .confirm_git_release("v", &panel.preview_id)
        .await
        .unwrap();
    assert_eq!(f.head(), initial);
}

#[tokio::test]
async fn a_replaced_approval_needs_an_explicit_reconciliation_by_the_informed_manager() {
    let mut f = fixture(true);
    let p = f.api().preview_git_release("v", "commit").await.unwrap();
    f.conn
        .execute_batch(
            "CREATE TRIGGER stop_completion BEFORE UPDATE ON project_versions
        WHEN NEW.status='released' BEGIN SELECT RAISE(ABORT,'interrupted'); END;",
        )
        .unwrap();
    assert!(f
        .api()
        .confirm_git_release("v", &p.preview_id)
        .await
        .is_err());
    let committed = f.head();
    let op = read(&f.conn, &operation_key("v")).unwrap().unwrap();
    assert_eq!(op.expected.as_ref(), Some(&committed));
    f.conn
        .execute_batch(
            "DROP TRIGGER stop_completion;
        UPDATE project_versions SET what='new scope' WHERE id='v';",
        )
        .unwrap();
    assert!(f.api().recover_git_release("v").await.is_err());
    assert!(f.receipt().reason.contains("终验已失效"));
    wf::acceptance::approve_fixture(&mut f.conn, "v", "u");
    // Reaching the original automatic completion callback after a report
    // replacement must not silently publish on the new authorization.
    assert!(f
        .api()
        .reconcile_head(&op, Some(&committed), None, false)
        .is_err());
    let notice = f.receipt();
    assert_eq!(notice.status, "pending");
    assert!(notice.commit.is_none());
    assert!(notice.reason.contains(&op.scope.report) && notice.reason.contains(&committed));
    f.waiting();
    let latest = Scope::verified(&f.conn, &db::get_group(&f.conn, "g").unwrap(), "v").unwrap();
    assert_ne!(latest.report, op.scope.report);
    assert!(notice.reason.contains(&latest.report));
    let manager = Versions {
        path: &f.path,
        user: Some("admin"),
    };
    assert!(manager
        .reconcile_head(&op, Some(&committed), None, true)
        .is_err());
    f.waiting();
    assert!(f.api().recover_git_release("v").await.is_err());
    assert_eq!(
        f.api().recover_git_release("v").await.unwrap().status,
        "released"
    );
    assert_eq!(f.head(), committed);
}

fn share_repository(f: &mut Fixture) {
    f.conn.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
           SELECT 'h','other',workspace_path,'x','b',1 FROM groups WHERE id='g';
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
            ('x','h','user','Creator','','',1,'seed-user-root'),('b','h','agent','Admin','','',1,NULL);
         INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES('b','mock','ready',1);
         INSERT INTO project_versions(id,group_id,name,kind,status,what,created_at,updated_at)
              VALUES('second','h','v1','draft','awaiting_release','offline',1,1);"
    ).unwrap();
    let binding = git_binding::bindings(&f.conn, "g")
        .unwrap()
        .remove("v")
        .unwrap();
    git_binding::save(&f.conn, "second", Some(&binding)).unwrap();
    wf::acceptance::approve_fixture(&mut f.conn, "second", "x");
}

#[tokio::test]
async fn a_second_group_sharing_the_repo_has_its_own_lock_and_preview() {
    let mut f = fixture(true);
    share_repository(&mut f);
    let first = f.api().preview_git_release("v", "commit").await.unwrap();
    let second = f
        .api()
        .preview_git_release("second", "commit")
        .await
        .unwrap();
    assert!(f
        .api()
        .confirm_git_release("second", &first.preview_id)
        .await
        .is_err());
    let guard = acquire(&f.path, "v").unwrap();
    assert!(acquire(&f.path, "v").is_err());
    f.api()
        .confirm_git_release("second", &second.preview_id)
        .await
        .unwrap();
    drop(guard);
    assert!(f
        .api()
        .confirm_git_release("v", &first.preview_id)
        .await
        .is_err());
    f.waiting();
    assert_eq!(f.receipt().status, "failed");
    assert_eq!(git(&f.repo, &["rev-list", "--count", "HEAD"]), "2");
}

async fn revoke_before_write(mode: &str) {
    let f = fixture(true);
    let initial = f.head();
    let preview = f.api().preview_git_release("v", mode).await.unwrap();
    f.conn.execute_batch("CREATE TRIGGER revoke AFTER UPDATE ON app_settings
        WHEN NEW.key='version.git-release.operation.v' AND json_extract(NEW.value,'$.expected') IS NOT NULL
        BEGIN UPDATE groups SET archived=1 WHERE id='g'; END;").unwrap();
    assert!(f
        .api()
        .confirm_git_release("v", &preview.preview_id)
        .await
        .is_err());
    let reserved = read(&f.conn, &operation_key("v")).unwrap().unwrap();
    assert_eq!(reserved.status, "pending");
    assert!(reserved.expected.is_some());
    f.conn
        .execute_batch("DROP TRIGGER revoke;UPDATE groups SET archived=0 WHERE id='g'")
        .unwrap();
    assert_eq!(f.head(), initial);
    assert!(git(&f.repo, &["for-each-ref", "refs/ohmyworkpanel/releases/"]).is_empty());
    assert!(f.api().recover_git_release("v").await.is_err());
    assert_eq!(f.receipt().status, "failed");
    f.waiting();
}

#[tokio::test]
async fn revocation_after_journaling_stops_before_the_branch_update() {
    revoke_before_write("commit").await;
}

#[test]
fn duplicate_handle_does_not_extend_or_unlock_a_release_claim() {
    let db = tempfile::NamedTempFile::new().unwrap();
    let first = acquire(db.path(), "v").unwrap();
    let duplicate = first.duplicate_handle();
    assert!(acquire(db.path(), "v").is_err());
    drop(first);
    let second = acquire(db.path(), "v").unwrap();
    drop(duplicate);
    assert!(acquire(db.path(), "v").is_err());
    drop(second);
    assert!(acquire(db.path(), "v").is_ok());
}
