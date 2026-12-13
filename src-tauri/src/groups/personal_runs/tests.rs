use super::owned;
use crate::{
    db,
    groups::{admin, completion, dispatch},
};
use rusqlite::{params, Connection};
use tempfile::NamedTempFile;

fn fixture() -> (NamedTempFile, Connection) {
    let file = NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch(
        "INSERT INTO users(id,username,password_hash,is_admin,created_at) VALUES
           ('u','alice','!',0,1),('v','bob','!',0,1),('manager','manager','!',1,1);
         INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,group_kind,created_at) VALUES
           ('g','Project','.','o','a','project',1),('h','Chat','','other','bot','chat',1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
           ('o','g','user','Owner','','',1,'manager'),
           ('m','g','user','User','','',1,'u'),('n','g','user','User','','',1,'v'),
           ('a','g','agent','Admin','','',1,NULL),('b','g','agent','Worker','','',1,NULL),
           ('other','h','user','Owner','','',1,'v'),('nick','h','user','User','','',1,'u'),
           ('bot','h','chatbot','Bot','','',1,NULL);",
    ).unwrap();
    (file, c)
}

fn post(c: &mut Connection, sender: &str, user: &str) -> String {
    let (group, agent) = if sender == "nick" {
        ("h", "bot")
    } else {
        ("g", "a")
    };
    dispatch::send(c, group, sender, "work".into(), &[agent.into()], Some(user))
        .unwrap()
        .result
        .run_ids
        .pop()
        .unwrap()
}

#[test]
fn signed_in_actor_owns_relay_and_only_with_a_seat_at_dispatch() {
    let (file, mut c) = fixture();
    let direct = post(&mut c, "m", "u");
    let relay = post(&mut c, "m", "manager");
    let peer = post(&mut c, "n", "v");
    let unseated = post(&mut c, "nick", "manager");
    c.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
               VALUES ('joined','h','user','User','','',1,'manager')",[]).unwrap();
    drop(c);
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    assert_eq!(owned(&c, "u").unwrap(), [direct]);
    assert_eq!(owned(&c, "v").unwrap(), [peer]);
    assert_eq!(owned(&c, "manager").unwrap(), [relay]);
    assert!(!owned(&c, "manager").unwrap().contains(&unseated));
}

#[test]
fn current_membership_is_required_and_rejoining_never_recovers_the_old_seat() {
    let (_file, mut c) = fixture();
    let project = post(&mut c, "m", "u");
    let chat = post(&mut c, "nick", "u");
    assert_eq!(owned(&c, "u").unwrap().len(), 2);
    for status in ["disabled", "deleted"] {
        c.execute(
            "INSERT INTO app_settings(key,value) VALUES('web_account_status:u',?1)",
            [status],
        )
        .unwrap();
        assert!(owned(&c, "u").unwrap().is_empty());
        c.execute(
            "DELETE FROM app_settings WHERE key='web_account_status:u'",
            [],
        )
        .unwrap();
    }
    let tx = c.transaction().unwrap();
    admin::deactivate(&tx, "g", "m").unwrap();
    tx.commit().unwrap();
    assert_eq!(owned(&c, "u").unwrap(), std::slice::from_ref(&chat));
    c.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
               VALUES ('rejoined','g','user','User','','',2,'u')",[]).unwrap();
    let fresh = post(&mut c, "rejoined", "u");
    let mine = owned(&c, "u").unwrap();
    assert!(!mine.contains(&project));
    assert!(mine.contains(&fresh));
    db::hard_delete_member(&c, "h", "nick").unwrap();
    assert_eq!(owned(&c, "u").unwrap(), [fresh]);
    c.execute("UPDATE members SET roster_hidden=1 WHERE id='rejoined'", [])
        .unwrap();
    assert!(owned(&c, "u").unwrap().is_empty());
}

fn finish(c: &mut Connection, id: &str, text: &str) {
    let out = db::id();
    c.execute(
        "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
               SELECT ?1,group_id,agent_member_id,id,?2,'streaming',1 FROM task_runs WHERE id=?3",
        params![out, text, id],
    )
    .unwrap();
    c.execute(
        "UPDATE task_runs SET status='running',output_message_id=?1 WHERE id=?2",
        params![out, id],
    )
    .unwrap();
    assert!(completion::finish(c, id).unwrap().is_some());
}

#[test]
fn follows_verified_retry_and_delegation_edges_once_in_stable_order() {
    let (_file, mut c) = fixture();
    let initial = post(&mut c, "m", "u");
    let (retry, _) = db::retry_run(&c, &initial).unwrap().unwrap();
    finish(&mut c, &retry, "done\n!delegate @Worker");
    let child: String = c
        .query_row(
            "SELECT id FROM task_runs WHERE parent_run_id=?1",
            [&retry],
            |r| r.get(0),
        )
        .unwrap();
    let (second, _) = db::retry_run(&c, &child).unwrap().unwrap();
    finish(&mut c, &second, "finished");
    let summary: String = c
        .query_row(
            "SELECT run_id FROM run_events WHERE kind='delegation_summary'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let direct_chat = post(&mut c, "nick", "u");
    let (again, _) = db::retry_run(&c, &direct_chat).unwrap().unwrap();
    let peer = post(&mut c, "n", "v");
    c.execute("UPDATE task_runs SET created_at=42", []).unwrap();
    c.execute("UPDATE task_runs SET created_at=43 WHERE id=?1", [&initial])
        .unwrap();
    let mut expected = vec![
        retry.clone(),
        child.clone(),
        second,
        summary,
        direct_chat,
        again,
    ];
    expected.sort_unstable_by(|a, b| b.cmp(a));
    expected.insert(0, initial);
    assert_eq!(owned(&c, "u").unwrap(), expected);
    assert_eq!(owned(&c, "v").unwrap(), std::slice::from_ref(&peer));
    c.execute(
        "UPDATE run_events SET payload=json_object('runId',?1) WHERE kind='retry_of' AND run_id=?2",
        params![peer, retry],
    )
    .unwrap();
    let mine = owned(&c, "u").unwrap();
    assert!(!mine.contains(&retry) && !mine.contains(&child));
    assert_eq!(owned(&c, "v").unwrap(), [peer]);
}

#[test]
fn legacy_requires_matching_web_grant_and_never_guesses_from_message_sender() {
    let (_file, mut c) = fixture();
    let old = post(&mut c, "nick", "u");
    let relay = post(&mut c, "nick", "manager");
    c.execute("DELETE FROM run_events WHERE kind='personal_dispatch'", [])
        .unwrap();
    let grants: i64 = c
        .query_row(
            "SELECT count(*) FROM run_events WHERE run_id=?1 AND kind='collab_grant'",
            [&old],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(grants, 1);
    assert_eq!(owned(&c, "u").unwrap(), [old]);
    assert!(!owned(&c, "u").unwrap().contains(&relay));
    c.execute("UPDATE run_events SET payload=json_set(payload,'$.web',json('false')) WHERE kind='collab_grant'",[]).unwrap();
    assert!(owned(&c, "u").unwrap().is_empty());
    c.execute(
        "UPDATE run_events SET payload='invalid' WHERE kind='collab_grant'",
        [],
    )
    .unwrap();
    assert!(owned(&c, "u").unwrap().is_empty());
}

#[test]
fn ambiguous_seat_and_desktop_cannot_be_reclaimed_by_later_web_logins() {
    let (_file, mut c) = fixture();
    c.execute_batch(
        "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
         VALUES('zz','h','user','User','','',1,'u'),('local','h','user','Root','','',1,'seed-user-root');"
    ).unwrap();
    let _ambiguous = post(&mut c, "nick", "u");
    c.execute("UPDATE members SET is_active=0 WHERE id='zz'", [])
        .unwrap();
    dispatch::send(
        &mut c,
        "h",
        "local",
        "desktop".into(),
        &["bot".into()],
        None,
    )
    .unwrap();
    assert!(owned(&c, "seed-user-root").unwrap().is_empty());
    assert!(owned(&c, "u").unwrap().is_empty());
    let mut many = dispatch::send(
        &mut c,
        "g",
        "m",
        "web".into(),
        &["a".into(), "b".into()],
        Some("u"),
    )
    .unwrap()
    .result
    .run_ids;
    assert_eq!(many.len(), 2);
    c.execute("UPDATE task_runs SET created_at=1", []).unwrap();
    many.sort_unstable_by(|a, b| b.cmp(a));
    assert_eq!(owned(&c, "u").unwrap(), many);
}

#[test]
fn corrupt_legacy_data_never_breaks_other_dispatches_or_grants_another_account() {
    let (_file, mut c) = fixture();
    let old = post(&mut c, "nick", "u");
    c.execute("DELETE FROM run_events WHERE kind='personal_dispatch'", [])
        .unwrap();
    c.execute("UPDATE messages SET content=x'ff' WHERE id=(SELECT root_message_id FROM task_runs WHERE id=?1)",[old]).unwrap();
    let clean = post(&mut c, "m", "u");
    let bad = post(&mut c, "nick", "u");
    c.execute("UPDATE run_events SET payload='{\"user\":\"other\",'||substr(payload,2) WHERE kind='personal_dispatch' AND run_id=?1",[&bad]).unwrap();
    assert_eq!(owned(&c, "u").unwrap(), [clean]);
    assert!(owned(&c, "v").unwrap().is_empty());
}

#[test]
fn review_and_delegation_require_the_exact_verified_parent_output_in_the_same_group() {
    let (_file, mut c) = fixture();
    let root = post(&mut c, "m", "u");
    finish(&mut c, &root, "done\n!delegate @Worker");
    let child: String = c
        .query_row(
            "SELECT id FROM task_runs WHERE parent_run_id=?1",
            [&root],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(owned(&c, "u").unwrap().len(), 2);
    c.execute(
        "UPDATE task_runs SET group_id='h',agent_member_id='bot' WHERE id=?1",
        [&child],
    )
    .unwrap();
    assert_eq!(owned(&c, "u").unwrap(), std::slice::from_ref(&root));
    c.execute(
        "UPDATE task_runs SET group_id='g',agent_member_id='b' WHERE id=?1",
        [&child],
    )
    .unwrap();
    c.execute("UPDATE run_events SET payload='{}',kind='review_request' WHERE run_id=?1 AND kind='delegated'",[child]).unwrap();
    assert_eq!(owned(&c, "u").unwrap().len(), 2);
    c.execute(
        "UPDATE task_runs SET output_message_id=NULL WHERE id=?1",
        [&root],
    )
    .unwrap();
    assert_eq!(owned(&c, "u").unwrap(), [root]);
}

#[test]
fn failed_receipt_rolls_back_message_and_all_mentioned_runs() {
    let (_file, mut c) = fixture();
    c.execute_batch(
        "CREATE TRIGGER reject_second BEFORE INSERT ON run_events
         WHEN NEW.kind='personal_dispatch' AND EXISTS(SELECT 1 FROM run_events WHERE kind=NEW.kind)
         BEGIN SELECT RAISE(ABORT,'test'); END;",
    )
    .unwrap();
    assert!(dispatch::send(
        &mut c,
        "g",
        "m",
        "two".into(),
        &["a".into(), "b".into()],
        Some("u")
    )
    .is_err());
    for table in ["messages", "task_runs"] {
        let count: i64 = c
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE group_id='g'"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }
}
