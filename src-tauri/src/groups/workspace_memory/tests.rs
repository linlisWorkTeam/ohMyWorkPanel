use super::*;
use crate::{db, memory};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tempfile::TempDir;

fn fixture() -> (TempDir, Connection, Group, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("panel.sqlite3");
    db::init_db(&db_path).unwrap();
    let c = db::open_db(&db_path).unwrap();
    let old = dir.path().join("before");
    let new = dir.path().join("after");
    fs::create_dir(&old).unwrap();
    fs::create_dir(&new).unwrap();
    for g in ["g", "peer"] {
        c.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
             VALUES(?1,'same',?2,?3,1)",
            [
                g,
                old.to_str().unwrap(),
                if g == "g" { "owner" } else { "peer-owner" },
            ],
        )
        .unwrap();
    }
    c.execute_batch(
        "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
         VALUES('one','g','agent','One','','',1),('two','g','agent','Two','','',1),
               ('elsewhere','peer','agent','One','','',1),('owner','g','user','Owner','','',1),
               ('peer-owner','peer','user','Peer','','',1);"
    ).unwrap();
    let g = db::get_group(&c, "g").unwrap();
    (dir, c, g, new)
}

fn note(workspace: &Path, id: &str, value: &str) -> PathBuf {
    memory::ensure_ohmyworkpanel_layout(workspace, Some(id)).unwrap();
    let file = memory::default_agent_workspace(workspace, id).join("memory.md");
    fs::write(&file, value).unwrap();
    file
}

fn change(c: &Connection, former: &Group, new: &Path) -> AppResult<Group> {
    db::switch_workspace(c, &former.id, new.to_str().unwrap(), true)
}

fn entries(c: &Connection) -> i64 {
    c.query_row(
        "SELECT count(*) FROM app_settings WHERE key GLOB 'workspace.memory.v1.*'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn encrypted_notes_survive_restart_without_the_original_workspace() {
    let (dir, c, former, new) = fixture();
    let old = Path::new(&former.workspace_path);
    let original = note(old, "one", "previous member note");
    note(old, "two", "sibling");
    note(old, "elsewhere", "other group");
    note(old, "owner", "human");
    fs::write(old.join(".ohmyworkpanel/memory/group.md"), "not attributed").unwrap();
    let current = change(&c, &former, &new).unwrap();
    assert_eq!(entries(&c), 2);
    assert_eq!(
        fs::read_to_string(original).unwrap(),
        "previous member note"
    );
    assert!(new.read_dir().unwrap().next().is_none());
    let raw: String = c.query_row("SELECT group_concat(value,',') FROM app_settings WHERE key GLOB 'workspace.memory.v1.*'",[],|r|r.get(0)).unwrap();
    assert!(raw.split(',').all(|v| v.starts_with("v1:")));
    assert!(!raw.contains("previous member note"));
    assert!(excerpt(&c, &current, "elsewhere", 800).is_empty());
    let peer = db::get_group(&c, "peer").unwrap();
    assert!(excerpt(&c, &peer, "one", 800).is_empty());
    assert!(excerpt(&c, &peer, "elsewhere", 800).contains("other group"));
    fs::rename(old, dir.path().join("offline")).unwrap();
    drop(c);
    let c = db::open_db(&dir.path().join("panel.sqlite3")).unwrap();
    let text = excerpt(&c, &current, "one", 800);
    assert!(text.contains("previous member note"));
    for foreign in ["sibling", "not attributed", "other group", "human"] {
        assert!(!text.contains(foreign));
    }
    assert!(excerpt(&c, &current, "two", 800).contains("sibling"));
}

#[test]
fn returning_to_a_directory_combines_old_and_current_text_without_duplicates() {
    let (_dir, c, former, new) = fixture();
    let old = Path::new(&former.workspace_path);
    note(old, "one", "最初记录");
    let current = change(&c, &former, &new).unwrap();
    let destination = note(&new, "one", "最新记录");
    let text = excerpt(&c, &current, "one", 800);
    assert!(text.contains("最初记录") && text.contains("最新记录"));
    assert_eq!(fs::read_to_string(destination).unwrap(), "最新记录");
    let back = change(&c, &current, old).unwrap();
    let again = change(&c, &back, &new).unwrap();
    assert_eq!(entries(&c), 2);
    let text = excerpt(&c, &again, "one", 800);
    assert_eq!(text.matches("最初记录").count(), 1);
    assert_eq!(text.matches("最新记录").count(), 1);
    assert!(excerpt(&c, &again, "one", 0).is_empty());
}

#[test]
fn empty_and_default_notes_are_skipped_and_storage_errors_roll_back() {
    let (_dir, c, former, new) = fixture();
    let old = Path::new(&former.workspace_path);
    note(old, "one", "# Agent memory\n");
    let next = change(&c, &former, &new).unwrap();
    assert_eq!(entries(&c), 0);
    note(&new, "one", "persist this");
    c.execute_batch(
        "CREATE TRIGGER reject_note BEFORE INSERT ON app_settings
        WHEN NEW.key GLOB 'workspace.memory.v1.*' BEGIN SELECT RAISE(IGNORE); END",
    )
    .unwrap();
    assert!(change(&c, &next, old).is_err());
    assert_eq!(
        db::get_group(&c, "g").unwrap().workspace_path,
        next.workspace_path
    );
    assert_eq!(entries(&c), 0);
}

#[test]
fn oversized_or_linked_files_do_not_enter_prompts_or_storage() {
    let (dir, c, former, new) = fixture();
    let old = Path::new(&former.workspace_path);
    let path = note(old, "one", "large");
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(1_048_577)
        .unwrap();
    assert!(excerpt(&c, &former, "one", 800).is_empty());
    assert!(change(&c, &former, &new).is_err());
    fs::remove_file(&path).unwrap();
    let outside = dir.path().join("outside");
    fs::write(&outside, "foreign note").unwrap();
    fs::hard_link(&outside, &path).unwrap();
    assert!(excerpt(&c, &former, "one", 800).is_empty());
    assert!(change(&c, &former, &new).is_err());
    assert_eq!(entries(&c), 0);
    assert_eq!(fs::read_to_string(outside).unwrap(), "foreign note");
}

#[test]
fn stored_member_ids_are_not_paths() {
    let (_dir, c, former, new) = fixture();
    for id in [
        "../elsewhere",
        r"..\elsewhere",
        "/elsewhere",
        "C:other",
        "..",
        ".",
        "nested/child",
    ] {
        c.execute(
            "UPDATE members SET id=?1 WHERE group_id='g' AND kind='agent' AND display_name='One'",
            [id],
        )
        .unwrap();
        assert!(change(&c, &former, &new).is_err(), "{id}");
        assert!(excerpt(&c, &former, id, 800).is_empty());
    }
    assert_eq!(entries(&c), 0);
}

#[cfg(target_os = "linux")]
#[test]
fn symlinked_directory_is_never_followed() {
    let (dir, c, former, new) = fixture();
    let old = Path::new(&former.workspace_path);
    note(dir.path(), "one", "foreign note");
    std::os::unix::fs::symlink(
        dir.path().join(".ohmyworkpanel"),
        old.join(".ohmyworkpanel"),
    )
    .unwrap();
    assert!(change(&c, &former, &new).is_err());
    assert!(excerpt(&c, &former, "one", 800).is_empty());
    assert_eq!(entries(&c), 0);
}

#[test]
fn a_copied_snapshot_never_authenticates_for_another_member() {
    let (_dir, c, former, new) = fixture();
    let old = Path::new(&former.workspace_path);
    note(old, "one", "first secret");
    note(old, "two", "second secret");
    let current = change(&c, &former, &new).unwrap();
    let keys = owners(&c, &current, None).unwrap();
    let source = format!("{}*", keys[0].prefix);
    let destination = format!("{}*", keys[1].prefix);
    c.execute("UPDATE app_settings SET value=(SELECT value FROM app_settings WHERE key GLOB ?1) WHERE key GLOB ?2",
        [source,destination]).unwrap();
    assert!(excerpt(&c, &current, &keys[1].member, 800).is_empty());
    assert!(!excerpt(&c, &current, &keys[0].member, 800).is_empty());
    assert!(excerpt(&c, &former, "one", 800).is_empty());
}

#[test]
fn prompt_budget_is_shared_by_current_and_historical_unicode_notes() {
    let (_dir, c, former, new) = fixture();
    note(Path::new(&former.workspace_path), "one", &"原".repeat(200));
    let current = change(&c, &former, &new).unwrap();
    note(&new, "one", &"新".repeat(200));
    let text = excerpt(&c, &current, "one", 50);
    assert!(text.contains('原') && text.contains('新'));
    assert!(text.chars().count() <= 50);
}

#[test]
fn web_workspace_switch_never_collects_the_servers_desktop_notes() {
    let (_dir, c, former, new) = fixture();
    let file = note(Path::new(&former.workspace_path), "one", "local only");
    let current = db::switch_workspace(&c, &former.id, new.to_str().unwrap(), false).unwrap();
    assert_eq!(entries(&c), 0);
    assert_eq!(fs::read_to_string(file).unwrap(), "local only");
    assert!(excerpt(&c, &current, "one", 800).is_empty());
}

#[cfg(windows)]
#[test]
fn member_directories_must_match_the_exact_stored_case() {
    let (_dir, c, former, new) = fixture();
    note(
        Path::new(&former.workspace_path),
        "ONE",
        "other member note",
    );
    c.execute("UPDATE members SET id='ONE' WHERE id='elsewhere'", [])
        .unwrap();
    assert!(excerpt(&c, &former, "one", 800).is_empty());
    // On a case-sensitive volume the lower-case file is absent, which
    // also prevents it from being stored under this member.
    let _ = change(&c, &former, &new);
    assert_eq!(entries(&c), 0);
}
