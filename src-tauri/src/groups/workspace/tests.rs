use super::prepare;
use crate::{db, memory};
use rusqlite::{params, Connection};
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Setup {
    tmp: tempfile::TempDir,
    old: PathBuf,
    new: PathBuf,
    c: Connection,
}
impl Setup {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("panel.sqlite3");
        db::init_db(&path).unwrap();
        let c = db::open_db(&path).unwrap();
        let old = tmp.path().join("first");
        let new = tmp.path().join("second");
        fs::create_dir(&old).unwrap();
        fs::create_dir(&new).unwrap();
        c.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
           VALUES ('g','G',?1,'owner',1),('other','Other',?1,'another',1)",
            [old.to_str().unwrap()],
        )
        .unwrap();
        Self { tmp, old, new, c }
    }
    fn agent(&self, id: &str, path: Option<&Path>) {
        let group = if id == "peer" { "other" } else { "g" };
        self.c.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
                VALUES(?1,?2,'agent',?1,'','',1)",[id,group]).unwrap();
        self.c.execute("INSERT INTO agent_profiles(member_id,adapter,runtime_status,workspace_path,updated_at,
          keep_alive,cli_session_id,warm_status,last_heartbeat_at,model)
          VALUES(?1,'cursor','ready',?2,1,1,'old-session','warm',1,'local-model')",
          params![id,path.map(|p|p.to_str().unwrap())]).unwrap();
    }
    fn stored(&self, id: &str) -> Option<PathBuf> {
        self.c
            .query_row(
                "SELECT workspace_path FROM agent_profiles WHERE member_id=?1",
                [id],
                |r| r.get::<_, Option<String>>(0),
            )
            .unwrap()
            .map(PathBuf::from)
    }
    fn switch(&mut self) -> db::AppResult<()> {
        let tx = self.c.transaction().map_err(|e| e.to_string())?;
        let group = db::get_group(&tx, "g")?;
        prepare(&tx, &group, &self.new)?;
        tx.commit().map_err(|e| e.to_string())
    }
}

#[test]
fn project_workspace_rebases_explicit_paths_preserving_implicit_defaults_and_other_groups() {
    let mut s = Setup::new();
    let root = s.new.canonicalize().unwrap();
    fs::create_dir(s.old.join("code")).unwrap();
    fs::create_dir(s.new.join("code")).unwrap();
    fs::write(s.old.join("code/file"), "before").unwrap();
    fs::write(s.new.join("code/file"), "target").unwrap();
    s.agent("implicit", None);
    s.agent("blank", Some(Path::new("")));
    s.agent(
        "explicit",
        Some(&memory::default_agent_workspace(&s.old, "explicit")),
    );
    s.agent(
        "absolute",
        Some(&s.old.join("code").canonicalize().unwrap()),
    );
    s.agent("relative", Some(Path::new("lib/sub")));
    s.agent("root", Some(&s.old));
    s.agent("peer", Some(&s.old));
    s.c.execute(
        "UPDATE agent_profiles SET system_locked=1 WHERE member_id='explicit'",
        [],
    )
    .unwrap();
    s.switch().unwrap();
    assert_eq!(s.stored("implicit"), None);
    assert_eq!(s.stored("blank"), Some(PathBuf::new()));
    assert_eq!(s.stored("root").as_ref(), Some(&root));
    assert_eq!(
        s.stored("explicit"),
        Some(memory::default_agent_workspace(&root, "explicit"))
    );
    assert_eq!(s.stored("absolute"), Some(root.join("code")));
    assert_eq!(s.stored("relative"), Some(root.join("lib/sub")));
    assert!(!root.join("lib").exists());
    assert!(!root.join(".ohmyworkpanel").exists());
    assert_eq!(s.stored("peer").as_ref(), Some(&s.old));
    assert_eq!(
        fs::read_to_string(s.old.join("code/file")).unwrap(),
        "before"
    );
    assert_eq!(
        fs::read_to_string(s.new.join("code/file")).unwrap(),
        "target"
    );
    let cwd = memory::resolve_agent_workspace_under_group(
        &s.new,
        "absolute",
        s.stored("absolute").as_deref().and_then(Path::to_str),
    )
    .unwrap();
    assert_eq!(cwd, root.join("code"));
    assert_eq!(s.c.query_row("SELECT COUNT(*) FROM agent_profiles WHERE member_id IN
      ('implicit','blank','explicit','absolute','relative','root') AND cli_session_id IS NULL
      AND warm_status='cold' AND last_heartbeat_at IS NULL AND keep_alive=1 AND runtime_status='ready'
      AND model='local-model'",[],|r|r.get::<_,i64>(0)).unwrap(),6);
    assert!(s
        .c
        .query_row(
            "SELECT cli_session_id='old-session' AND warm_status='warm' AND updated_at=1
        FROM agent_profiles WHERE member_id='peer'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
}

#[test]
fn project_workspace_recovers_missing_old_root_even_with_a_canonical_profile() {
    let mut s = Setup::new();
    s.agent("a", Some(&s.old.canonicalize().unwrap().join("work")));
    fs::rename(&s.old, s.tmp.path().join("moved")).unwrap();
    s.switch().unwrap();
    assert_eq!(
        s.stored("a"),
        Some(s.new.canonicalize().unwrap().join("work"))
    );
    assert!(!s.old.exists());
}

#[test]
fn project_workspace_refuses_an_escape_or_file_and_rolls_back_the_first_profile() {
    for kind in ["outside", "traversal", "file", "write"] {
        let mut s = Setup::new();
        s.agent("a", Some(&s.old));
        let outside = s.tmp.path().join("first-sibling");
        let bad = match kind {
            "outside" => outside,
            "traversal" => PathBuf::from("src/../../first"),
            "file" => {
                fs::write(s.new.join("lib"), "existing file").unwrap();
                PathBuf::from("lib/sub")
            }
            _ => {
                s.c.execute_batch(
                    "CREATE TRIGGER partial BEFORE UPDATE ON agent_profiles
                WHEN NEW.member_id='b' BEGIN SELECT RAISE(IGNORE); END;",
                )
                .unwrap();
                PathBuf::from("valid")
            }
        };
        s.agent("b", Some(&bad));
        assert!(s.switch().is_err(), "{kind}");
        assert_eq!(s.stored("a").as_ref(), Some(&s.old));
        assert_eq!(s.stored("b"), Some(bad));
        assert!(s
            .c
            .query_row(
                "SELECT cli_session_id='old-session' AND warm_status='warm'
           FROM agent_profiles WHERE member_id='a'",
                [],
                |r| r.get::<_, bool>(0)
            )
            .unwrap());
    }
}

#[test]
fn project_workspace_system_agents_may_keep_explicit_external_directories() {
    let mut s = Setup::new();
    let external = s.tmp.path().join("another-project");
    fs::create_dir(&external).unwrap();
    s.c.execute("UPDATE groups SET is_system=1 WHERE id='g'", [])
        .unwrap();
    s.agent("external", Some(&external));
    s.agent("internal", Some(&s.old));
    s.switch().unwrap();
    assert_eq!(s.stored("external"), Some(external));
    assert_eq!(s.stored("internal"), Some(s.new.canonicalize().unwrap()));
}

#[test]
fn project_workspace_switch_and_restart_use_the_new_directory_for_every_profile() {
    let s = Setup::new();
    s.agent("implicit", None);
    s.agent("root", Some(&s.old));
    s.agent("custom", Some(Path::new("somewhere/sub")));
    s.agent("other-agent", Some(&s.old));
    s.c.execute(
        "UPDATE members SET is_active=0,roster_hidden=1 WHERE id='other-agent'",
        [],
    )
    .unwrap();
    let target = s.new.canonicalize().unwrap();
    db::update_group_workspace(&s.c, "g", s.new.to_str().unwrap()).unwrap();
    let file = s.tmp.path().join("panel.sqlite3");
    drop(s.c);
    db::init_db(&file).unwrap();
    let c = db::open_db(&file).unwrap();
    let group = db::get_group(&c, "g").unwrap();
    let root = Path::new(&group.workspace_path);
    assert_eq!(root.canonicalize().unwrap(), target);
    for (id, expected) in [
        (
            "implicit",
            memory::default_agent_workspace(&target, "implicit"),
        ),
        ("root", target.clone()),
        ("custom", target.join("somewhere/sub")),
    ] {
        let member = db::get_member(&c, id).unwrap();
        let actual =
            memory::resolve_agent_workspace_under_group(root, id, member.workspace_path.as_deref())
                .unwrap();
        assert_eq!(actual, expected);
    }
    assert!(c
        .query_row(
            "SELECT workspace_path=?1 AND cli_session_id IS NULL
       FROM agent_profiles WHERE member_id='other-agent'",
            [target.to_str().unwrap()],
            |r| r.get::<_, bool>(0)
        )
        .unwrap());
    assert_eq!(fs::read_dir(&s.old).unwrap().count(), 0);
}

#[test]
fn project_workspace_switch_refuses_silent_trigger_rewrites() {
    let s = Setup::new();
    s.agent("a", Some(&s.old));
    s.c.execute_batch(
        "CREATE TRIGGER reset_path AFTER UPDATE OF workspace_path ON agent_profiles
       WHEN NEW.member_id='a' AND OLD.workspace_path <> NEW.workspace_path
       BEGIN UPDATE agent_profiles SET workspace_path=OLD.workspace_path WHERE member_id='a'; END;",
    )
    .unwrap();
    assert!(db::update_group_workspace(&s.c, "g", s.new.to_str().unwrap()).is_err());
    assert_eq!(
        db::get_group(&s.c, "g").unwrap().workspace_path,
        s.old.to_str().unwrap()
    );
    assert_eq!(s.stored("a").as_ref(), Some(&s.old));
}

#[test]
fn project_workspace_unbound_system_keeps_its_explicit_external_path() {
    let mut s = Setup::new();
    s.c.execute(
        "UPDATE groups SET is_system=1,workspace_path='' WHERE id='g'",
        [],
    )
    .unwrap();
    s.agent("external", Some(&s.old));
    s.switch().unwrap();
    assert_eq!(s.stored("external"), Some(s.old));
}

#[cfg(any(unix, windows))]
#[test]
fn project_workspace_rejects_links_in_either_tree_even_when_destination_is_missing() {
    for (base, link) in [
        ("first", "pointer"),
        ("second", "pointer"),
        ("second", ".ohmyworkpanel"),
    ] {
        let mut s = Setup::new();
        fs::create_dir(s.tmp.path().join("outside")).unwrap();
        s.agent("a", Some(Path::new("pointer/not-created")));
        let dir = s.tmp.path().join(base);
        #[cfg(unix)]
        std::os::unix::fs::symlink(s.tmp.path().join("outside"), dir.join(link)).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd.exe")
            .current_dir(&dir)
            .args(["/d", "/c", "mklink", "/J", link, r"..\outside"])
            .output()
            .unwrap()
            .status
            .success());
        let rejected = s.switch().is_err();
        // Remove the junction itself before TempDir can delete its target.
        #[cfg(windows)]
        fs::remove_dir(dir.join(link)).unwrap();
        assert!(rejected, "{base}");
        assert!(!s.tmp.path().join("outside/not-created").exists());
    }
}
