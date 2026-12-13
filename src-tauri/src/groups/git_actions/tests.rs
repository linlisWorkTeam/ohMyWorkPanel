use super::*;

mod approval;
use crate::{
    db,
    groups::{completion, dispatch},
};
use rusqlite::params;
use std::path::{Path, PathBuf};

struct Fixture {
    _root: tempfile::TempDir,
    db: PathBuf,
    repo: PathBuf,
    c: Connection,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let db = root.path().join("panel.sqlite");
        let repo = root.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        db::init_db(&db).unwrap();
        let c = db::open_db(&db).unwrap();
        c.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
                VALUES('g','group',?1,'u','a',1),('h','second',?1,'v','x',1)",
            [repo.to_str().unwrap()],
        )
        .unwrap();
        c.execute_batch(
        "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('guest','guest','',1,0),('admin','admin','',1,1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
            VALUES('u','g','user','Owner','','',1,'seed-user-root'),('a','g','agent','Lead','','',1,NULL),
            ('m','g','user','Guest','','',1,'guest'),('b','g','agent','Builder','','',1,NULL),
            ('c','g','chatbot','Bot','','',1,NULL),('d','g','agent','Mock','','',1,NULL),
            ('v','h','user','Owner','','',1,'seed-user-root'),('x','h','agent','Other','','',1,NULL);
         INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
            VALUES('a','codex','ready',1),('b','claude-code','unknown',1),
            ('c','chatbot','ready',1),('d','mock','ready',1),('x','codex','ready',1);"
        ).unwrap();
        Self {
            _root: root,
            db,
            repo,
            c,
        }
    }
    fn send(&mut self, agent: &str) -> String {
        dispatch::send_with_fixture_cli(
            &mut self.c,
            "g",
            "u",
            "user request".into(),
            &[agent.into()],
            None,
        )
        .unwrap()
        .result
        .run_ids[0]
            .clone()
    }
    fn run(&self, id: &str) -> crate::models::TaskRun {
        completion::run_by_id(&self.c, id).unwrap()
    }
    fn finish(&mut self, id: &str, text: &str) {
        let message = db::id();
        self.c.execute("INSERT INTO messages SELECT ?1,group_id,agent_member_id,id,?2,'streaming',4 FROM task_runs WHERE id=?3",params![message,text,id]).unwrap();
        self.c
            .execute(
                "UPDATE task_runs SET status='running',output_message_id=?1 WHERE id=?2",
                params![message, id],
            )
            .unwrap();
        completion::finish(&mut self.c, id).unwrap().unwrap();
    }
    fn view(&self) -> View {
        list(&self.c, "g", None).unwrap()
    }
}
const STATUS: &str = r#"!git {"action":"status"}"#;
#[test]
fn archive_work_waits_for_git_writes_and_retires_only_confirmed_queued_requests() {
    use crate::groups::archive_work;
    let mut f = Fixture::new();
    let run = f.send("b");
    f.finish(&run, STATUS);
    let tx = f.c.transaction().unwrap();
    let before = archive_work::inspect(&tx, "g").unwrap();
    assert_eq!(before.waiting.len(), 1);
    let mut op = actions(&tx, "g", true).unwrap().remove(0);
    op.status = "running".into();
    op.save(&tx, None).unwrap();
    let busy = archive_work::inspect(&tx, "g").unwrap();
    assert!(busy.blocked_reason.is_some());
    assert!(archive_work::terminate(&tx, "g", &busy).is_err());
    assert!(archive_work::inspect(&tx, "h")
        .unwrap()
        .blocked_reason
        .is_none());
    op.status = "queued".into();
    op.ticket = db::id();
    op.save(&tx, None).unwrap();
    assert!(archive_work::terminate(&tx, "g", &before).is_err());
    let next = archive_work::inspect(&tx, "g").unwrap();
    archive_work::terminate(&tx, "g", &next).unwrap();
    assert!(!blocked(&tx, "g").unwrap());
    assert_eq!(load(&tx, &op.id).unwrap().status, "skipped");
    assert!(!wakeups(&tx, false).unwrap().contains(&"g".to_owned()));
}

#[test]
fn archive_work_never_claims_uncertain_writes_were_undone_or_retries_them() {
    use crate::groups::archive_work;
    for checking in [true, false] {
        let mut f = Fixture::new();
        let run = f.send("b");
        f.finish(&run, STATUS);
        let tx = f.c.transaction().unwrap();
        let mut op = actions(&tx, "g", true).unwrap().remove(0);
        if checking {
            op.checking = true;
            op.save(&tx, None).unwrap();
            assert!(archive_work::inspect(&tx, "g")
                .unwrap()
                .blocked_reason
                .is_some());
            tx.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
                .unwrap();
            op.status = "running".into();
            op.save(&tx, None).unwrap();
            assert!(archive_work::inspect(&tx, "g")
                .unwrap()
                .blocked_reason
                .is_some());
            op.status = "queued".into();
        } else {
            op.fail(false, super::approval::UNKNOWN);
        }
        op.save(&tx, None).unwrap();
        let next = archive_work::inspect(&tx, "g").unwrap();
        assert!(next.blocked_reason.is_none());
        assert_eq!(next.waiting.len(), 1);
        archive_work::terminate(&tx, "g", &next).unwrap();
        tx.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
            .unwrap();
        let after = load(&tx, &op.id).unwrap();
        assert_eq!(after.status, "skipped");
        assert!(after.reason.contains("核对"));
        assert!(!after.checking && !after.retry);
        assert!(actions(&tx, "g", true).unwrap().is_empty());
        assert!(wakeups(&tx, false).unwrap().is_empty());
    }
}

#[test]
fn only_authenticated_owner_to_active_local_cli_admits_a_single_final_command() {
    let mut f = Fixture::new();
    for text in [
        "~~~json\n!git {\"action\":\"status\"}\n~~~",
        "    !git {\"action\":\"status\"}",
        "> !git {\"action\":\"status\"}",
        "!git {\"action\":\"reset\"}",
        "!git {\"action\":\"push\"}",
        "!git {\"action\":\"merge\"}",
        "!git {\"action\":\"status\",\"force\":true}",
        "!git {\"action\":\"status\"}\n!git {\"action\":\"status\"}",
        "text\n!git {\"action\":\"status\"}",
        "!git {\"action\":\"status\"}\n!delegate @Lead",
        r#"{"v":1,"parts":[{"channel":"thinking","text":"!git {\"action\":\"status\"}"},{"channel":"final","text":"hello"}]}"#,
    ] {
        let id = f.send("b");
        f.finish(&id, text);
    }
    for agent in ["c", "d"] {
        let id = f.send(agent);
        f.finish(&id, STATUS)
    }
    for web in ["guest", "admin"] {
        let id = dispatch::send_with_fixture_cli(
            &mut f.c,
            "g",
            "m",
            "hello".into(),
            &["b".into()],
            Some(web),
        )
        .unwrap()
        .result
        .run_ids[0]
            .clone();
        f.finish(&id, STATUS)
    }
    assert!(f.view().items.is_empty());
    let id = f.send("b");
    f.finish(&id, STATUS);
    let v = f.view();
    assert!(v.can_manage);
    assert_eq!(v.items.len(), 1);
    assert_eq!(v.items[0].action, "status");
    assert_eq!(v.items[0].status, "queued");
    assert!(!list(&f.c, "g", Some("guest")).unwrap().can_manage);
    assert!(list(&f.c, "h", None).unwrap().items.is_empty());
    assert!(!wakeups(&f.c, true).unwrap().contains(&"g".to_owned()));
    assert!(wakeups(&f.c, false).unwrap().contains(&"g".to_owned()));
    let version = crate::workflow::versions::current(&f.c, "g")
        .unwrap()
        .unwrap();
    assert!(crate::groups::version_binding::ensure_settled(&f.c, &version).is_err());
}
#[test]
fn a_rejected_or_unapproved_output_never_authorizes_git() {
    let mut f = Fixture::new();
    for decision in ["rejected", "approved"] {
        let id = f.send("b");
        f.c.execute("UPDATE task_runs SET status='awaiting_review',review_status='pending',output_message_id=?1 WHERE id=?2",params![format!("answer-{id}"),id]).unwrap();
        f.c.execute("INSERT INTO messages SELECT output_message_id,group_id,agent_member_id,id,?1,'completed',4 FROM task_runs WHERE id=?2",params![STATUS,id]).unwrap();
        assert!(f.view().items.is_empty());
        assert!(completion::human_review(&f.c, &id, decision).unwrap());
        assert!(!completion::human_review(&f.c, &id, "approved").unwrap());
        assert_eq!(f.view().items.len(), usize::from(decision == "approved"));
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let mut cmd = std::process::Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().to_uppercase().starts_with("GIT_") {
            cmd.env_remove(name);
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
            "user.email=panel@localhost",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {:?}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}
fn repo(f: &Fixture) {
    git(&f.repo, &["init", "-b", "main"]);
    std::fs::write(f.repo.join("fixture"), "before").unwrap();
    git(&f.repo, &["update-index", "--add", "--", "fixture"]);
    git(&f.repo, &["commit", "-m", "initial"]);
}
#[tokio::test]
async fn real_diff_is_confined_to_the_original_cli_without_queue_or_version_bypass() {
    let mut f = Fixture::new();
    repo(&f);
    std::fs::write(f.repo.join("fixture"), "private-result").unwrap();
    let id = f.send("b");
    assert!(prompt(&f.c, &f.run(&id), false)
        .unwrap()
        .unwrap()
        .0
        .contains("!git"));
    assert!(!matches_mode(&f.c, &id, true).unwrap());
    f.finish(&id, r#"!git {"action":"diff"}"#);
    let peer = f.send("a");
    let queue = crate::groups::queue::snapshot(&f.c, "g").unwrap();
    assert!(queue.git_activity.is_some());
    assert!(crate::groups::queue::next(&f.c, "g").unwrap().is_none());
    let job = claim(&mut f.c, "g", false).unwrap().unwrap();
    assert!(claim(&mut db::open_db(&f.db).unwrap(), "g", false)
        .unwrap()
        .is_none());
    assert_eq!(f.view().items[0].status, "running");
    execute(&f.db, job).await.unwrap();
    let view = f.view();
    assert_eq!(view.items[0].status, "completed", "{:?}", view.items);
    assert!(!encode(&view).unwrap().contains("private-result"));
    assert!(!prompt(&f.c, &f.run(&peer), false)
        .unwrap()
        .unwrap()
        .0
        .contains("private-result"));
    let (next, member) = crate::groups::queue::next(&f.c, "g").unwrap().unwrap();
    assert_eq!(member, "b");
    let run = f.run(&next);
    let (message, private) = prompt(&f.c, &run, false).unwrap().unwrap();
    assert!(private && message.contains("private-result"));
    assert!(prompt(&f.c, &run, true).unwrap().is_none());
    assert_eq!(run.root_message_id, f.run(&id).root_message_id);
    let n: i64 =
        f.c.query_row(
            "SELECT COUNT(*) FROM messages WHERE content LIKE '%private-result%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
    f.c.execute(
        "UPDATE agent_profiles SET adapter='chatbot' WHERE member_id='b'",
        [],
    )
    .unwrap();
    assert!(prompt(&f.c, &run, false).unwrap().is_none());
}
#[tokio::test]
async fn paused_group_failed_retry_skip_and_other_group_are_independent() {
    let mut f = Fixture::new();
    let paused = f.send("a");
    f.c.execute(
        "UPDATE task_runs SET status='failed' WHERE id=?1",
        [&paused],
    )
    .unwrap();
    db::insert_run_event(&f.c, &paused, "queue_pending", "{}").unwrap();
    let id = f.send("b");
    f.finish(&id, STATUS);
    assert!(claim(&mut f.c, "g", false).unwrap().is_none());
    db::insert_run_event(&f.c, &paused, "queue_resolved", "{}").unwrap();
    let job = claim(&mut f.c, "g", false).unwrap().unwrap();
    let other =
        dispatch::send_with_fixture_cli(&mut f.c, "h", "v", "work".into(), &["x".into()], None)
            .unwrap()
            .result
            .run_ids[0]
            .clone();
    f.finish(&other, STATUS);
    assert!(claim(&mut f.c, "h", false).unwrap().is_some());
    execute(&f.db, job).await.unwrap();
    let action = f.view().items.remove(0);
    assert_eq!(action.status, "failed");
    assert!(action.can_retry);
    let _waiting = f.send("a");
    assert!(queue::next(&f.c, "g").unwrap().is_none());
    assert!(matches!(
        decide(&mut f.c, "g", Some("guest"), &action.id, "skip"),
        Err(SendError::Denied(_))
    ));
    assert!(matches!(
        decide(&mut f.c, "h", None, &action.id, "skip"),
        Err(SendError::Missing(_))
    ));
    assert!(matches!(
        decide(&mut f.c, "g", None, "missing", "skip"),
        Err(SendError::Missing(_))
    ));
    decide(&mut f.c, "g", None, &action.id, "retry").unwrap();
    assert!(decide(&mut f.c, "g", None, &action.id, "retry").is_err());
    let job = claim(&mut f.c, "g", false).unwrap().unwrap();
    execute(&f.db, job).await.unwrap();
    assert!(decide(&mut f.c, "g", None, &action.id, "skip").is_err());
    let ticket = f.view().items.remove(0).id;
    decide(&mut f.c, "g", None, &ticket, "skip").unwrap();
    assert_eq!(f.view().items[0].status, "skipped");
    assert!(queue::next(&f.c, "g").unwrap().is_some());
}
#[tokio::test]
async fn revoked_or_forged_grants_never_touch_git() {
    for change in [
        "UPDATE members SET is_active=0 WHERE id='b'",
        "UPDATE members SET is_active=0 WHERE id='u'",
        "UPDATE groups SET workspace_path='elsewhere' WHERE id='g'",
        "UPDATE messages SET content='changed' WHERE parent_run_id IS NOT NULL",
        "UPDATE task_runs SET review_status='rejected'",
        "UPDATE agent_profiles SET adapter='mock' WHERE member_id='b'",
        "UPDATE run_events SET payload='broken' WHERE kind='git_grant'",
    ] {
        let mut f = Fixture::new();
        let id = f.send("b");
        f.finish(&id, r#"!git {"action":"branch","name":"feature/no"}"#);
        let job = claim(&mut f.c, "g", false).unwrap().unwrap();
        f.c.execute_batch(change).unwrap();
        execute(&f.db, job).await.unwrap();
        let action = f.view().items.remove(0);
        assert_eq!(action.status, "failed");
        assert!(!action.can_retry, "{change}");
        assert!(decide(&mut f.c, "g", None, &action.id, "retry").is_err());
        decide(&mut f.c, "g", None, &action.id, "skip").unwrap();
    }
}

#[tokio::test]
async fn persisted_commit_is_reconciled_after_a_crash_without_second_write() {
    let mut f = Fixture::new();
    repo(&f);
    std::fs::write(f.repo.join("fixture"), "authorized").unwrap();
    git(&f.repo, &["update-index", "--", "fixture"]);
    let id = f.send("b");
    f.finish(&id, r#"!git {"action":"commit","message":"deliver"}"#);
    f.c.execute_batch(
        "CREATE TRIGGER stop_after_git BEFORE UPDATE ON app_settings
        WHEN NEW.key LIKE 'group.git.op.%' AND json_extract(NEW.value,'$.status')='completed'
        BEGIN SELECT RAISE(ABORT,'interrupted'); END;",
    )
    .unwrap();
    let job = claim(&mut f.c, "g", false).unwrap().unwrap();
    crate::groups::queue_lifecycle::recover(&f.c).unwrap();
    assert_eq!(f.view().items[0].status, "running");
    assert!(execute(&f.db, job).await.is_err());
    assert_eq!(git(&f.repo, &["show", "HEAD:fixture"]), "authorized");
    let head = git(&f.repo, &["rev-parse", "HEAD"]);
    f.c.execute_batch("DROP TRIGGER stop_after_git").unwrap();
    std::fs::write(f.repo.join("fixture"), "another project").unwrap();
    git(&f.repo, &["update-index", "--", "fixture"]);
    f.c = db::open_db(&f.db).unwrap();
    crate::groups::queue_lifecycle::recover(&f.c).unwrap();
    assert!(crate::groups::queue_lifecycle::desktop_wakeups(&f.c)
        .unwrap()
        .contains(&"g".into()));
    let job = claim(&mut f.c, "g", false).unwrap().unwrap();
    execute(&f.db, job).await.unwrap();
    assert_eq!(f.view().items[0].status, "completed");
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), head);
    assert_eq!(git(&f.repo, &["show", ":fixture"]), "another project");
    assert!(claim(&mut f.c, "g", false).unwrap().is_none());
}

#[tokio::test]
async fn an_agent_can_request_five_rounds_but_cannot_loop_or_transfer_grants_to_a_retry() {
    let mut f = Fixture::new();
    repo(&f);
    let mut id = f.send("b");
    for round in 0..LIMIT {
        let text = prompt(&f.c, &f.run(&id), false).unwrap().unwrap().0;
        assert!(text.contains("!git"));
        f.finish(&id, STATUS);
        assert_eq!(f.view().items.len(), round + 1);
        let job = claim(&mut f.c, "g", false).unwrap().unwrap();
        execute(&f.db, job).await.unwrap();
        id = queue::next(&f.c, "g").unwrap().unwrap().0;
    }
    assert!(!prompt(&f.c, &f.run(&id), false)
        .unwrap()
        .unwrap()
        .0
        .contains("!git"));
    f.finish(&id, STATUS);
    assert!(claim(&mut f.c, "g", false).unwrap().is_none());
    assert_eq!(f.view().items.len(), LIMIT);
    let (retry, _) = db::retry_run_in_tx(&f.c, &id).unwrap().unwrap();
    assert!(prompt(&f.c, &f.run(&retry), false).unwrap().is_none());
    f.finish(&retry, STATUS);
    assert_eq!(f.view().items.len(), LIMIT);
}

#[tokio::test]
async fn interrupt_before_prepare_requires_decision_and_never_starts_an_agent() {
    let mut f = Fixture::new();
    let id = f.send("b");
    f.finish(&id, STATUS);
    drop(claim(&mut f.c, "g", false).unwrap().unwrap());
    crate::groups::queue_lifecycle::recover(&f.c).unwrap();
    assert!(wakeups(&f.c, false).unwrap().is_empty());
    let item = f.view().items.remove(0);
    assert_eq!(item.status, "failed");
    assert!(item.can_retry);
    assert!(claim(&mut f.c, "g", false).unwrap().is_none());
    assert!(queue::next(&f.c, "g").unwrap().is_none());
    decide(&mut f.c, "g", None, &item.id, "skip").unwrap();
    assert_eq!(f.view().items[0].status, "skipped");
}

#[test]
fn member_specific_directories_cannot_elevate_to_repository_root() {
    for user in [None, Some("seed-user-root")] {
        let mut f = Fixture::new();
        let root = f.repo.to_str().unwrap().to_owned();
        let other = f
            .repo
            .parent()
            .unwrap()
            .join("outside")
            .to_string_lossy()
            .into_owned();
        for configured in [
            "private",
            "../outside",
            "private/..",
            &other,
            ".",
            &root,
            "",
        ] {
            f.c.execute(
                "UPDATE agent_profiles SET workspace_path=?1 WHERE member_id='b'",
                [configured],
            )
            .unwrap();
            let id = dispatch::send_with_fixture_cli(
                &mut f.c,
                "g",
                "u",
                "check".into(),
                &["b".into()],
                user,
            )
            .unwrap()
            .result
            .run_ids[0]
                .clone();
            let eligible = configured == "." || configured == root || configured.is_empty();
            assert_eq!(
                prompt(&f.c, &f.run(&id), user.is_some()).unwrap().is_some(),
                eligible,
                "{configured}"
            );
            f.finish(&id, STATUS);
            assert_eq!(
                f.view().items.iter().any(|item| item.run_id == id),
                eligible
            );
        }
    }
}
#[tokio::test]
async fn an_unprepared_commit_must_not_retry_against_a_new_index() {
    let mut f = Fixture::new();
    repo(&f);
    let old = git(&f.repo, &["rev-parse", "HEAD"]);
    let id = f.send("b");
    f.finish(&id, r#"!git {"action":"commit","message":"old request"}"#);
    let job = claim(&mut f.c, "g", false).unwrap().unwrap();
    execute(&f.db, job).await.unwrap();
    let item = f.view().items.remove(0);
    assert_eq!(item.status, "failed");
    assert!(!item.can_retry);
    std::fs::write(f.repo.join("fixture"), "different changes").unwrap();
    git(&f.repo, &["update-index", "--", "fixture"]);
    assert!(decide(&mut f.c, "g", None, &item.id, "retry").is_err());
    assert!(claim(&mut f.c, "g", false).unwrap().is_none());
    assert_eq!(git(&f.repo, &["rev-parse", "HEAD"]), old);
    decide(&mut f.c, "g", None, &item.id, "skip").unwrap();
}
