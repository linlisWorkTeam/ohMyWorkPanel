//! Only disposable repositories, with no inherited index or real author.
use super::*;
use crate::db;
use std::{fs, process::Command};
use tempfile::TempDir;

mod agent;
mod approval;
mod workspace;

fn fixture_git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_ALLOW_PROTOCOL", "")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.fsmonitor=false",
        ]);
    #[cfg(windows)]
    cmd.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
    cmd
}

pub(super) fn git(dir: &Path, args: &[&str]) -> String {
    let out = fixture_git(dir).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{args:?} {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn stage(dir: &Path, name: &str, body: &str) {
    let file = dir.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, body).unwrap();
    let oid = git(dir, &["hash-object", "-w", "--no-filters", "--", name]);
    git(
        dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("100644,{oid},{name}"),
        ],
    );
}

fn setup() -> (TempDir, Group, std::path::PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let db = root.path().join("panel.sqlite3");
    db::init_db(&db).unwrap();
    let conn = db::open_db(&db).unwrap();
    let p = root.path().join("repo");
    fs::create_dir(&p).unwrap();
    git(&p, &["init", "-b", "main"]);
    stage(&p, ".gitignore", "ignored.txt\n");
    stage(&p, "dir/delete.txt", "base");
    stage(&p, "dir/keep.txt", "old");
    git(&p, &["commit", "-m", "base"]);
    conn.execute(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
                  VALUES('git-local','Local',?1,'member',1)",
        [p.to_str().unwrap()],
    )
    .unwrap();
    (root, db::get_group(&conn, "git-local").unwrap(), db)
}

fn entries(path: &Path) -> usize {
    fs::read_dir(path)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            if p.is_dir() {
                entries(&p)
            } else {
                1
            }
        })
        .sum()
}

#[tokio::test]
async fn revoked_authority_aborts_the_prepared_ref_and_releases_git_locks() {
    let (_root, g, db) = setup();
    let p = Path::new(&g.workspace_path);
    stage(p, "a", "first");
    let snapshot = inspect(&g, &db, false).await.unwrap();
    let id = prepare(&g, &db, false, &snapshot, "release").await.unwrap();
    let lock = p.join(".git/refs/heads/main.lock");
    let result = apply(&g, &db, false, &snapshot, &id, || {
        assert!(lock.exists());
        Err("revoked".into())
    })
    .await;
    assert_eq!(result.unwrap_err(), "revoked");
    assert!(!lock.exists());
    assert_eq!(git(p, &["rev-parse", "HEAD"]), snapshot.head);
}

#[tokio::test]
async fn a_different_repository_at_the_same_path_cannot_consume_the_preview() {
    fn copy_folder(source: &Path, to: &Path) {
        fs::create_dir(to).unwrap();
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            let dest = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_folder(&entry.path(), &dest);
            } else {
                fs::copy(entry.path(), dest).unwrap();
            }
        }
    }
    let (root, g, db) = setup();
    let p = Path::new(&g.workspace_path);
    stage(p, "a", "first");
    let snapshot = inspect(&g, &db, false).await.unwrap();
    let id = prepare(&g, &db, false, &snapshot, "release").await.unwrap();
    let saved = root.path().join("saved");
    fs::rename(p, &saved).unwrap();
    copy_folder(&saved, p);
    assert!(head(&g, &db, false, &snapshot).await.is_err());
    assert!(apply(&g, &db, false, &snapshot, &id, || Ok(()))
        .await
        .is_err());
    assert_eq!(git(p, &["rev-parse", "HEAD"]), snapshot.head);
}

#[tokio::test]
async fn a_linked_desktop_checkout_commits_only_the_registered_branch() {
    let (root, mut g, db) = setup();
    let p = Path::new(&g.workspace_path);
    let initial = git(p, &["rev-parse", "HEAD"]);
    let linked = root.path().join("linked");
    git(
        p,
        &[
            "worktree",
            "add",
            "-b",
            "feature/topic",
            linked.to_str().unwrap(),
        ],
    );
    let mut copy = g.clone();
    copy.workspace_path = linked.to_str().unwrap().into();
    stage(&linked, "local", "ready");
    let preview = inspect(&copy, &db, false).await.unwrap();
    let commit = prepare(&copy, &db, false, &preview, "release")
        .await
        .unwrap();
    assert_eq!(preview.branch, "feature/topic");
    apply(&copy, &db, false, &preview, &commit, || Ok(()))
        .await
        .unwrap();
    assert_eq!(git(p, &["rev-parse", "HEAD"]), initial);
    assert_eq!(git(&linked, &["rev-parse", "HEAD"]), commit);
    g.workspace_path = linked.join("dir").to_str().unwrap().into();
    assert!(inspect(&g, &db, false).await.is_err());
}

#[tokio::test]
async fn refuse_unmerged_indexes_and_oversized_previews_without_truncation() {
    use std::{io::Write, process::Stdio};
    let (_root, g, db) = setup();
    let p = Path::new(&g.workspace_path);
    let oid = git(p, &["rev-parse", "HEAD:dir/keep.txt"]);
    let original = fs::read(p.join(".git/index")).unwrap();
    let populate = |input: String| {
        let mut cmd = fixture_git(p)
            .args(["update-index", "--index-info"])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        cmd.stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        assert!(cmd.wait().unwrap().success());
    };
    populate(format!(
        "100644 {oid} 2\tconflicting\n100644 {oid} 3\tconflicting\n"
    ));
    assert!(inspect(&g, &db, false).await.is_err());
    fs::write(p.join(".git/index"), original).unwrap();
    populate(
        (0..257)
            .map(|i| format!("100644 {oid}\tfile-{i}\n"))
            .collect(),
    );
    assert!(inspect(&g, &db, false).await.is_err());
}

#[tokio::test]
async fn a_linked_branch_log_cannot_append_to_a_user_file() {
    let (_root, g, db) = setup();
    let p = Path::new(&g.workspace_path);
    stage(p, "a", "first");
    let preview = inspect(&g, &db, false).await.unwrap();
    let id = prepare(&g, &db, false, &preview, "release").await.unwrap();
    let target = p.join("user-notes");
    fs::hard_link(p.join(".git/logs/refs/heads/main"), &target).unwrap();
    let old = fs::read(&target).unwrap();
    assert!(apply(&g, &db, false, &preview, &id, || Ok(()))
        .await
        .is_err());
    assert_eq!(fs::read(&target).unwrap(), old);
    assert_eq!(git(p, &["rev-parse", "HEAD"]), preview.head);
}

#[tokio::test]
async fn preview_writes_nothing_and_only_the_approved_partial_index_reaches_the_exact_branch() {
    let (_root, g, db) = setup();
    let p = Path::new(&g.workspace_path);
    assert!(inspect(&g, &db, false).await.is_err());
    stage(p, "dir/keep.txt", "staged");
    stage(p, "nested/中文 name.txt", "added");
    git(
        p,
        &["update-index", "--force-remove", "--", "dir/delete.txt"],
    );
    fs::write(p.join("dir/keep.txt"), "unstaged").unwrap();
    fs::write(p.join("ignored.txt"), "ignored").unwrap();
    fs::write(p.join("other"), "untracked").unwrap();
    let index = fs::read(p.join(".git/index")).unwrap();
    let objects = entries(&p.join(".git/objects"));
    let view = inspect(&g, &db, false).await.unwrap();
    assert_eq!(view.branch, "main");
    assert_eq!(
        view.files,
        [
            "D dir/delete.txt",
            "M dir/keep.txt",
            "A nested/中文 name.txt"
        ]
    );
    assert_eq!(entries(&p.join(".git/objects")), objects);
    assert_eq!(head(&g, &db, false, &view).await.unwrap(), view.head);
    let id = prepare(&g, &db, false, &view, "release: 验证")
        .await
        .unwrap();
    assert_eq!(git(p, &["rev-parse", "HEAD"]), view.head);
    assert_eq!(fs::read(p.join(".git/index")).unwrap(), index);
    apply(&g, &db, false, &view, &id, || Ok(())).await.unwrap();
    assert!(apply(&g, &db, false, &view, &id, || Ok(())).await.is_err());
    assert_eq!(head(&g, &db, false, &view).await.unwrap(), id);
    assert_eq!(git(p, &["rev-parse", "HEAD^"]), view.head);
    assert_eq!(git(p, &["show", "HEAD:dir/keep.txt"]), "staged");
    assert_eq!(git(p, &["show", "HEAD:nested/中文 name.txt"]), "added");
    assert_eq!(fs::read(p.join(".git/index")).unwrap(), index);
    assert_eq!(
        git(p, &["log", "-1", "--format=%an <%ae> %s"]),
        "ohMyWorkPanel <panel@localhost> release: 验证"
    );
    assert_eq!(
        git(
            p,
            &[
                "ls-tree",
                "-r",
                "--name-only",
                "HEAD",
                "--",
                "dir/delete.txt",
                "other",
                "ignored.txt"
            ]
        ),
        ""
    );
    for (path, body) in [
        ("dir/keep.txt", "unstaged"),
        ("dir/delete.txt", "base"),
        ("other", "untracked"),
        ("ignored.txt", "ignored"),
    ] {
        assert_eq!(fs::read_to_string(p.join(path)).unwrap(), body);
    }
}

#[tokio::test]
async fn moved_stage_wrong_commit_and_switched_branch_never_move_the_selected_reference() {
    let (_root, g, db) = setup();
    let p = Path::new(&g.workspace_path);
    stage(p, "a", "first");
    let old = inspect(&g, &db, false).await.unwrap();
    let id = prepare(&g, &db, false, &old, "release").await.unwrap();
    stage(p, "a", "second");
    let new = inspect(&g, &db, false).await.unwrap();
    assert_eq!(new.files, old.files);
    assert_ne!(new.digest, old.digest);
    assert!(prepare(&g, &db, false, &old, "release").await.is_err());
    assert!(apply(&g, &db, false, &old, &id, || Ok(())).await.is_err());
    assert!(apply(&g, &db, false, &new, &id, || Ok(())).await.is_err());
    assert!(apply(&g, &db, false, &new, &new.head, || Ok(()))
        .await
        .is_err());
    let commit = prepare(&g, &db, false, &new, "release").await.unwrap();
    git(p, &["branch", "other"]);
    git(p, &["symbolic-ref", "HEAD", "refs/heads/other"]);
    assert!(apply(&g, &db, false, &new, &commit, || Ok(()))
        .await
        .is_err());
    assert_eq!(head(&g, &db, false, &old).await.unwrap(), old.head);
    assert_eq!(
        head(
            &g,
            &db,
            false,
            &Stage {
                branch: "other".into(),
                ..old.clone()
            }
        )
        .await
        .unwrap(),
        old.head
    );
    git(p, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    let lock = p.join(".git/refs/heads/main.lock");
    fs::write(&lock, "existing").unwrap();
    assert!(apply(&g, &db, false, &new, &commit, || Ok(()))
        .await
        .is_err());
    assert_eq!(fs::read_to_string(lock).unwrap(), "existing");
    assert_eq!(git(p, &["rev-parse", "HEAD"]), old.head);
}

#[tokio::test]
async fn no_fallback_alias_or_user_executable_is_permitted() {
    let (_root, g, db) = setup();
    let p = Path::new(&g.workspace_path);
    stage(p, "file.txt", "ready");
    let hook = p.join(".git/hooks/reference-transaction");
    fs::write(&hook, "#!/bin/sh\necho unexpected > hook-fired\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    git(p, &["config", "commit.gpgSign", "true"]);
    git(p, &["config", "gpg.program", "not-a-program"]);
    git(p, &["config", "diff.external", "not-a-program"]);
    git(p, &["config", "core.fsmonitor", "not-a-program"]);
    git(p, &["config", "filter.test.clean", "not-a-program"]);
    git(p, &["config", "filter.test.required", "true"]);
    fs::write(p.join(".gitattributes"), "*.txt filter=test\n").unwrap();
    assert!(inspect(&g, &db, true).await.is_err());
    let s = inspect(&g, &db, false).await.unwrap();
    for m in ["", "-S", "multi\nline", "nul\0byte"] {
        assert!(prepare(&g, &db, false, &s, m).await.is_err());
    }
    let id = prepare(&g, &db, false, &s, "release").await.unwrap();
    assert!(apply(&g, &db, true, &s, &id, || Ok(())).await.is_err());
    apply(&g, &db, false, &s, &id, || Ok(())).await.unwrap();
    assert!(!p.join("hook-fired").exists());
    git(p, &["symbolic-ref", "refs/heads/alias", "refs/heads/main"]);
    assert!(head(
        &g,
        &db,
        false,
        &Stage {
            branch: "alias".into(),
            ..s.clone()
        }
    )
    .await
    .is_err());
    assert!(head(
        &g,
        &db,
        false,
        &Stage {
            branch: "main~1".into(),
            ..s.clone()
        }
    )
    .await
    .is_err());
    git(p, &["symbolic-ref", "HEAD", "refs/heads/alias"]);
    // The fixture's own update-index can refresh unrelated files.
    fs::write(p.join(".gitattributes"), "").unwrap();
    stage(p, "different", "test");
    assert!(inspect(&g, &db, false).await.is_err());
}
