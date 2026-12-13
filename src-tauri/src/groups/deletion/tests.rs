use super::*;

#[test]
fn deletion_requires_a_fresh_explicit_confirmation_even_for_idle_archived_projects() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("db.sqlite3");
    db::init_db(&path).unwrap();
    let mut c = db::open_db(&path).unwrap();
    c.execute_batch(
        "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind,archived)
        VALUES ('g','One','.','owner',1,'project',1),('h','One','.','peer',2,'project',1),
               ('chat','Chat','','human',3,'chat',0);",
    )
    .unwrap();
    for id in [guide::GROUP, "chat", "missing"] {
        assert!(matches!(preview(&mut c, None, id), Err(Error::Denied)));
    }
    let p = preview(&mut c, None, "g").unwrap();
    assert!(p.archived);
    let stamp = p.confirmation.unwrap();
    let expired = {
        let tx = c.transaction().unwrap();
        lifecycle::sign(inspect(&tx, None, "g").unwrap().digest, 1).unwrap()
    };
    for (id, name, token) in [
        ("g", "One", ""),
        ("g", "One", &expired),
        ("h", "One", &stamp),
        ("g", "one", &stamp),
    ] {
        assert!(matches!(
            apply(&mut c, None, id, name, token),
            Err(Error::Changed)
        ));
    }
    c.execute("UPDATE groups SET name='Two' WHERE id='g'", [])
        .unwrap();
    assert!(matches!(
        apply(&mut c, None, "g", "Two", &stamp),
        Err(Error::Changed)
    ));
    let stamp = preview(&mut c, None, "g").unwrap().confirmation.unwrap();
    let deleted = apply(&mut c, None, "g", "Two", &stamp).unwrap();
    assert_eq!(deleted.id, "g");
    assert!(db::get_group(&c, "g").is_err());
    assert_eq!(db::get_group(&c, "h").unwrap().name, "One");
}
