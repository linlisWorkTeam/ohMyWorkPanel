use super::*;

fn fixture() -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().unwrap();
    crate::db::init_db(file.path()).unwrap();
    let conn = crate::db::open_db(file.path()).unwrap();
    conn.execute_batch(
        "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('reader','reader','x',1,0);
         INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES('g','G','.','human',1),('other','Other','.','outsider',1);
         INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
         VALUES('human','g','user','Reader','','',1,'reader'),('agent','g','agent','Worker','','',1,NULL),('outsider','other','user','Other','','',1,NULL);
         INSERT INTO agent_profiles(member_id,adapter,updated_at,api_key) VALUES('agent','mock',1,'fixture-secret-never-project');
         INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at,parent_run_id)
         VALUES('request','g','human','task','completed',1,NULL),
               ('answer','g','agent','{\"v\":1,\"parts\":[{\"channel\":\"thinking\",\"text\":\"private-channel\"},{\"channel\":\"artifact\",\"text\":\"raw-tool-output\"},{\"channel\":\"final\",\"text\":\"candidate ready\"}]}','completed',2,'r2'),
               ('notice','other','outsider','bridge notice only','completed',1,NULL);
         INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,status,output_message_id,created_at,started_at,completed_at,review_status)
         VALUES('r1','g','request','agent','failed',NULL,2,2,3,'rejected'),
               ('r2','g','request','agent','completed','answer',2,2,3,'pending');
         INSERT INTO message_feedback(message_id,member_id,vote,created_at) VALUES('answer','human','down',4);",
    ).unwrap();
    file
}

#[test]
fn projects_real_runs_and_feedback_without_private_channels_or_credentials() {
    let file = fixture();
    let result = observe(file.path(), "reader", "g", ObservationQuery::default()).unwrap();
    assert!(result.read_only);
    assert_eq!(result.native_run_count, 2);
    assert_eq!(result.unlinked_message_count, 1);
    assert_eq!(result.runs[0].id, "r2");
    assert_eq!(result.runs[0].final_text, "candidate ready");
    assert_eq!(result.runs[0].feedback_down, 1);
    assert_eq!(result.runs[0].review_status.as_deref(), Some("pending"));
    let json = serde_json::to_string(&result).unwrap();
    for excluded in [
        "fixture-secret",
        "private-channel",
        "raw-tool-output",
        "apiKey",
    ] {
        assert!(!json.contains(excluded));
    }
}

#[test]
fn denies_unlinked_and_inactive_users_and_does_not_invent_runs_from_notices() {
    let file = fixture();
    assert!(matches!(
        observe(file.path(), "reader", "other", ObservationQuery::default()),
        Err(ObservationError::Forbidden)
    ));
    let empty = observe(
        file.path(),
        "seed-user-root",
        "other",
        ObservationQuery::default(),
    )
    .unwrap();
    assert_eq!(empty.native_run_count, 0);
    assert_eq!(empty.unlinked_message_count, 1);
    assert!(empty.runs.is_empty());
    let conn = crate::db::open_db(file.path()).unwrap();
    conn.execute("UPDATE members SET is_active=0 WHERE id='human'", [])
        .unwrap();
    assert!(matches!(
        observe(file.path(), "reader", "g", ObservationQuery::default()),
        Err(ObservationError::Forbidden)
    ));
}

#[test]
fn pagination_handles_timestamp_ties_and_rejects_incomplete_cursor() {
    let file = fixture();
    let first = observe(
        file.path(),
        "reader",
        "g",
        ObservationQuery {
            limit: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(first.has_more);
    let second = observe(
        file.path(),
        "reader",
        "g",
        ObservationQuery {
            limit: Some(1),
            before_created_at: Some(first.runs[0].created_at),
            before_id: Some(first.runs[0].id.clone()),
        },
    )
    .unwrap();
    assert_eq!(second.runs[0].id, "r1");
    assert!(!second.has_more);
    assert!(matches!(
        observe(
            file.path(),
            "reader",
            "g",
            ObservationQuery {
                before_id: Some("r2".into()),
                ..Default::default()
            }
        ),
        Err(ObservationError::InvalidCursor)
    ));
}

#[test]
fn does_not_read_cross_group_output_or_write_missing_database() {
    let file = fixture();
    assert!(matches!(
        observe(
            file.path(),
            "seed-user-root",
            "missing",
            ObservationQuery::default()
        ),
        Err(ObservationError::NotFound)
    ));
    let conn = crate::db::open_db(file.path()).unwrap();
    conn.execute(
        "UPDATE task_runs SET output_message_id='notice' WHERE id='r2'",
        [],
    )
    .unwrap();
    let result = observe(file.path(), "reader", "g", ObservationQuery::default()).unwrap();
    assert!(result.runs[0].output_message_id.is_none());
    assert!(result.runs[0].final_text.is_empty());
    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing.sqlite3");
    assert!(matches!(
        observe(&missing, "reader", "g", ObservationQuery::default()),
        Err(ObservationError::Database(_))
    ));
    assert!(!missing.exists());
}

#[test]
fn large_structured_content_is_omitted_without_leaking_channels() {
    let file = fixture();
    let conn = crate::db::open_db(file.path()).unwrap();
    let content =
        serde_json::json!({"v":1,"parts":[{"channel":"thinking","text":"x".repeat(1048577)}]})
            .to_string();
    conn.execute(
        "UPDATE messages SET content=?1 WHERE id='answer'",
        [content],
    )
    .unwrap();
    let result = observe(file.path(), "reader", "g", ObservationQuery::default()).unwrap();
    assert!(result.runs[0].content_omitted);
    assert!(result.runs[0].final_text.is_empty());
    assert_eq!(result.runs[0].review_status.as_deref(), Some("pending"));
}
