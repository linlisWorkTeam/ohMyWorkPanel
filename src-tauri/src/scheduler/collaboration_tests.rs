//! End-to-end SQLite scheduling without a provider or network.
use super::*;
use crate::{
    db,
    groups::{collaboration, completion, dispatch, queue, queue_lifecycle},
};

mod nested;
mod waiting;

struct Fixture {
    _file: tempfile::NamedTempFile,
    c: rusqlite::Connection,
    state: SchedulerState,
}
impl Fixture {
    fn new() -> Self {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let c = open_db(file.path()).unwrap();
        c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind,announcement)
        VALUES('g','Source','private-path','u','a',1,'chat','ambient-source'),
              ('h','Target','private-path','v','b',1,'chat','ambient-target');
     INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('actor','user','',1,0);
     INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
        ('u','g','user','User','','',1,'actor'),('a','g','chatbot','A','','private-role',1,NULL),
        ('v','h','user','User','','',1,'actor'),('b','h','chatbot','B','','private-role',1,NULL),
        ('r','h','agent','Review','','',1,NULL);
     INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
        VALUES('a','chatbot','ready',1),('b','chatbot','ready',1),('r','mock','ready',1);
     INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
        VALUES('m1','g','u','unrelated-source','completed',1),('m2','h','v','target-only-evidence','completed',1);
     INSERT INTO experiences(id,group_id,source_member_id,title,content,created_at,updated_at)
        VALUES ('e','h','b','private-memory','private-memory',1,1);").unwrap();
        let state = SchedulerState {
            db_path: file.path().to_owned(),
            event_sender: EventSender::Web(tokio::sync::broadcast::channel(32).0),
            cancellations: Default::default(),
            scheduling_groups: Default::default(),
            live_sessions: Default::default(),
        };
        Self {
            _file: file,
            c,
            state,
        }
    }

    fn claim(&mut self, group: &str) -> ExecutionContext {
        let (id, _) = try_claim_next(&mut self.c, group, &mut false, Some(true))
            .unwrap()
            .unwrap();
        get_execution_context(&self.state, &id).unwrap()
    }
    fn finish(&mut self, run: &TaskRun, text: &str) {
        append_delta(&self.state, run, "final", text, false).unwrap();
        completion::finish(&mut self.c, &run.id).unwrap().unwrap();
    }
    fn request(&mut self) -> (String, String) {
        dispatch::send(
            &mut self.c,
            "g",
            "u",
            "please ask Target".into(),
            &[],
            Some("actor"),
        )
        .unwrap();
        let src = self.claim("g");
        assert!(src.prompt.contains("!collab "));
        self.finish(
            &src.run,
            r#"!collab {"group":"Target","scope":"conversation","question":"public question"}"#,
        );
        let id = collaboration::cards(&self.c, "g").unwrap().remove(0).id;
        let (run, _) = queue::next(&self.c, "h").unwrap().unwrap();
        (id, run)
    }
}

#[test]
fn target_and_return_are_fresh_nonresumable_and_only_receive_their_own_material() {
    let mut f = Fixture::new();
    db::set_setting_str(&f.c, "worker.prompt.a", "source-only-prompt").unwrap();
    db::set_setting_str(&f.c, "worker.prompt.b", "target-only-prompt").unwrap();
    let (request, id) = f.request();
    assert!(try_claim_next(&mut f.c, "h", &mut false, Some(false))
        .unwrap()
        .is_none());
    assert!(!queue_lifecycle::desktop_wakeups(&f.c)
        .unwrap()
        .contains(&"h".into()));
    let target = f.claim("h");
    assert_eq!(target.run.id, id);
    assert!(
        target.prompt.contains("target-only-evidence") && target.prompt.contains("public question")
    );
    for secret in [
        "unrelated-source",
        "please ask Target",
        "private-role",
        "source-only-prompt",
        "target-only-prompt",
        "ambient-target",
        "private-memory",
        "private-path",
        "!保存经验",
    ] {
        assert!(!target.prompt.contains(secret), "{secret}");
    }
    assert!(target.continued && target.recent_chat.is_empty());
    assert!(conversation::chatbot_window(&f.c, &target.run, 10)
        .unwrap()
        .1
        .is_empty());
    assert!(!crate::groups::review_context::saved(&f.c, &target.run).unwrap());
    let mut rx = web_sender(&f.state).unwrap().subscribe();
    append_delta(&f.state, &target.run, "thinking", "private-thinking", false).unwrap();
    f.finish(&target.run,&format!(r#"!collab-result {{"requestId":"{request}","decision":"accept","summary":"public answer"}}"#));
    while let Ok(msg) = rx.try_recv() {
        assert!(!msg.contains("private-thinking") && !msg.contains("!collab-result"));
    }
    let back = f.claim("g");
    assert!(back.prompt.contains("public answer") && back.prompt.contains("please ask Target"));
    assert!(
        !back.prompt.contains("target-only-evidence") && !back.prompt.contains("unrelated-source")
    );
    assert!(back.recent_chat.is_empty() && back.continued);
    assert!(!back.prompt.contains("-only-prompt"));
}

#[test]
fn edits_and_retries_cannot_reissue_the_grant_and_failures_release_the_queue() {
    let mut f = Fixture::new();
    let (_, run_id) = f.request();
    let edit = queue::QueueAction {
        action: "edit".into(),
        run_id: Some(run_id.clone()),
        group_id: "h".into(),
        instruction: Some("different scope".into()),
        ..Default::default()
    };
    assert!(queue::apply(&f.c, &edit).is_err());
    let target = f.claim("h");
    append_delta(&f.state, &target.run, "final", "private-partial", false).unwrap();
    queue_lifecycle::fail(&mut f.c, &run_id, "private-provider-error").unwrap();
    assert!(queue::snapshot(&f.c, "h").unwrap().pending.is_empty());
    assert_eq!(
        collaboration::cards(&f.c, "g").unwrap()[0].status,
        "unavailable"
    );
    let content: String =
        f.c.query_row(
            "SELECT content FROM messages WHERE parent_run_id=?1",
            [&run_id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!content.contains("private-partial"));
    let retry = queue::QueueAction {
        action: "retry".into(),
        ..edit
    };
    assert!(queue::apply(&f.c, &retry).is_err());
    dispatch::send(
        &mut f.c,
        "h",
        "v",
        "subsequent request".into(),
        &[],
        Some("actor"),
    )
    .unwrap();
    let next = f.claim("h");
    assert!(!next.recent_chat.contains("public question"));
}

#[test]
fn isolated_reviewer_receives_the_public_candidate_only() {
    use crate::groups::rules::{self, ReviewRule, RuleConfig};
    let mut f = Fixture::new();
    f.c.execute("UPDATE groups SET group_kind='project' WHERE id='h'", [])
        .unwrap();
    rules::save(
        &f.c,
        Some("actor"),
        &RuleConfig {
            group_id: "h".into(),
            announcement: "ambient-target".into(),
            review_rules: vec![ReviewRule {
                mode: "all".into(),
                reviewer_member_id: "r".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    )
    .unwrap();
    let (request, _) = f.request();
    let target = f.claim("h");
    f.finish(&target.run,&format!(r#"!collab-result {{"requestId":"{request}","decision":"accept","summary":"permitted summary"}}"#));
    assert!(queue::next(&f.c, "g").unwrap().is_none());
    let review = f.claim("h");
    assert_eq!(review.run.agent_member_id, "r");
    assert!(review.prompt.contains("permitted summary"));
    for secret in [
        request.as_str(),
        "!collab-result",
        "target-only-evidence",
        "public question",
        "private-memory",
        "ambient-target",
    ] {
        assert!(!review.prompt.contains(secret), "{secret}");
    }
    assert!(review.continued && review.recent_chat.is_empty());
    f.finish(&review.run, "APPROVED");
    assert_eq!(
        collaboration::cards(&f.c, "g").unwrap()[0].status,
        "accepted"
    );
    let result = f.claim("g");
    assert!(result.prompt.contains("permitted summary"));
}

#[test]
fn restarting_preserves_queued_requests_but_retires_private_partial_outputs() {
    let mut f = Fixture::new();
    let (_, id) = f.request();
    queue_lifecycle::recover(&f.c).unwrap();
    assert_eq!(queue::next(&f.c, "h").unwrap().unwrap().0, id);
    let target = f.claim("h");
    append_delta(
        &f.state,
        &target.run,
        "final",
        "partial before restart",
        false,
    )
    .unwrap();
    queue_lifecycle::recover(&f.c).unwrap();
    assert_eq!(
        collaboration::cards(&f.c, "g").unwrap()[0].status,
        "unavailable"
    );
    assert!(queue::snapshot(&f.c, "h").unwrap().pending.is_empty());
    assert!(queue::next(&f.c, "g").unwrap().is_none());
    assert!(queue::next(&f.c, "h").unwrap().is_none());
    assert_eq!(
        f.c.query_row(
            "SELECT content FROM messages WHERE parent_run_id=?1",
            [id],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "跨群协作未完成。"
    );
}

#[test]
fn isolated_turn_cannot_replace_or_read_saved_sessions() {
    let mut f = Fixture::new();
    f.request();
    let target = f.claim("h");
    assert!(conversation::session::simulated(&f.c, &target.run).is_none());
    assert!(db::get_cli_session_id(&f.c, "b").unwrap().is_none());
}

#[test]
fn silent_private_task_may_continue_waiting_but_cannot_change_instructions() {
    use crate::groups::{queue_access::act, run_control};
    let mut f = Fixture::new();
    f.request();
    let task = f.claim("h");
    let id = &task.run.id;
    let action = |action: &str| queue::QueueAction {
        group_id: "h".into(),
        run_id: Some(id.clone()),
        action: action.into(),
        ..Default::default()
    };
    assert!(act(&mut f.c, Some("actor"), &action("pause")).is_err());
    let edit = queue::QueueAction {
        instruction: Some("do something else".into()),
        ..action("append")
    };
    assert!(act(&mut f.c, Some("actor"), &edit).is_err());
    db::insert_run_event(&f.c, id, "silence_warning", "{}").unwrap();
    let wait = queue::QueueAction {
        warning_id: run_control::warning_id(&f.c, id).unwrap(),
        ..action("continue_waiting")
    };
    act(&mut f.c, Some("actor"), &wait).unwrap();
    assert!(run_control::warning_id(&f.c, id).unwrap().is_none());
}

#[test]
fn wakeup_event_is_consumed_once_even_if_the_other_group_is_occupied() {
    let mut f = Fixture::new();
    f.request();
    let mut rx = web_sender(&f.state).unwrap().subscribe();
    f.state.scheduling_groups.lock().unwrap().insert("h".into());
    super::collaboration::wake(&f.state, "g").unwrap();
    let event: serde_json::Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
    assert_eq!(event["kind"], "refresh");
    assert_eq!(event["groupId"], "h");
    super::collaboration::wake(&f.state, "g").unwrap();
    assert!(rx.try_recv().is_err());
    assert_eq!(collaboration::wakeups(&f.c, "g", true).unwrap(), vec!["h"]);
}
