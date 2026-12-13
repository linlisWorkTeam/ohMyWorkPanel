use super::*;
use crate::db;
use rusqlite::params;

const VERSION: &str = "f17be7c2-5f96-4b40-9201-6bba4bb114ee";

fn fixture() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("panel.sqlite3");
    db::init_db(&path).unwrap();
    let c = db::open_db(&path).unwrap();
    c.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
         VALUES('g','PRIVATE','shared','u','a',1),('peer','PRIVATE','shared','p','b',1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
         VALUES('u','g','user','PRIVATE','','',1), ('a','g','agent','PRIVATE','','',1),
               ('reviewer','g','agent','PRIVATE','','',1),('p','peer','user','PRIVATE','','',1),
               ('b','peer','agent','PRIVATE','','',1);
         INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES
           ('root','g','u','PRIVATE user','completed',1),
           ('peer-root','peer','p','PRIVATE peer','completed',1);
         INSERT INTO experiences(id,group_id,source_member_id,title,content,created_at,updated_at)
           VALUES('x','g','a','PRIVATE','PRIVATE knowledge',1,1);
         INSERT INTO app_settings(key,value) VALUES('waiting.requests.u','PRIVATE draft');",
    )
    .unwrap();
    (dir, c)
}

fn run(c: &Connection, status: &str) -> String {
    let id = db::create_task_run(c, "g", "root", "a", None, 0).unwrap();
    db::insert_run_event(c, &id, "user_dispatch", "{}").unwrap();
    c.execute(
        "UPDATE task_runs SET status=?2,error_message='PRIVATE' WHERE id=?1",
        params![id, status],
    )
    .unwrap();
    id
}

#[test]
fn confirmed_reviews_are_distinct_from_delivery_and_unresolved_queue_entries() {
    let (_dir, c) = fixture();
    let plain = run(&c, "completed");
    c.execute(
        "INSERT INTO messages VALUES('out','g','a',?1,'PRIVATE result','completed',2)",
        [&plain],
    )
    .unwrap();
    c.execute(
        "UPDATE task_runs SET output_message_id='out' WHERE id=?1",
        [&plain],
    )
    .unwrap();
    let waiting = run(&c, "queued");
    db::insert_run_event(
        &c,
        &waiting,
        "queue_instruction",
        r#"{"instruction":"PRIVATE"}"#,
    )
    .unwrap();
    run(&c, "running");
    let pending = run(&c, "failed");
    db::insert_run_event(&c, &pending, "queue_pending", "{}").unwrap();
    let settled = run(&c, "failed");
    db::insert_run_event(&c, &settled, "queue_pending", "{}").unwrap();
    db::insert_run_event(&c, &settled, "queue_resolved", "{}").unwrap();
    for decision in ["approved", "rejected", "pending"] {
        let id = run(&c, "awaiting_review");
        c.execute(
            "UPDATE task_runs SET review_status='pending' WHERE id=?1",
            [&id],
        )
        .unwrap();
        if decision != "pending" {
            assert!(crate::groups::completion::human_review(&c, &id, decision).unwrap());
        }
    }
    let changes = c.total_changes();
    let report = snapshot(&c, "g").unwrap();
    assert_eq!(changes, c.total_changes());
    assert!(report.progress.contains("已完成 2 项"));
    assert!(report.progress.contains("执行中 1 项"));
    assert!(report.pending.contains("排队 1 项"));
    assert!(report.pending.contains("待审 1 项"));
    assert!(report.pending.contains("待决 1 项"));
    assert!(report.decisions.contains("通过 1 项"));
    assert!(report.decisions.contains("退回 1 项"));
    assert!(report.memory.contains("本群项目知识"));
    assert!(!serde_json::to_string(&report).unwrap().contains("PRIVATE"));
}

#[test]
fn foreign_and_private_tasks_or_unverified_approvals_are_not_announced() {
    let (_dir, c) = fixture();
    let before = snapshot(&c, "g").unwrap();
    for kind in [
        "knowledge_request",
        "ask_turn",
        "review_decision",
        "collab_result",
        "collab_request",
    ] {
        let id = run(&c, "running");
        db::insert_run_event(&c, &id, kind, "PRIVATE").unwrap();
    }
    let peer = db::create_task_run(&c, "peer", "peer-root", "b", None, 0).unwrap();
    db::insert_run_event(&c, &peer, "user_dispatch", "{}").unwrap();
    let bad_root = run(&c, "running");
    c.execute(
        "UPDATE task_runs SET root_message_id='peer-root' WHERE id=?1",
        [bad_root],
    )
    .unwrap();
    let bad_agent = run(&c, "queued");
    c.execute(
        "UPDATE task_runs SET agent_member_id='b' WHERE id=?1",
        [bad_agent],
    )
    .unwrap();
    assert_eq!(snapshot(&c, "g").unwrap(), before);
    for payload in [
        "PRIVATE",
        r#"{"reviewer":"b","decision":"approved"}"#,
        r#"{"reviewer":"human","decision":"rejected"}"#,
    ] {
        let id = run(&c, "completed");
        c.execute(
            "UPDATE task_runs SET review_status='approved' WHERE id=?1",
            [&id],
        )
        .unwrap();
        db::insert_run_event(&c, &id, "review_approved", payload).unwrap();
    }
    assert_eq!(snapshot(&c, "g").unwrap().decisions, before.decisions);
}

#[test]
fn only_verifiable_current_version_and_public_goal_counts_reach_the_card() {
    let (_dir, c) = fixture();
    c.execute(
        "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at,released_at) VALUES
         (?1,'g','PRIVATE name','draft','planning',1,1,NULL),
         ('past','g','PRIVATE','draft','released',1,1,2),
         ('legacy','g','PRIVATE','draft','asking',1,1,NULL),
         ('peer-version','peer','PRIVATE','draft','ready',1,1,NULL)",[VERSION]
    ).unwrap();
    c.execute_batch(
        "INSERT INTO app_settings VALUES('version.readonly.legacy','g');
         INSERT INTO goals(id,group_id,objective,status,budget_json,created_at) VALUES
             ('first','g','PRIVATE goal','active','{}',1),('second','g','PRIVATE','paused','{}',2),
             ('wait','g','PRIVATE','awaiting_approval','{}',2),('third','peer','PRIVATE','active','{}',3);"
    ).unwrap();
    let report = snapshot(&c, "g").unwrap();
    assert!(report.versions.contains(VERSION));
    assert!(report.versions.contains("规划"));
    assert!(report.versions.contains("已发布 1 个"));
    assert!(report.goals.contains("进行中 1 个"));
    assert!(report.goals.contains("暂停 1 个"));
    assert!(report.goals.contains("待审批 1 个"));
    assert!(!serde_json::to_string(&report).unwrap().contains("PRIVATE"));
    c.execute(
        "DELETE FROM app_settings WHERE key='version.readonly.legacy'",
        [],
    )
    .unwrap();
    let conflict = snapshot(&c, "g").unwrap();
    assert!(conflict.versions.contains("选择"));
    assert!(!conflict.versions.contains(VERSION));
    c.execute(
        "UPDATE project_versions SET id='PRIVATE-id',status='PRIVATE-status' WHERE id='legacy'",
        [],
    )
    .unwrap();
    c.execute("DELETE FROM project_versions WHERE id=?1", [VERSION])
        .unwrap();
    let unknown = snapshot(&c, "g").unwrap();
    assert!(!serde_json::to_string(&unknown).unwrap().contains("PRIVATE"));
}

#[test]
fn empty_project_is_complete_bounded_and_stable_with_no_generated_task() {
    let (_dir, c) = fixture();
    let changes = c.total_changes();
    let report = snapshot(&c, "g").unwrap();
    assert_eq!(snapshot(&c, "g").unwrap(), report);
    assert_eq!(changes, c.total_changes());
    let mut card = serde_json::to_value(&report).unwrap();
    let fields = card.as_object_mut().unwrap();
    assert_eq!(fields.len(), 6);
    for value in fields.values() {
        let text = value.as_str().unwrap();
        assert!(!text.trim().is_empty() && text.chars().count() <= 120);
    }
    fields.insert("extra".into(), serde_json::Value::Null);
    assert!(serde_json::from_value::<Report>(card).is_err());
}

#[test]
fn agent_verdict_requires_the_assigned_reviewer_and_one_matching_event() {
    let (_dir, c) = fixture();
    let id = run(&c, "completed");
    c.execute(
        "UPDATE task_runs SET review_status='approved' WHERE id=?1",
        [&id],
    )
    .unwrap();
    let verdict = r#"{"reviewer":"reviewer","decision":"approved"}"#;
    db::insert_run_event(&c, &id, "review_approved", verdict).unwrap();
    assert!(snapshot(&c, "g").unwrap().decisions.contains("暂无"));
    c.execute(
        "UPDATE task_runs SET reviewer_member_id='reviewer' WHERE id=?1",
        [&id],
    )
    .unwrap();
    assert!(snapshot(&c, "g").unwrap().decisions.contains("通过 1 项"));
    db::insert_run_event(&c, &id, "review_approved", verdict).unwrap();
    assert!(snapshot(&c, "g").unwrap().decisions.contains("暂无"));
}

#[test]
fn private_request_children_do_not_become_public_queue_counts() {
    let (_dir, c) = fixture();
    let before = snapshot(&c, "g").unwrap();
    let private = run(&c, "completed");
    db::insert_run_event(&c, &private, "collab_result", "{}").unwrap();
    c.execute(
        "INSERT INTO messages VALUES('private','g','a',?1,'PRIVATE response','completed',2)",
        [&private],
    )
    .unwrap();
    c.execute(
        "UPDATE task_runs SET output_message_id='private' WHERE id=?1",
        [&private],
    )
    .unwrap();
    let child = db::create_task_run(&c, "g", "private", "reviewer", Some(&private), 1).unwrap();
    db::insert_run_event(&c, &child, "review_request", "{}").unwrap();
    assert_eq!(snapshot(&c, "g").unwrap(), before);
}

fn transferred(c: &Connection) {
    c.execute_batch(
        "INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
         VALUES('a','codex','ready',1),('reviewer','codex','ready',1);",
    )
    .unwrap();
    crate::groups::admin::set(c, "g", Some("reviewer")).unwrap();
    assert_eq!(
        crate::groups::admin::transfer::cards(c, "g").unwrap().len(),
        1
    );
}

#[test]
fn manager_identity_repair_skips_false_handoff_and_clears_stale_term() {
    use crate::groups::admin::{self, transfer};
    let (_dir, c) = fixture();
    transferred(&c);
    c.execute_batch(
        "UPDATE members SET kind='chatbot' WHERE id='a';
        UPDATE agent_profiles SET adapter='chatbot-deepseek' WHERE member_id='a';
        UPDATE groups SET admin_member_id='a' WHERE id='g';",
    )
    .unwrap();
    admin::set(&c, "g", Some("reviewer")).unwrap();
    assert_eq!(
        db::get_group(&c, "g").unwrap().admin_member_id.as_deref(),
        Some("reviewer")
    );
    assert!(
        db::get_setting_str(&c, &format!("{}current", transfer::prefix("g")))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM app_settings WHERE key LIKE 'manager.a2a.%'",
            [],
            |r| r.get::<_, usize>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn manager_identity_rechecked_at_both_handoff_claim_and_prompt() {
    use crate::groups::{admin::transfer, completion};
    for claimed in [false, true] {
        let (_dir, mut c) = fixture();
        transferred(&c);
        let id = db::create_task_run(&c, "g", "root", "reviewer", None, 0).unwrap();
        db::insert_run_event(&c, &id, "user_dispatch", "{}").unwrap();
        c.execute("UPDATE task_runs SET status='running' WHERE id=?1", [&id])
            .unwrap();
        let task = completion::run_by_id(&c, &id).unwrap();
        if claimed {
            let tx = c.transaction().unwrap();
            transfer::receive(&tx, "g", &id).unwrap();
            tx.commit().unwrap();
            assert!(transfer::input(&c, &task).unwrap().is_some());
        }
        c.execute(
            "UPDATE agent_profiles SET adapter='chatbot-deepseek' WHERE member_id='reviewer'",
            [],
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        transfer::receive(&tx, "g", &id).unwrap();
        tx.commit().unwrap();
        let events: usize = c
            .query_row(
                "SELECT COUNT(*) FROM run_events WHERE kind='manager_transfer' AND run_id=?1",
                [&id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(events, usize::from(claimed));
        assert!(transfer::input(&c, &task).unwrap().is_none());
        assert_eq!(transfer::cards(&c, "g").unwrap().len(), 1);
    }
}
