use super::*;
use crate::{
    db,
    groups::{completion, dispatch},
};
use rusqlite::params;
mod depth;
mod timing;

const REQUEST: &str =
    r#"!collab {"group":"CI target","scope":"conversation","question":"ci-share-question"}"#;
struct Fixture {
    file: tempfile::NamedTempFile,
    c: Connection,
}
impl Fixture {
    fn new() -> Self {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let c = db::open_db(file.path()).unwrap();
        c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
       VALUES('g','CI source','same','u','a',1,'chat'),('h','CI target','same','v','b',1,'chat');
   INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('member','member','',1,0),('admin','admin','',1,1);
   INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
       VALUES ('u','g','user','Member','','',1,'member'),('a','g','chatbot','A','','',1,NULL),
       ('v','h','user','Member','','',1,'member'),('b','h','agent','B','','',1,NULL),
       ('r','h','agent','Reviewer','','',1,NULL);
   INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
       VALUES('a','chatbot','ready',1),('b','codex','ready',1),('r','mock','ready',1);
   INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
       VALUES('old','h','v','private question','completed',1);").unwrap();
        Self { file, c }
    }
    fn send(&mut self, user: Option<&str>) -> String {
        dispatch::send(
            &mut self.c,
            "g",
            "u",
            "Please ask CI target about progress".into(),
            &[],
            user,
        )
        .unwrap()
        .result
        .run_ids[0]
            .clone()
    }
    fn finish(&mut self, id: &str, text: &str) -> String {
        let output = db::id();
        self.c.execute("INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
        SELECT ?1,group_id,agent_member_id,id,?2,'streaming',4 FROM task_runs WHERE id=?3",params![output,text,id]).unwrap();
        self.c
            .execute(
                "UPDATE task_runs SET status='running',output_message_id=?1 WHERE id=?2",
                params![output, id],
            )
            .unwrap();
        completion::finish(&mut self.c, id).unwrap().unwrap();
        output
    }
    fn task(&self, kind: &str) -> TaskRun {
        let id: String = self
            .c
            .query_row("SELECT run_id FROM run_events WHERE kind=?1", [kind], |r| {
                r.get(0)
            })
            .unwrap();
        completion::run_by_id(&self.c, &id).unwrap()
    }
    fn request(&mut self) -> (String, TaskRun) {
        let source = self.send(Some("member"));
        let output = self.finish(&source, REQUEST);
        let outgoing = cards(&self.c, "g").unwrap();
        assert_eq!(outgoing.len(), 1);
        assert_eq!(outgoing[0].message_id, output);
        assert_eq!(outgoing[0].status, "pending");
        assert!(outgoing[0].summary.is_none());
        let incoming = cards(&self.c, "h").unwrap();
        let run = self.task("collab_request");
        assert_eq!(incoming[0].message_id, run.root_message_id);
        assert_ne!(run.root_message_id, output);
        assert_eq!(run.agent_member_id, "b");
        assert!(run.parent_run_id.is_none());
        assert_eq!(incoming[0].id, outgoing[0].id);
        (incoming[0].id.clone(), run)
    }
}
#[test]
fn chatbot_default_responder_cannot_authorize_disclosure() {
    let mut f = Fixture::new();
    f.c.execute_batch(
        "UPDATE members SET kind='chatbot' WHERE id='b';
     UPDATE agent_profiles SET adapter='chatbot' WHERE member_id='b';",
    )
    .unwrap();
    let source = f.send(Some("member"));
    f.finish(&source, REQUEST);
    assert_eq!(cards(&f.c, "g").unwrap()[0].status, "unavailable");
    assert!(cards(&f.c, "h").unwrap().is_empty());
    assert_eq!(
        f.c.query_row(
            "SELECT count(*) FROM messages WHERE group_id='h'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(
        f.c.query_row(
            "SELECT count(*) FROM task_runs WHERE group_id='h'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn legacy_chatbot_approval_is_unusable_after_restart() {
    let mut f = Fixture::new();
    f.c.execute_batch(
        "UPDATE members SET kind='chatbot' WHERE id='b';
     UPDATE agent_profiles SET adapter='chatbot' WHERE member_id='b';",
    )
    .unwrap();
    let source = f.send(Some("member"));
    f.finish(&source, REQUEST);
    // Recreate the persisted envelope written before default responders
    // were distinguished from managers, with the original profile intact.
    f.c.execute(
        "DELETE FROM run_events WHERE run_id=?1 AND kind IN ('collab_sent','collab_blocked')",
        [&source],
    )
    .unwrap();
    let run = completion::run_by_id(&f.c, &source).unwrap();
    let grant = authority::granted(&f.c, &run).unwrap().unwrap();
    let target = authority::endpoint(&f.c, "h", "b", "member", true, false)
        .unwrap()
        .unwrap();
    let id = Record::start(
        &f.c,
        &run,
        grant,
        target,
        protocol::request(REQUEST).unwrap(),
        Default::default(),
    )
    .unwrap();
    f.c = db::open_db(f.file.path()).unwrap();
    let old = f.task("collab_request");
    assert!(instructions(&f.c, &old, true).is_err());
    f.finish(&old.id, &accepted(&id));
    assert_eq!(cards(&f.c, "g").unwrap()[0].status, "unavailable");
    assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
    assert_eq!(
        f.c.query_row(
            "SELECT count(*) FROM run_events WHERE kind='collab_result'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn archive_work_retires_a_request_at_either_end_without_cancelling_remote_work() {
    use crate::groups::archive_work;
    for group in ["g", "h"] {
        let mut f = Fixture::new();
        let (id, run) = f.request();
        let tx = f.c.transaction().unwrap();
        let work = archive_work::inspect(&tx, group).unwrap();
        assert_eq!(work.queued.len() + work.waiting.len(), 1);
        archive_work::terminate(&tx, group, &work).unwrap();
        assert_eq!(load(&tx, &id).unwrap().unwrap().status, "unavailable");
        let status = completion::run_by_id(&tx, &run.id).unwrap().status;
        if group == "g" {
            assert_eq!(status, "queued");
            assert!(retire_invalid(&tx, &run.id, true).unwrap());
        } else {
            assert_eq!(status, "cancelled");
        }
        assert!(instructions(&tx, &run, true).is_err());
    }
}
fn accepted(id: &str) -> String {
    format!(
        r#"!collab-result {{"requestId":"{id}","decision":"accept","summary":"approved only"}}"#
    )
}

#[test]
fn desktop_guide_requests_an_authorized_summary_without_a_workspace() {
    use crate::{accounts::desktop, groups::guide};
    let file = tempfile::NamedTempFile::new().unwrap();
    desktop::initialize(file.path()).unwrap();
    let mut c = db::open_db(file.path()).unwrap();
    desktop::create_admin(&mut c, "guide-user", "local-test-passphrase").unwrap();
    let installed = ["claude".to_owned()];
    guide::set_confirmed(&mut c, "claude", true, &installed).unwrap();
    desktop::finish_with(&c, &installed).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
       VALUES('h','CI target','other-dir','v','b',1,'project');
       INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
       VALUES('v','h','user','Owner','','',1,'seed-user-root'),('b','h','agent','B','','',1,NULL);
       INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES('b','mock','ready',1);").unwrap();
    let mut f = Fixture { file, c };
    let source = dispatch::send_with_fixture_cli(
        &mut f.c,
        guide::GROUP,
        "seed-member-owner-root",
        "Please ask CI target about progress".into(),
        &["guide-claude".into()],
        None,
    )
    .unwrap()
    .result
    .run_ids
    .remove(0);
    f.finish(&source, REQUEST);
    let outgoing = cards(&f.c, guide::GROUP).unwrap();
    assert_eq!(outgoing.len(), 1);
    let run = f.task("collab_request");
    assert_eq!(run.group_id, "h");
    assert_eq!(environment(&f.c, &run.id).unwrap(), Some(false));
    f.finish(&run.id, &accepted(&outgoing[0].id));
    f.c = db::open_db(f.file.path()).unwrap();
    let follow = f.task("collab_result");
    assert_eq!(follow.group_id, guide::GROUP);
    assert_eq!(follow.agent_member_id, "guide-claude");
    let (prompt, isolated) = instructions(&f.c, &follow, false).unwrap().unwrap();
    assert!(isolated && prompt.contains("approved only") && !prompt.contains("other-dir"));
    let guide = db::get_group(&f.c, guide::GROUP).unwrap();
    assert!(guide.is_system && guide.workspace_path.is_empty());
    assert!(crate::workflow::list_versions(&f.c, guide::GROUP)
        .unwrap()
        .is_empty());
}

#[test]
fn both_cards_and_exactly_one_isolated_followup_survive_restart() {
    let mut f = Fixture::new();
    let (id, run) = f.request();
    f.c = db::open_db(f.file.path()).unwrap();
    assert_eq!(wakeups(&f.c, "g", true).unwrap(), vec!["h"]);
    assert!(wakeups(&f.c, "g", false).unwrap().is_empty());
    assert_eq!(environment(&f.c, &run.id).unwrap(), Some(true));
    assert!(isolated(&f.c, &run.id).unwrap());
    let (prompt, private) = instructions(&f.c, &run, true).unwrap().unwrap();
    assert!(private && prompt.contains("ci-share-question") && prompt.contains(&id));
    assert!(instructions(&f.c, &run, false).is_err());
    let result = f.finish(&run.id, &accepted(&id));
    assert!(completion::finish(&mut f.c, &run.id).unwrap().is_none());
    assert_eq!(wakeups(&f.c, "h", true).unwrap(), vec!["g"]);
    for group in ["g", "h"] {
        let cards = cards(&f.c, group).unwrap();
        assert_eq!(cards[0].status, "accepted");
        assert_eq!(cards[0].summary.as_deref(), Some("approved only"));
    }
    let follow = f.task("collab_result");
    assert_eq!(follow.agent_member_id, "a");
    let (prompt, private) = instructions(&f.c, &follow, true).unwrap().unwrap();
    assert!(private && prompt.contains("approved only") && !prompt.contains("private question"));
    assert!(!db::get_message_channel_text(&f.c, "h", &result, "final")
        .unwrap()
        .contains("!collab"));
    f.finish(&follow.id, REQUEST);
    assert_eq!(cards(&f.c, "g").unwrap().len(), 1);
    assert!(wakeups(&f.c, "g", true).unwrap().is_empty());
}

#[test]
fn unavailable_origin_after_chatbot_configuration_loss_cannot_receive_a_new_run() {
    let mut f = Fixture::new();
    f.c.execute("UPDATE agent_profiles SET adapter='chatbot-deepseek',api_key='fixture' WHERE member_id='a'",[]).unwrap();
    let (id, run) = f.request();
    // Older imports may clear a key without recomputing the runtime status.
    f.c.execute(
        "UPDATE agent_profiles SET api_key=NULL WHERE member_id='a'",
        [],
    )
    .unwrap();
    f.finish(&run.id, &accepted(&id));
    assert_eq!(
        completion::run_by_id(&f.c, &run.id).unwrap().status,
        "completed"
    );
    assert_eq!(load(&f.c, &id).unwrap().unwrap().status, "unavailable");
    assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
}

#[test]
fn revoked_membership_or_replaced_manager_cannot_return_private_data() {
    for mutation in [
        "UPDATE members SET is_active=0 WHERE id='v'",
        "UPDATE groups SET admin_member_id='r' WHERE id='h'",
        "UPDATE groups SET archived=1 WHERE id='g'",
        "UPDATE members SET is_active=0 WHERE id='a'",
    ] {
        let mut f = Fixture::new();
        let (id, run) = f.request();
        f.c.execute_batch(mutation).unwrap();
        f.finish(&run.id, &accepted(&id));
        let board = cards(&f.c, "g").unwrap();
        assert!(board
            .iter()
            .all(|c| c.summary.is_none() && c.status == "unavailable"));
        assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
    }
}

#[test]
fn rejection_and_malformed_receipts_never_disclose_the_target_reply() {
    for (response, status) in [
        (
            r#"{"requestId":"ID","decision":"reject","reason":"private refusal"}"#,
            "rejected",
        ),
        (
            r#"{"requestId":"ID","decision":"accept","summary":"private refusal","extra":1}"#,
            "unavailable",
        ),
        (
            r#"{"requestId":"other","decision":"accept","summary":"private refusal"}"#,
            "unavailable",
        ),
    ] {
        let mut f = Fixture::new();
        let (id, run) = f.request();
        let output = f.finish(
            &run.id,
            &format!("!collab-result {}", response.replace("ID", &id)),
        );
        for group in ["g", "h"] {
            let board = cards(&f.c, group).unwrap();
            assert_eq!(board[0].status, status);
            assert!(board[0].summary.is_none());
        }
        assert!(!db::get_message_channel_text(&f.c, "h", &output, "final")
            .unwrap()
            .contains("private refusal"));
        assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
    }
}

#[test]
fn grant_never_follows_an_alternative_target_or_another_speaker() {
    for command in [
        REQUEST.replace("CI target", "third"),
        REQUEST.replace("CI target", "CI source"),
    ] {
        let mut f = Fixture::new();
        f.c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
         VALUES('third','Third Group','same','w','c',1,'chat');
       INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
         VALUES('w','third','user','User','','',1,'member'),('c','third','chatbot','C','','',1,NULL);").unwrap();
        let id = f.send(Some("member"));
        f.finish(&id, &command);
        let blocked = cards(&f.c, "g").unwrap();
        assert_eq!(blocked.len(), 1);
        assert_eq!(blocked[0].status, "unavailable");
        assert_eq!(blocked[0].peer_name, "未授权目标");
        assert!(wakeups(&f.c, "g", true).unwrap().is_empty());
        assert!(cards(&f.c, "third").unwrap().is_empty());
    }
    let mut f = Fixture::new();
    let relayed = f.send(Some("admin"));
    f.finish(&relayed, REQUEST);
    assert!(cards(&f.c, "g").unwrap().is_empty());
    let source = f.send(Some("member"));
    let (retry, _) = db::retry_run_in_tx(&f.c, &source).unwrap().unwrap();
    f.finish(&retry, REQUEST);
    assert!(cards(&f.c, "g").unwrap().is_empty());
}

#[test]
fn cancellation_revocation_malformed_envelope_and_replays_never_resume() {
    let mut f = Fixture::new();
    let (_, r) = f.request();
    assert_eq!(peers(&f.c, "g", true).unwrap(), vec!["h"]);
    assert!(peers(&f.c, "g", true).unwrap().is_empty());
    assert_eq!(wakeups(&f.c, "g", true).unwrap(), vec!["h"]);
    assert!(db::cancel_run(&f.c, &r.id).unwrap().is_some());
    assert_eq!(cards(&f.c, "g").unwrap()[0].status, "unavailable");
    assert!(db::retry_run_in_tx(&f.c, &r.id).is_err());
    assert!(completion::finish(&mut f.c, &r.id).unwrap().is_none());
    for mutation in [
     "UPDATE members SET is_active=0 WHERE id='u'",
     "UPDATE groups SET archived=1 WHERE id='h'",
     "UPDATE run_events SET payload=json_set(payload,'$.source','h') WHERE kind='collab_request'",
     "UPDATE task_runs SET agent_member_id='r' WHERE group_id='h'",
     "UPDATE messages SET content='forged' WHERE group_id='g' AND parent_run_id IS NULL",
     "UPDATE messages SET content='forged' WHERE group_id='h' AND id<>'old'",
     "UPDATE task_runs SET review_status='pending' WHERE group_id='g'"]{
   let mut f=Fixture::new();let (_,r)=f.request();
   f.c.execute_batch(mutation).unwrap();
   assert!(instructions(&f.c,&r,true).is_err(),"{mutation}");
   assert!(retire_invalid(&f.c,&r.id,true).unwrap(),"{mutation}");
   assert!(wakeups(&f.c,"g",true).unwrap().is_empty());
   assert!(cards(&f.c,"g").unwrap().iter().all(|card|card.status=="unavailable"));
 }
}

fn require_review(c: &Connection, run: &TaskRun, reviewer: &str) {
    use crate::groups::rules::{capture, ReviewRule, RuleConfig};
    let config = RuleConfig {
        group_id: run.group_id.clone(),
        review_rules: vec![ReviewRule {
            mode: "all".into(),
            reviewer_member_id: reviewer.into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    capture(c, run, &config, "review this").unwrap();
}

#[test]
fn unavailable_queued_reviewer_does_not_reject_a_private_parent() {
    let mut f = Fixture::new();
    let (id, run) = f.request();
    require_review(&f.c, &run, "r");
    f.finish(&run.id, &accepted(&id));
    let review = f.task("review_request");
    f.c.execute(
        "UPDATE agent_profiles SET runtime_status='unavailable' WHERE member_id='r'",
        [],
    )
    .unwrap();
    let tx = f.c.transaction().unwrap();
    assert!(crate::groups::rules::retire_unavailable_review(&tx, "h", &review.id).unwrap());
    tx.commit().unwrap();
    assert_eq!(
        completion::run_by_id(&f.c, &review.id).unwrap().status,
        "cancelled"
    );
    assert_eq!(
        completion::run_by_id(&f.c, &run.id).unwrap().status,
        "awaiting_review"
    );
    assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
    assert!(completion::human_review(&f.c, &run.id, "approved").unwrap());
    assert_eq!(wakeups(&f.c, "h", true).unwrap(), vec!["g"]);
}

#[test]
fn disclosure_requires_both_approvals_and_survives_only_the_bound_version() {
    let mut f = Fixture::new();
    f.c.execute_batch(
        "UPDATE groups SET group_kind='project',workspace_path=id WHERE id IN ('g','h')",
    )
    .unwrap();
    let source = f.send(Some("member"));
    require_review(&f.c, &completion::run_by_id(&f.c, &source).unwrap(), "a");
    let output = f.finish(&source, REQUEST);
    assert!(cards(&f.c, "h").unwrap().is_empty());
    assert!(completion::human_review(&f.c, &source, "approved").unwrap());
    assert!(!db::get_message_channel_text(&f.c, "g", &output, "final")
        .unwrap()
        .contains("!collab"));
    let target = f.task("collab_request");
    let id = cards(&f.c, "h").unwrap()[0].id.clone();
    require_review(&f.c, &target, "r");
    f.finish(&target.id, &accepted(&id));
    let reviewer = f.task("review_request");
    assert!(isolated(&f.c, &reviewer.id).unwrap());
    assert!(instructions(&f.c, &reviewer, true).unwrap().is_none());
    assert!(cards(&f.c, "g").unwrap()[0].summary.is_none());
    f.finish(&reviewer.id, "CHANGES_REQUESTED: confidential");
    assert!(cards(&f.c, "g").unwrap()[0].summary.is_none());
    assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
    assert!(completion::human_review(&f.c, &target.id, "approved").unwrap());
    assert!(!completion::human_review(&f.c, &target.id, "approved").unwrap());
    let follow = f.task("collab_result");
    assert_eq!(cards(&f.c, "g").unwrap()[0].status, "accepted");
    f.c.execute(
        "UPDATE project_versions SET status='released' WHERE group_id='g'",
        [],
    )
    .unwrap();
    assert!(instructions(&f.c, &follow, true).is_err());
    assert!(retire_invalid(&f.c, &follow.id, true).unwrap());
    assert!(cards(&f.c, "h").unwrap()[0].summary.is_none());
}

#[test]
fn controls_are_exclusive_and_never_reuse_user_or_code_examples() {
    let mut f = Fixture::new();
    for invalid in [
        format!("    {REQUEST}"),
        format!("示例\n{REQUEST}"),
        format!("> {REQUEST}"),
        format!("~~~\n{REQUEST}\n~~~"),
        format!("{REQUEST}\n!delegate @A"),
        REQUEST.replace("ci-share-question", "https://example.invalid/secret"),
        REQUEST.replace("conversation", "all"),
    ] {
        let run = f.send(Some("member"));
        let out = f.finish(&run, &invalid);
        assert!(cards(&f.c, "g").unwrap().is_empty(), "{invalid}");
        assert_eq!(
            db::get_message_channel_text(&f.c, "g", &out, "final").unwrap(),
            invalid
        );
    }
}

#[test]
fn insert_failure_cannot_commit_a_foreign_message_or_half_a_card() {
    let mut f = Fixture::new();
    let source = f.send(Some("member"));
    f.c.execute_batch(
        "CREATE TRIGGER reject_collab BEFORE INSERT ON run_events WHEN NEW.kind='collab_request'
    BEGIN SELECT RAISE(ABORT,'unavailable'); END;",
    )
    .unwrap();
    f.c.execute(
        "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
   VALUES('answer','g','a',?1,?2,'streaming',2)",
        params![source, REQUEST],
    )
    .unwrap();
    f.c.execute(
        "UPDATE task_runs SET status='running',output_message_id='answer' WHERE id=?1",
        [&source],
    )
    .unwrap();
    assert!(completion::finish(&mut f.c, &source).is_err());
    assert_eq!(
        completion::run_by_id(&f.c, &source).unwrap().status,
        "running"
    );
    assert_eq!(
        f.c.query_row(
            "SELECT count(*) FROM messages WHERE group_id='h'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    assert!(cards(&f.c, "g").unwrap().is_empty());
}

#[test]
fn chat_manager_replacement_and_restore_cannot_reactivate_an_old_request() {
    let mut f = Fixture::new();
    let (id, run) = f.request();
    crate::groups::admin::set(&f.c, "h", Some("r")).unwrap();
    crate::groups::admin::set(&f.c, "h", Some("b")).unwrap();
    f.finish(&run.id, &accepted(&id));
    assert_eq!(cards(&f.c, "g").unwrap()[0].status, "unavailable");
    assert!(wakeups(&f.c, "h", true).unwrap().is_empty());
}

#[test]
fn a_similar_full_name_or_an_ambiguous_name_does_not_grant_another_target() {
    for (other, message) in [
        ("CI target two", "Please ask CI target two"),
        ("CI target", "Please ask CI target"),
    ] {
        let mut f = Fixture::new();
        f.c.execute("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind)
       VALUES('other',?1,'same','w','c',1,'chat')",[other]).unwrap();
        f.c.execute_batch("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
         VALUES('w','other','user','User','','',1,'member'),('c','other','chatbot','C','','',1,NULL);").unwrap();
        let id = dispatch::send(&mut f.c, "g", "u", message.into(), &[], Some("member"))
            .unwrap()
            .result
            .run_ids[0]
            .clone();
        f.finish(&id, &REQUEST.replace("CI target", "h"));
        assert_eq!(cards(&f.c, "g").unwrap()[0].status, "unavailable");
        assert!(cards(&f.c, "h").unwrap().is_empty());
    }
}

#[test]
fn revoked_return_cannot_release_sensitive_channels_or_further_commands() {
    let mut f = Fixture::new();
    let (id, r) = f.request();
    f.finish(&r.id, &accepted(&id));
    let back = f.task("collab_result");
    f.c.execute("UPDATE members SET is_active=0 WHERE id='v'", [])
        .unwrap();
    let output = f.finish(&back.id, "no longer authorized");
    let visible = db::get_message_channel_text(&f.c, "g", &output, "final").unwrap();
    assert!(!visible.contains("no longer authorized"));
    assert!(cards(&f.c, "g").unwrap()[0].summary.is_none());
}
