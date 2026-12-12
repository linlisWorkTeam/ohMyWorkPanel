use super::{entries, fs, git, setup, stage, Path};
use crate::workflow::git_local::workspace::*;

fn reference(ch: char) -> String {
    format!("refs/ohmyworkpanel/releases/{}", ch.to_string().repeat(64))
}

#[tokio::test]
async fn snapshot_saves_exact_disk_bytes_including_shared_edits_and_never_updates_the_index() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let old = git(dir, &["rev-parse", "HEAD"]);
    stage(dir, "dir/keep.txt", "staged only");
    fs::write(dir.join("dir/keep.txt"), b"shared\r\nfinal\r\n").unwrap();
    fs::remove_file(dir.join("dir/delete.txt")).unwrap();
    fs::write(dir.join("untracked.bin"), b"\0\xff\x80blob").unwrap();
    fs::write(dir.join("ignored.txt"), "ignore").unwrap();
    fs::write(dir.join(".git/info/exclude"), "excluded.*\n").unwrap();
    fs::write(dir.join("excluded.txt"), "secret").unwrap();
    fs::write(dir.join(".gitattributes"), "*.txt filter=bad text eol=lf\n").unwrap();
    for key in ["filter.bad.clean", "filter.bad.process", "core.fsmonitor"] {
        git(dir, &["config", key, "echo triggered > bad-hook; exit 1"]);
    }
    git(dir, &["config", "filter.bad.required", "true"]);
    let index = fs::read(dir.join(".git/index")).unwrap();
    let count = entries(&dir.join(".git/objects"));
    let s = inspect(&g, &db, false).await.unwrap();
    assert_eq!(
        s.files,
        [
            "A .gitattributes",
            "D dir/delete.txt",
            "M dir/keep.txt",
            "A untracked.bin"
        ]
    );
    assert_eq!(entries(&dir.join(".git/objects")), count);
    let id = prepare(&g, &db, false, &s, "release: shared")
        .await
        .unwrap();
    for r in [reference('a'), reference('b')] {
        assert_eq!(head(&g, &db, false, &s, &r).await.unwrap(), None);
        apply(&g, &db, false, &s, &id, &r, || Ok(())).await.unwrap();
        assert_eq!(
            head(&g, &db, false, &s, &r).await.unwrap(),
            Some(id.clone())
        );
        assert!(apply(&g, &db, false, &s, &id, &r, || panic!())
            .await
            .is_err());
        assert_eq!(git(dir, &["rev-parse", &r]), id);
    }
    assert_eq!(git(dir, &["rev-parse", &format!("{id}^")]), old);
    for path in ["dir/keep.txt", "untracked.bin"] {
        let actual = git(dir, &["rev-parse", &format!("{id}:{path}")]);
        assert_eq!(
            actual,
            git(dir, &["hash-object", "--no-filters", "--", path])
        );
    }
    assert_eq!(
        git(dir, &["ls-tree", "-r", "--name-only", &id]),
        ".gitattributes\n.gitignore\ndir/keep.txt\nuntracked.bin"
    );
    assert_eq!(git(dir, &["rev-parse", "HEAD"]), old);
    assert_eq!(git(dir, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert_eq!(fs::read(dir.join(".git/index")).unwrap(), index);
    assert_eq!(git(dir, &["show", ":dir/keep.txt"]), "staged only");
    assert_eq!(
        fs::read(dir.join("dir/keep.txt")).unwrap(),
        b"shared\r\nfinal\r\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("excluded.txt")).unwrap(),
        "secret"
    );
    assert!(!dir.join("bad-hook").exists());
}

#[tokio::test]
async fn root_panel_state_is_neither_added_nor_updated_or_removed() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    stage(dir, ".ohmyworkpanel/old", "committed");
    stage(dir, ".ohmyworkpanel/missing", "keep");
    git(dir, &["commit", "-m", "preexisting"]);
    fs::write(dir.join(".ohmyworkpanel/old"), "private").unwrap();
    fs::write(dir.join(".ohmyworkpanel/new"), "private").unwrap();
    fs::remove_file(dir.join(".ohmyworkpanel/missing")).unwrap();
    fs::write(dir.join("code"), "normal change").unwrap();
    let s = inspect(&g, &db, false).await.unwrap();
    assert_eq!(s.files, ["A code"]);
    let id = prepare(&g, &db, false, &s, "release").await.unwrap();
    assert_eq!(
        git(dir, &["rev-parse", &format!("{id}:.ohmyworkpanel")]),
        git(dir, &["rev-parse", "HEAD:.ohmyworkpanel"])
    );
}

#[tokio::test]
async fn workspace_rejects_stale_content_lost_authority_or_an_unsafe_reference() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    assert!(inspect(&g, &db, false).await.is_err());
    fs::write(dir.join("new"), b"abc").unwrap();
    let s = inspect(&g, &db, false).await.unwrap();
    let r = reference('a');
    fs::write(dir.join("new"), b"xyz").unwrap();
    assert!(prepare(&g, &db, false, &s, "stale").await.is_err());
    fs::write(dir.join("new"), b"abc").unwrap();
    let id = prepare(&g, &db, false, &s, "release").await.unwrap();
    fs::write(dir.join("more"), "late edit").unwrap();
    assert!(apply(&g, &db, false, &s, &id, &r, || panic!())
        .await
        .is_err());
    fs::remove_file(dir.join("more")).unwrap();
    assert!(apply(&g, &db, false, &s, &id, &r, || {
        assert!(dir.join(".git").join(format!("{r}.lock")).exists());
        assert!(!dir.join(".git/index.lock").exists());
        assert!(!dir.join(".git/refs/heads/main.lock").exists());
        Err("revoked".into())
    })
    .await
    .is_err());
    assert_eq!(head(&g, &db, false, &s, &r).await.unwrap(), None);
    for invalid in [
        reference('A'),
        reference('g'),
        "refs/heads/main".into(),
        "refs/ohmyworkpanel/releases/a".into(),
    ] {
        assert!(head(&g, &db, false, &s, &invalid).await.is_err());
        assert!(apply(&g, &db, false, &s, &id, &invalid, || panic!())
            .await
            .is_err());
    }
    let refpath = dir.join(".git").join(&r);
    fs::create_dir_all(refpath.parent().unwrap()).unwrap();
    fs::write(&refpath, b"ref: refs/heads/main\n").unwrap();
    assert!(head(&g, &db, false, &s, &r).await.is_err());
    assert!(apply(&g, &db, false, &s, &id, &r, || panic!())
        .await
        .is_err());
    fs::write(&refpath, b"broken").unwrap();
    assert!(head(&g, &db, false, &s, &r).await.is_err());
}

#[tokio::test]
async fn a_custom_exclusion_file_must_not_be_ignored_or_loaded_from_outside() {
    let (root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let rules = root.path().join("outside.exclude");
    fs::write(&rules, "private.txt\n").unwrap();
    git(
        dir,
        &["config", "core.excludesFile", rules.to_str().unwrap()],
    );
    fs::write(dir.join("private.txt"), "not public").unwrap();
    let err = inspect(&g, &db, false).await.unwrap_err();
    assert!(err.contains("排除"));
    assert!(!err.contains("outside.exclude"));
}

#[tokio::test]
async fn nested_ignore_rules_and_literal_file_names_are_preserved() {
    let (_root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    fs::write(dir.join("dir/.gitignore"), "*.secret\n").unwrap();
    fs::write(dir.join("dir/private.secret"), "not included").unwrap();
    fs::write(dir.join("dir/ignored.txt"), "not included").unwrap();
    fs::write(dir.join("dir/[UI] 入口.rs"), "included").unwrap();
    let s = inspect(&g, &db, false).await.unwrap();
    assert_eq!(s.files, ["A dir/.gitignore", "A dir/[UI] 入口.rs"]);
    fs::write(dir.join("dir/.gitignore"), "").unwrap();
    assert!(prepare(&g, &db, false, &s, "stale").await.is_err());
}

#[tokio::test]
async fn initial_empty_commit_without_an_index_can_snapshot_new_files() {
    let (root, mut g, db) = setup();
    let dir = root.path().join("empty");
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-b", "main"]);
    let tree = git(&dir, &["mktree"]);
    let initial = git(&dir, &["commit-tree", &tree, "-m", "initial"]);
    git(&dir, &["update-ref", "refs/heads/main", &initial]);
    g.workspace_path = dir.to_str().unwrap().into();
    fs::write(dir.join("main.rs"), b"fn main() {}").unwrap();
    assert!(!dir.join(".git/index").exists());
    let s = inspect(&g, &db, false).await.unwrap();
    assert_eq!(s.files, ["A main.rs"]);
    let id = prepare(&g, &db, false, &s, "release").await.unwrap();
    apply(&g, &db, false, &s, &id, &reference('0'), || Ok(()))
        .await
        .unwrap();
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), initial);
    assert!(!dir.join(".git/index").exists());
}

#[tokio::test]
async fn excludes_do_not_authorize_external_links_or_nested_repositories() {
    let (root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let outside = root.path().join("data");
    fs::write(&outside, "not a workspace file").unwrap();
    fs::hard_link(&outside, dir.join("external")).unwrap();
    assert!(inspect(&g, &db, false).await.is_err());
    fs::remove_file(dir.join("external")).unwrap();
    let nested = dir.join("nested");
    fs::create_dir(&nested).unwrap();
    git(&nested, &["init", "-b", "other"]);
    fs::write(nested.join("private"), "nested").unwrap();
    assert!(inspect(&g, &db, false).await.is_err());
    fs::write(dir.join(".git/info/exclude"), "nested/\n").unwrap();
    fs::write(dir.join("ordinary"), "ok").unwrap();
    let s = inspect(&g, &db, false).await.unwrap();
    assert_eq!(s.files, ["A ordinary"]);
    let large = fs::File::create(dir.join("large.bin")).unwrap();
    large.set_len(32 * 1024 * 1024 + 1).unwrap();
    assert!(inspect(&g, &db, false).await.is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn worktree_and_exclude_symlinks_never_follow_host_files() {
    use std::os::unix::fs::symlink;
    let (root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    let outside = root.path().join("sensitive");
    fs::write(&outside, "secret").unwrap();
    symlink(&outside, dir.join("external")).unwrap();
    assert!(inspect(&g, &db, false).await.is_err());
    fs::remove_file(dir.join("external")).unwrap();
    let exclude = dir.join(".git/info/exclude");
    if exclude.exists() {
        fs::remove_file(&exclude).unwrap();
    }
    symlink(&outside, &exclude).unwrap();
    fs::write(dir.join("ordinary"), "keep").unwrap();
    assert!(inspect(&g, &db, false).await.is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn snapshot_rejects_linked_release_refs_and_reflogs() {
    use std::os::unix::fs::symlink;
    let (root, g, db) = setup();
    let dir = Path::new(&g.workspace_path);
    fs::write(dir.join("change"), "v1").unwrap();
    let stage = inspect(&g, &db, false).await.unwrap();
    let outside = root.path().join("unrelated");
    fs::create_dir(&outside).unwrap();
    for path in ["refs", "logs/refs"] {
        let parent = dir.join(".git").join(path);
        fs::create_dir_all(&parent).unwrap();
        let link = parent.join("ohmyworkpanel");
        symlink(&outside, &link).unwrap();
        assert!(head(&g, &db, false, &stage, &reference('b')).await.is_err());
        fs::remove_file(link).unwrap();
    }
    assert!(fs::read_dir(outside).unwrap().next().is_none());
}
