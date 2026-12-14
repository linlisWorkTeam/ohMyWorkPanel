use super::*;
use crate::{db, groups::admin, workflow as wf};

fn fixture() -> (tempfile::NamedTempFile, Connection, Group) {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
      VALUES('g','group','fixture','u','a',1);
      INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
         ('u','g','user','Creator','','',1,'seed-user-root'),('a','g','agent','Admin','','',1,NULL),
         ('b','g','agent','Other','','',1,NULL);
      INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
          VALUES('a','codex','ready',1),('b','codex','ready',1);
      INSERT INTO project_versions(id,group_id,name,kind,status,what,created_at,updated_at)
          VALUES('v','g','v1','draft','awaiting_release','offline',1,1);").unwrap();
    let g = db::get_group(&c, "g").unwrap();
    (file, c, g)
}

fn status(c: &Connection, g: &Group) -> Acceptance {
    board(c, &wf::list_versions(c, &g.id).unwrap())
        .unwrap()
        .remove(0)
}
fn act(
    c: &Connection,
    g: &Group,
    action: &str,
    id: Option<&str>,
    reason: Option<&str>,
) -> AppResult<Acceptance> {
    wf::versions::write(c, |c| {
        decide(c, g, &wf::get_version(c, "v")?, "u", action, id, reason)
    })
}

#[test]
fn archive_work_closes_pending_precheck_even_during_legacy_restore() {
    use crate::groups::archive_work;
    let (_file, mut c, g) = fixture();
    let current = act(&c, &g, "recheck", None, None).unwrap();
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    let tx = c.transaction().unwrap();
    let work = archive_work::inspect(&tx, "g").unwrap();
    assert_eq!(work.queued, [current.run_id.unwrap()]);
    archive_work::terminate(&tx, "g", &work).unwrap();
    tx.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    tx.commit().unwrap();
    let after = status(&c, &g);
    assert_eq!(after.status, "blocked");
    assert_eq!(after.report_id, current.report_id);
    assert!(act(&c, &g, "approve", Some(&after.report_id), None).is_err());
    assert!(act(&c, &g, "recheck", Some(&after.report_id), None).is_ok());
}

#[test]
fn conflicting_versions_do_not_lend_a_released_verdict_to_the_successor() {
    let (_file, mut c, g) = fixture();
    approve_fixture(&mut c, "v", "u");
    let id = status(&c, &g).run_id.unwrap();
    wf::mark_released(&c, "v", None).unwrap();
    let v = wf::get_version(&c, "v").unwrap();
    assert!(released_for_transfer(&c, &v).unwrap().is_some());
    db::insert_run_event(&c, &id, "version_binding", r#"{"versionId":"v"}"#).unwrap();
    assert!(released_for_transfer(&c, &v).unwrap().is_none());
    assert_eq!(wf::get_version(&c, "v").unwrap().status, "released");
}

#[test]
fn conflicting_versions_invalidate_precheck_even_if_the_report_is_unchanged() {
    let (_file, c, g) = fixture();
    let id = act(&c, &g, "recheck", None, None).unwrap().run_id.unwrap();
    assert!(active(&c, &id).unwrap().is_some());
    db::insert_run_event(&c, &id, "version_binding", r#"{"versionId":"v"}"#).unwrap();
    assert!(active(&c, &id).unwrap().is_none());
}

#[test]
fn release_needs_real_precheck_and_user_approval_not_only_a_status() {
    let (_file, c, g) = fixture();
    assert!(wf::mark_released(&c, "v", None).is_err());
    let current = act(&c, &g, "recheck", None, None).unwrap();
    assert_eq!(current.status, "checking");
    assert!(act(&c, &g, "approve", Some(&current.report_id), None).is_err());
    assert!(act(&c, &g, "recheck", Some(&current.report_id), None).is_err());
    assert!(wf::mark_released(&c, "v", None).is_err());
}

#[test]
fn legacy_release_with_pending_wave_cannot_start_precheck() {
    let (_file, c, g) = fixture();
    c.execute(
        "INSERT INTO waves(id,version_id,group_id,idx,title,status,created_at,updated_at)
      VALUES('w','v','g',1,'test','pending',1,1)",
        [],
    )
    .unwrap();
    assert!(act(&c, &g, "recheck", None, None).is_err());
    assert!(wf::mark_released(&c, "v", None).is_err());
}

#[test]
fn legacy_manager_chatbot_cannot_start_a_precheck_or_supersede_the_report() {
    let (_file, c, g) = fixture();
    c.execute_batch(
        "UPDATE members SET kind='chatbot' WHERE id='a';
                     UPDATE agent_profiles SET adapter='mock' WHERE member_id='a';",
    )
    .unwrap();
    assert!(act(&c, &g, "recheck", None, None).is_err());
    assert!(db::get_runs(&c, "g").unwrap().is_empty());
    assert!(load(&c, &wf::get_version(&c, "v").unwrap())
        .unwrap()
        .is_none());
    admin::set(&c, "g", Some("b")).unwrap();
    let replacement = act(&c, &g, "recheck", None, None).unwrap();
    assert_eq!(replacement.admin_member_id, "b");
    assert_eq!(replacement.status, "checking");
}

#[test]
fn legacy_manager_precheck_is_revalidated_before_claim_delivery_approval_and_release() {
    for stage in ["claim", "delivery", "approval", "release"] {
        let (_file, mut c, g) = fixture();
        let current = act(&c, &g, "recheck", None, None).unwrap();
        let run = current.run_id.as_deref().unwrap();
        if matches!(stage, "approval" | "release") {
            respond(&mut c, run, PASS);
        }
        if stage == "release" {
            act(&c, &g, "approve", Some(&current.report_id), None).unwrap();
        }
        c.execute_batch(
            "UPDATE members SET kind='chatbot' WHERE id='a';
                         UPDATE agent_profiles SET adapter='mock' WHERE member_id='a';",
        )
        .unwrap();
        match stage {
            "claim" => assert!(!precheck::ready(&c, run).unwrap()),
            "delivery" => {
                respond(&mut c, run, PASS);
                let v = wf::get_version(&c, "v").unwrap();
                assert_ne!(load(&c, &v).unwrap().unwrap().result.status, "pending");
            }
            "approval" => assert!(act(&c, &g, "approve", Some(&current.report_id), None).is_err()),
            "release" => assert!(wf::mark_released(&c, "v", None).is_err()),
            _ => unreachable!(),
        }
        assert_eq!(status(&c, &g).status, "stale");
        assert!(wf::get_version(&c, "v").unwrap().released_at.is_none());
    }
}

#[test]
fn manager_replacement_and_return_cannot_reactivate_a_previous_report() {
    let (_file, c, g) = fixture();
    let current = act(&c, &g, "recheck", None, None).unwrap();
    admin::set(&c, "g", Some("b")).unwrap();
    admin::set(&c, "g", Some("a")).unwrap();
    assert!(active(&c, current.run_id.as_ref().unwrap())
        .unwrap()
        .is_none());
    assert_eq!(status(&c, &g).status, "stale");
}

const PASS: &str = r#"!precheck {"decision":"pass","reason":"ready","issues":[],"risks":[]}"#;
fn respond(c: &mut Connection, id: &str, text: &str) {
    let message = db::id();
    c.execute("INSERT INTO messages SELECT ?1,group_id,agent_member_id,id,?2,'streaming',2 FROM task_runs WHERE id=?3",
        rusqlite::params![message,text,id]).unwrap();
    c.execute(
        "UPDATE task_runs SET status='running',output_message_id=?1 WHERE id=?2",
        rusqlite::params![message, id],
    )
    .unwrap();
    crate::groups::completion::finish(c, id).unwrap().unwrap();
}

pub(crate) fn approve_fixture(c: &mut Connection, version_id: &str, sender: &str) {
    let v = wf::get_version(c, version_id).unwrap();
    let group = db::get_group(c, &v.group_id).unwrap();
    let previous = load(c, &v).unwrap().map(|s| s.result.report_id);
    let checking = wf::versions::write(c, |c| {
        decide(c, &group, &v, sender, "recheck", previous.as_deref(), None)
    })
    .unwrap();
    respond(c, checking.run_id.as_deref().expect("precheck task"), PASS);
    let accepted = wf::versions::write(c, |c| {
        decide(
            c,
            &group,
            &v,
            sender,
            "approve",
            Some(&checking.report_id),
            None,
        )
    })
    .unwrap();
    assert_eq!(accepted.status, "approved");
}

#[test]
fn archived_history_retains_recorded_decision_and_rechecks_the_report_after_restore() {
    let (_file, mut c, g) = fixture();
    let first = act(&c, &g, "recheck", None, None).unwrap();
    respond(&mut c, first.run_id.as_deref().unwrap(), PASS);
    let rejected = act(
        &c,
        &g,
        "reject",
        Some(&first.report_id),
        Some("missing docs"),
    )
    .unwrap();
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    let archived = status(&c, &g);
    assert_eq!(archived.status, rejected.status);
    assert_eq!(archived.reason, rejected.reason);
    assert_eq!(archived.decided_by, rejected.decided_by);
    assert!(act(&c, &g, "recheck", Some(&first.report_id), None).is_err());
    c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    admin::set(&c, "g", Some("b")).unwrap();
    assert_eq!(status(&c, &g).status, "stale");
}

#[test]
fn rejection_recheck_approval_and_release_are_distinct_and_bound_to_one_report() {
    let (file, mut c, g) = fixture();
    let first = act(&c, &g, "recheck", None, None).unwrap();
    respond(
        &mut c,
        first.run_id.as_deref().unwrap(),
        &PASS.replace("pass", "reject"),
    );
    assert_eq!(status(&c, &g).status, "blocked");
    assert!(act(&c, &g, "approve", Some(&first.report_id), None).is_err());
    let second = act(&c, &g, "recheck", Some(&first.report_id), None).unwrap();
    respond(&mut c, second.run_id.as_deref().unwrap(), PASS);
    assert_eq!(status(&c, &g).status, "pending");
    assert!(act(&c, &g, "approve", Some(&first.report_id), None).is_err());
    assert!(act(&c, &g, "reject", Some(&second.report_id), Some("  ")).is_err());
    let denied = act(
        &c,
        &g,
        "reject",
        Some(&second.report_id),
        Some("missing docs"),
    )
    .unwrap();
    assert_eq!(denied.reason, "missing docs");
    assert_eq!(denied.status, "rejected");
    assert_eq!(denied.decided_by.as_deref(), Some("u"));
    assert!(wf::mark_released(&c, "v", None).is_err());
    let third = act(&c, &g, "recheck", Some(&second.report_id), None).unwrap();
    respond(&mut c, third.run_id.as_deref().unwrap(), PASS);
    let accepted = act(&c, &g, "approve", Some(&third.report_id), None).unwrap();
    assert_eq!(accepted.status, "approved");
    assert!(act(&c, &g, "approve", Some(&third.report_id), None).is_err());
    assert_eq!(wf::get_version(&c, "v").unwrap().status, "awaiting_release");
    drop(c);
    let c = db::open_db(file.path()).unwrap();
    wf::mark_released(&c, "v", None).unwrap();
    admin::set(&c, "g", Some("b")).unwrap();
    assert_eq!(status(&c, &g).status, "approved");
    assert!(act(&c, &g, "recheck", Some(&third.report_id), None).is_err());
    assert!(wf::versions::current(&c, "g").unwrap().is_none());
}

#[test]
fn changed_roadmap_or_replaced_precheck_invalidates_final_user_authority() {
    let (_file, mut c, g) = fixture();
    approve_fixture(&mut c, "v", "u");
    let old = status(&c, &g);
    wf::update_roadmap(
        &c,
        "v",
        &serde_json::from_value(serde_json::json!({"how":"new process"})).unwrap(),
    )
    .unwrap();
    assert_eq!(status(&c, &g).status, "stale");
    assert!(wf::mark_released(&c, "v", None).is_err());
    let next = act(&c, &g, "recheck", Some(&old.report_id), None).unwrap();
    respond(&mut c, next.run_id.as_deref().unwrap(), PASS);
    act(&c, &g, "approve", Some(&next.report_id), None).unwrap();
    c.execute(
        "UPDATE messages SET content='replaced' WHERE parent_run_id=?1",
        [next.run_id.unwrap()],
    )
    .unwrap();
    assert_eq!(status(&c, &g).status, "stale");
    assert!(wf::mark_released(&c, "v", None).is_err());
}

#[test]
fn inbox_version_action_is_bound_to_a_current_report_and_own_seat() {
    use crate::operations::notifications::{feed, target};
    let (file, mut c, g) = fixture();
    let inbox = |user: Option<&str>| {
        let mut db = db::open_db(file.path()).unwrap();
        let tx = db.transaction().unwrap();
        let values = serde_json::to_value(feed(&tx, user, None).unwrap()).unwrap();
        values
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "version_acceptance")
            .cloned()
            .collect::<Vec<_>>()
    };
    let open = |id: &str| {
        let mut db = db::open_db(file.path()).unwrap();
        let tx = db.transaction().unwrap();
        serde_json::to_value(target(&tx, None, id).unwrap()).unwrap()
    };
    let first = act(&c, &g, "recheck", None, None).unwrap();
    assert!(inbox(None).is_empty());
    respond(&mut c, first.run_id.as_deref().unwrap(), PASS);
    assert!(inbox(Some("not-a-member")).is_empty());
    let mine = inbox(None);
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0]["objectId"], "v");
    assert!(mine[0].get("version").is_none());
    let id = mine[0]["id"].as_str().unwrap();
    assert_eq!(open(id)["version"]["senderMemberId"], "u");
    assert_eq!(open(id)["version"]["record"]["reportId"], first.report_id);
    assert!(act(&c, &g, "reject", Some(&first.report_id), Some("  ")).is_err());
    act(
        &c,
        &g,
        "reject",
        Some(&first.report_id),
        Some("more evidence"),
    )
    .unwrap();
    assert!(open(id).is_null());
    let second = act(&c, &g, "recheck", Some(&first.report_id), None).unwrap();
    respond(&mut c, second.run_id.as_deref().unwrap(), PASS);
    assert_ne!(inbox(None)[0]["id"], id);
    assert!(act(&c, &g, "approve", Some(&first.report_id), None).is_err());
    admin::set(&c, "g", Some("b")).unwrap();
    assert!(inbox(None).is_empty());
}
