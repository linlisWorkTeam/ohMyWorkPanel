use super::*;
use crate::db;
use rusqlite::{Connection, TransactionBehavior};

fn fixture() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("panel.sqlite3");
    db::init_db(&path).unwrap();
    let c = db::open_db(&path).unwrap();
    // Shared workspace, identical name and login. Neither identifies a group.
    for g in ["a", "ab"] {
        c.execute_batch(&format!("
          INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
            VALUES('{g}','Twin','shared','owner-{g}','bot-{g}',1);
          INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,auth_user_id,created_at,roster_hidden) VALUES
            ('owner-{g}','{g}','user','Owner','','','seed-user-root',1,0),
            ('bot-{g}','{g}','agent','Bot','','',NULL,2,1);
          INSERT INTO agent_profiles(member_id,adapter,api_key,system_locked,updated_at)
            VALUES('bot-{g}','codex','key-{g}',1,1);
          INSERT INTO connecter_provider_profiles(member_id,base_url,bearer_token,group_ref,target_subject_id,env,created_at,updated_at)
            VALUES('bot-{g}','','token-{g}','same-remote','','',1,1);
          INSERT INTO group_invites(token,group_id,member_id,expires_at,created_at)
            VALUES('invite-{g}','{g}','owner-{g}',2,1);
          INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
            VALUES('m-{g}','{g}','owner-{g}','hi','completed',1);
          INSERT INTO mentions VALUES('m-{g}','bot-{g}');
          INSERT INTO message_feedback VALUES('m-{g}','owner-{g}','up',1);
          INSERT INTO message_attachments VALUES('file-{g}','m-{g}','f','text/plain',x'41',1,1);
          INSERT INTO group_extensions VALUES('{g}','plugin',1,1);
          INSERT INTO chat_context_summaries VALUES('{g}','history',1,1);
          INSERT INTO group_read_cursors VALUES('seed-user-root','{g}',1);
          INSERT INTO experiences(id,group_id,source_member_id,title,content,tags,created_at,updated_at)
            VALUES('note-{g}','{g}','bot-{g}','Title','private-{g}','tags',1,2);
          INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at,requester_member_id)
            VALUES('v-{g}','{g}','V1','draft','planning',1,1,'owner-{g}');
          INSERT INTO waves(id,version_id,group_id,idx,title,status,created_at,updated_at)
            VALUES('w-{g}','v-{g}','{g}',0,'Wave','done',1,1);
          INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,status,created_at,wave_id,version_id)
            VALUES('run-{g}','{g}','m-{g}','bot-{g}','completed',1,'w-{g}','v-{g}');
          INSERT INTO run_events(id,run_id,kind,payload,created_at)
            VALUES('event-{g}','run-{g}','finished','{{}}',1);
          INSERT INTO roadmap_items(id,group_id,title,created_at) VALUES('r-{g}','{g}','Plan',1);
          INSERT INTO features(id,group_id,title,assignee_member_id,target_roadmap_item_id,created_at,updated_at)
            VALUES('f-{g}','{g}','Feature','bot-{g}','r-{g}',1,1);
          INSERT INTO feature_tasks(id,feature_id,title,created_at)
            VALUES('t-{g}','f-{g}','Task',1);
          INSERT INTO roadmap_orchestrations(id,group_id,roadmap_item_id,status,cursor_feature_id,cursor_task_id,current_run_id,created_at,updated_at)
            VALUES('o-{g}','{g}','r-{g}','done','f-{g}','t-{g}','run-{g}',1,1);
          INSERT INTO content_campaigns(id,group_id,requested_by,planner_agent_id,writer_agent_id,status,source_mode,head_ref,snapshot_json,planner_run_id,created_at,updated_at)
            VALUES('ad-{g}','{g}','owner-{g}','bot-{g}','bot-{g}','failed','mode','HEAD','{{}}','run-{g}',1,1);
          INSERT INTO goals(id,group_id,objective,status,budget_json,created_at)
            VALUES('goal-{g}','{g}','Objective','completed','{{}}',1);
          INSERT INTO goal_rounds(goal_id,idx,verdict,tokens_used,finished_at)
            VALUES('goal-{g}',1,'done',1,1);
        ")).unwrap();
    }
    (dir, c)
}

fn remove(c: &mut Connection) -> AppResult<()> {
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    check(&tx, "a")?;
    purge(&tx, "a")?;
    tx.commit().map_err(|e| e.to_string())
}

fn count(c: &Connection, sql: &str) -> i64 {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn only_owned_records_are_purged_even_in_a_database_without_cascades() {
    for legacy in [false, true] {
        let (_dir, mut c) = fixture();
        if legacy {
            // Earlier panel builds created or rebuilt tables without FK clauses.
            c.execute_batch(
                "PRAGMA foreign_keys=OFF;
                 CREATE TABLE old_members AS SELECT * FROM members;
                 DROP TABLE members;
                 ALTER TABLE old_members RENAME TO members;
                 CREATE UNIQUE INDEX member_identity ON members(id);
                 CREATE TABLE old_profiles AS SELECT * FROM agent_profiles;
                 DROP TABLE agent_profiles;
                 ALTER TABLE old_profiles RENAME TO agent_profiles;
                 CREATE TABLE old_events AS SELECT * FROM run_events;
                 DROP TABLE run_events;
                 ALTER TABLE old_events RENAME TO run_events;
                 PRAGMA foreign_keys=ON;",
            )
            .unwrap();
            assert_eq!(
                count(
                    &c,
                    "SELECT COUNT(*) FROM pragma_foreign_key_list('members')"
                ),
                0
            );
            assert_eq!(count(&c, "PRAGMA foreign_keys"), 1);
        }
        remove(&mut c).unwrap();
        assert_eq!(
            count(&c, "SELECT COUNT(*) FROM pragma_foreign_key_check"),
            0
        );
        for (table, column, value) in [
            ("groups", "id", "a"),
            ("members", "group_id", "a"),
            ("agent_profiles", "member_id", "bot-a"),
            ("connecter_provider_profiles", "member_id", "bot-a"),
            ("message_feedback", "message_id", "m-a"),
            ("mentions", "message_id", "m-a"),
            ("message_attachments", "message_id", "m-a"),
            ("messages", "group_id", "a"),
            ("run_events", "run_id", "run-a"),
            ("task_runs", "group_id", "a"),
            ("group_invites", "group_id", "a"),
            ("group_extensions", "group_id", "a"),
            ("chat_context_summaries", "group_id", "a"),
            ("group_read_cursors", "group_id", "a"),
            ("content_campaigns", "group_id", "a"),
            ("experiences", "group_id", "a"),
            ("feature_tasks", "feature_id", "f-a"),
            ("features", "group_id", "a"),
            ("roadmap_items", "group_id", "a"),
            ("roadmap_orchestrations", "group_id", "a"),
            ("waves", "group_id", "a"),
            ("project_versions", "group_id", "a"),
            ("goal_rounds", "goal_id", "goal-a"),
            ("goals", "group_id", "a"),
        ] {
            assert_eq!(
                count(
                    &c,
                    &format!("SELECT COUNT(*) FROM {table} WHERE {column}='{value}'")
                ),
                0,
                "{table}"
            );
            assert_eq!(
                count(
                    &c,
                    &format!("SELECT COUNT(*) FROM {table} WHERE {column}='{value}b'")
                ),
                if table == "members" { 2 } else { 1 },
                "{table}"
            );
        }
        assert_eq!(
            count(&c, "SELECT COUNT(*) FROM users WHERE id='seed-user-root'"),
            1
        );
        let stored = db::get_setting_str(&c, "retired.knowledge.1.a.note-a")
            .unwrap()
            .unwrap();
        assert!(stored.starts_with("v1:") && !stored.contains("private-a"));
        assert_eq!(
            count(
                &c,
                "SELECT COUNT(*) FROM app_settings WHERE key GLOB 'retired.knowledge.*'"
            ),
            1
        );
    }
}

#[test]
fn inconsistent_links_in_either_direction_block_removal_before_any_write() {
    let (_dir, mut c) = fixture();
    for sql in [
        "UPDATE groups SET owner_member_id='owner-a' WHERE id='ab'",
        "UPDATE group_invites SET member_id='owner-a' WHERE group_id='ab'",
        "UPDATE message_feedback SET member_id='owner-a' WHERE message_id='m-ab'",
        "UPDATE mentions SET member_id='bot-ab' WHERE message_id='m-a'",
        "UPDATE messages SET sender_member_id='owner-ab' WHERE id='m-a'",
        "UPDATE messages SET parent_run_id='run-a' WHERE id='m-ab'",
        "UPDATE task_runs SET parent_run_id='run-a' WHERE id='run-ab'",
        "UPDATE task_runs SET root_message_id='m-a' WHERE id='run-ab'",
        "UPDATE task_runs SET reviewer_member_id='bot-a' WHERE id='run-ab'",
        "UPDATE task_runs SET wave_id='w-a' WHERE id='run-ab'",
        "UPDATE features SET target_roadmap_item_id='r-a' WHERE group_id='ab'",
        "UPDATE features SET assignee_member_id='bot-a' WHERE group_id='ab'",
        "UPDATE roadmap_orchestrations SET cursor_task_id='t-ab' WHERE group_id='a'",
        "UPDATE project_versions SET requester_member_id='owner-a' WHERE group_id='ab'",
        "UPDATE waves SET version_id='v-a' WHERE group_id='ab'",
        "UPDATE content_campaigns SET planner_run_id='run-ab' WHERE group_id='a'",
        "UPDATE experiences SET source_member_id='bot-ab' WHERE group_id='a'",
    ] {
        let tx = c.transaction().unwrap();
        assert_eq!(tx.execute(sql, []).unwrap(), 1);
        let before = tx.total_changes();
        assert!(check(&tx, "a").is_err(), "{sql}");
        assert_eq!(tx.total_changes(), before);
        tx.rollback().unwrap();
    }
}

#[test]
fn knowledge_collision_and_ignored_deletes_roll_back_all_rows() {
    for fault in [
        "INSERT INTO app_settings VALUES('retired.knowledge.1.a.note-a','original')",
        "CREATE TRIGGER ignore_archive BEFORE INSERT ON app_settings WHEN NEW.key GLOB 'retired.knowledge.*' BEGIN SELECT RAISE(IGNORE); END",
        "CREATE TRIGGER replace_archive AFTER INSERT ON app_settings WHEN NEW.key GLOB 'retired.knowledge.*'
         BEGIN UPDATE app_settings SET value='bad' WHERE key=NEW.key; END",
        "CREATE TRIGGER erase_archive AFTER DELETE ON groups BEGIN DELETE FROM app_settings WHERE key GLOB 'retired.knowledge.*'; END",
        "CREATE TRIGGER ignore_events BEFORE DELETE ON run_events BEGIN SELECT RAISE(IGNORE); END",
        "CREATE TRIGGER ignore_group BEFORE DELETE ON groups BEGIN SELECT RAISE(IGNORE); END",
        "CREATE TRIGGER fail_group BEFORE DELETE ON groups BEGIN SELECT RAISE(ABORT,'failed'); END"
    ] {
        let (_dir, mut c) = fixture();
        c.execute_batch(fault).unwrap();
        assert!(remove(&mut c).is_err(), "{fault}");
        let prior = db::get_setting_str(&c, "retired.knowledge.1.a.note-a").unwrap();
        assert_eq!(prior.as_deref(), fault.starts_with("INSERT").then_some("original"));
        assert_eq!(count(&c, "SELECT COUNT(*) FROM experiences WHERE group_id='a'"), 1);
        assert_eq!(count(&c, "SELECT COUNT(*) FROM groups WHERE id='a'"), 1);
        assert_eq!(count(&c, "SELECT COUNT(*) FROM run_events WHERE run_id='run-a'"), 1);
        assert_eq!(count(&c, "SELECT COUNT(*) FROM members WHERE group_id='a'"), 2);
    }
}

#[test]
fn full_retention_includes_every_entry_beyond_the_search_limit() {
    let (_dir, mut c) = fixture();
    c.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
           VALUES('项目.1','Twin','shared','old',1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
           VALUES('old','项目.1','agent','Former','','',1);
         WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n<55)
         INSERT INTO experiences(id,group_id,source_member_id,title,content,tags,created_at,updated_at)
           SELECT 'old-'||n,'项目.1','old','历史','正文'||n,'a,b',1,2 FROM seq;"
    ).unwrap();
    let tx = c
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    check(&tx, "项目.1").unwrap();
    purge(&tx, "项目.1").unwrap();
    tx.commit().unwrap();
    assert_eq!(count(&c,"SELECT COUNT(*) FROM app_settings WHERE key GLOB 'retired.knowledge.8.项目.1.old-*' AND value LIKE 'v1:%'"),55);
}
