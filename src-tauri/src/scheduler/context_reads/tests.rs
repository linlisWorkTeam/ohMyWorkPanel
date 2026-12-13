use super::*;
use crate::groups::dispatch;
use crate::scheduler::try_claim_next;

fn fixture() -> (tempfile::TempDir, Connection, TaskRun) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("read.db");
    db::init_db(&path).unwrap();
    let mut c = db::open_db(&path).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at,group_kind) VALUES('g','Group','shared','u','a',1,'project');
 INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,auth_user_id) VALUES
 ('u','g','user','Owner','c','',1,1,'seed-user-root'),
 ('a','g','agent','Admin','c','',1,2,NULL),
 ('b','g','agent','Worker','c','',1,3,NULL);
 INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES ('a','mock','ready',1),('b','mock','ready',1);").unwrap();
    let runs = dispatch::send(
        &mut c,
        "g",
        "u",
        "请核对先前约定".into(),
        &["b".into()],
        Some("seed-user-root"),
    )
    .unwrap()
    .result
    .run_ids;
    let (id, _) = try_claim_next(&mut c, "g", &mut false, Some(true))
        .unwrap()
        .unwrap();
    assert_eq!(runs.as_slice(), std::slice::from_ref(&id));
    // The mock claims the task offline. Exercise real CLI lookup policy
    // only while consuming the synthetic model output below.
    c.execute("UPDATE agent_profiles SET adapter='codex'", [])
        .unwrap();
    let r = c
        .query_row(
            &format!("{} WHERE id=?1", db::RUN_SELECT),
            [id],
            db::run_from_row,
        )
        .unwrap();
    (folder, c, r)
}

fn respond(c: &Connection, r: &TaskRun, content: &str) {
    assert_eq!(
        c.execute(
            "UPDATE messages SET content=?1 WHERE id=?2 AND parent_run_id=?3",
            params![content, r.output_message_id, r.id]
        )
        .unwrap(),
        1
    );
}

const FIRST: &str = r#"!context-read {"kind":"knowledge","query":"独立验收"}"#;

#[test]
fn canonical_repeat_and_fourth_read_cannot_bill_another_turn() {
    let (_folder, mut c, r) = fixture();
    let mut window = Window::default();
    assert!(lookup::eligible(&c, &r, true).unwrap());
    respond(&c, &r, FIRST);
    assert!(window.consume(&mut c, &r, true, true).unwrap());
    assert!(read_before(&c, &r).unwrap());
    assert_eq!(output(&c, &r).unwrap().unwrap(), "");
    respond(
        &c,
        &r,
        r#"!context-read {"query":"独立验收","kind":"knowledge","limit":5,"offset":0}"#,
    );
    assert_eq!(window.consume(&mut c, &r, true, true).unwrap_err(), LIMIT);
    for offset in 1..=3 {
        respond(
            &c,
            &r,
            &format!(r#"!context-read {{"kind":"history","query":"","offset":{offset}}}"#),
        );
        let result = window.consume(&mut c, &r, true, true);
        if offset < 3 {
            assert!(result.unwrap())
        } else {
            assert_eq!(result.unwrap_err(), LIMIT)
        }
    }
    assert_eq!(window.distinct.len(), 3);
    let mut s = c
        .prepare(
            "SELECT payload FROM run_events WHERE run_id=?1 AND kind='context_read' ORDER BY rowid",
        )
        .unwrap();
    let events = s
        .query_map([&r.id], |row| row.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 3);
    assert!(events
        .iter()
        .all(|payload| !payload.contains("独立验收") && !payload.contains("query")));
}

#[test]
fn revoked_cancelled_and_mixed_requests_cannot_continue() {
    let (_folder, mut c, r) = fixture();
    let mut w = Window::default();
    respond(&c, &r, FIRST);
    assert!(w.consume(&mut c, &r, true, false).is_err());
    respond(&c, &r, &format!("{FIRST}\n!delegate @admin change"));
    assert!(w.consume(&mut c, &r, true, true).is_err());
    respond(&c, &r, FIRST);
    c.execute("UPDATE members SET is_active=0 WHERE id='b'", [])
        .unwrap();
    assert!(w.consume(&mut c, &r, true, true).is_err());
    c.execute(
        "UPDATE task_runs SET status='cancelled' WHERE id=?1",
        [&r.id],
    )
    .unwrap();
    assert!(!w.consume(&mut c, &r, true, true).unwrap());
    assert!(!read_before(&c, &r).unwrap());
    assert!(w.pages.is_empty());
}
