use super::*;

fn fixture() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("panel.sqlite3");
    crate::db::init_db(&path).unwrap();
    let conn = crate::db::open_db(&path).unwrap();
    conn.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES('g','G','.','u',1),('other','Other','.','v',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES('u','g','user','User','','',1),('v','other','user','Other','','',1);
        INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES('m','g','u','delivery','completed',1),('second','g','u','second','completed',1),('foreign','other','v','foreign','completed',1);").unwrap();
    directory
}

#[test]
fn roundtrip_is_bound_to_message_and_preserves_streaming_updates() {
    let directory = fixture();
    let path = directory.path().join("panel.sqlite3");
    let item = publish(
        &path,
        "seed-user-root",
        "g",
        "m",
        "完整项目.zip",
        b"archive bytes",
    )
    .unwrap();
    let got = download(&path, "g", "m", &item.id).unwrap();
    assert_eq!(got.bytes, b"archive bytes");
    assert_eq!(got.attachment, item);
    assert_eq!(item.sha256, digest(b"archive bytes"));
    let conn = crate::db::open_db(&path).unwrap();
    let content = message_content(&conn, "g", "m").unwrap();
    let updated = crate::message_content::apply_channel_delta(&content, "final", " revised", false);
    assert_eq!(
        crate::message_content::parse_content_doc(&updated)
            .unwrap()
            .attachments,
        vec![item.clone()]
    );
    let listed = crate::message_content::project_content_for_list(&updated);
    assert_eq!(
        crate::message_content::parse_content_doc(&listed.content)
            .unwrap()
            .attachments,
        vec![item.clone()]
    );
    assert!(download(&path, "g", "second", &item.id).is_err());
    // Even a forged reference in another message cannot change the server binding.
    conn.execute(
        "UPDATE messages SET content=?1 WHERE id IN ('second','foreign')",
        [content],
    )
    .unwrap();
    assert!(download(&path, "g", "second", &item.id).is_err());
    assert!(download(&path, "other", "foreign", &item.id).is_err());
}

#[test]
fn rejects_unsafe_names_non_admin_publish_and_corrupt_payload() {
    let directory = fixture();
    let path = directory.path().join("panel.sqlite3");
    for name in [
        "../file.zip",
        "folder/file.zip",
        "folder\\file.zip",
        "bad\r\nname",
        "",
    ] {
        assert!(publish(&path, "seed-user-root", "g", "m", name, b"x").is_err());
    }
    assert!(publish(&path, "unknown", "g", "m", "x.zip", b"x").is_err());
    assert!(download(&path, "g", "m", "../../outside").is_err());
    let item = publish(&path, "seed-user-root", "g", "m", "x.zip", b"original").unwrap();
    fs::write(
        storage(&path, false)
            .unwrap()
            .join(format!("{}.payload", item.id)),
        b"modified",
    )
    .unwrap();
    assert!(download(&path, "g", "m", &item.id).is_err());
}

#[cfg(unix)]
#[test]
fn rejects_payload_symlink_hardlink_and_storage_symlink() {
    use std::os::unix::fs::symlink;
    let directory = fixture();
    let path = directory.path().join("panel.sqlite3");
    let item = publish(&path, "seed-user-root", "g", "m", "x.zip", b"outside bytes").unwrap();
    let payload = storage(&path, false)
        .unwrap()
        .join(format!("{}.payload", item.id));
    let outside = directory.path().join("outside");
    fs::write(&outside, b"outside bytes").unwrap();
    fs::remove_file(&payload).unwrap();
    symlink(&outside, &payload).unwrap();
    assert!(download(&path, "g", "m", &item.id).is_err());
    fs::remove_file(&payload).unwrap();
    fs::hard_link(&outside, &payload).unwrap();
    assert!(download(&path, "g", "m", &item.id).is_err());
    let other = fixture();
    let other_path = other.path().join("panel.sqlite3");
    symlink(directory.path(), other.path().join("message-deliveries")).unwrap();
    assert!(publish(&other_path, "seed-user-root", "g", "m", "x.zip", b"x").is_err());
}
