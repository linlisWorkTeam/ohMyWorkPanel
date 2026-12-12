use super::*;

fn fixture() -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let conn = db::open_db(file.path()).unwrap();
    conn.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES('g','G','.','u',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES('u','g','user','User','','',1),('a','g','agent','Agent','','',1);
        INSERT INTO agent_profiles(member_id,adapter,updated_at) VALUES('a','mock',1);").unwrap();
    file
}

#[test]
fn creates_claimed_run_without_exposing_queued_work() {
    let file = fixture();
    let run = prepare(file.path(), "g", "a", "test prompt").unwrap();
    let conn = db::open_db(file.path()).unwrap();
    let (status, output): (String, Option<String>) = conn
        .query_row(
            "SELECT status,output_message_id FROM task_runs WHERE id=?1",
            [&run],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(status, "running");
    assert!(output.is_some());
    assert!(prepare(file.path(), "g", "a", "second").is_err());
    let origin: String = conn
        .query_row(
            "SELECT payload FROM run_events WHERE run_id=?1 AND kind='dispatch_origin'",
            [&run],
            |r| r.get(0),
        )
        .unwrap();
    assert!(origin.contains("local-admin-cli"));
}

#[test]
fn rejects_other_members_and_leaves_existing_queue_untouched() {
    let file = fixture();
    assert!(prepare(file.path(), "g", "u", "not an agent").is_err());
    assert!(prepare(file.path(), "other", "a", "wrong group").is_err());
    let conn = db::open_db(file.path()).unwrap();
    conn.execute("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('m','g','u','queued request','completed',1)",[]).unwrap();
    let queued = db::create_task_run(&conn, "g", "m", "a", None, 0).unwrap();
    assert!(prepare(file.path(), "g", "a", "local request").is_err());
    scheduler::schedule_group(state(file.path().to_path_buf()), "g".into());
    let status: String = conn
        .query_row("SELECT status FROM task_runs WHERE id=?1", [queued], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(status, "queued");
}
