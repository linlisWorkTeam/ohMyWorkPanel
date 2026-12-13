use super::*;
use serde_json::json;

fn layout() -> Room {
    serde_json::from_value(json!({
        "revision":"","theme":"garden","layout":"rows",
        "actors":[{"memberId":"a","tone":"mint","accessory":"visor"}]
    }))
    .unwrap()
}

#[test]
fn scene_local_creator_protects_shared_workspaces_and_restores_after_restart() {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
        VALUES('g','same','shared','u',1,'project'),('x','same','shared','v',1,'chat');
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
        VALUES ('u','g','user','Owner','','',1,'seed-user-root'),('v','x','user','Other','','',1,NULL),
        ('a','g','agent','Local','','',1,NULL),('b','g','chatbot','Bot','','',1,NULL),
        ('f','x','agent','Foreign','','',1,NULL);").unwrap();
    let apply = |id: &str, room: Room| {
        let tx = c.unchecked_transaction().unwrap();
        let value = save(&tx, id, None, room)?;
        tx.commit().unwrap();
        Ok(value)
    };
    db::set_setting_str(&c, "desktop_setup_step", "environment").unwrap();
    assert_eq!(apply("g", layout()), Err(Error::Denied));
    db::set_setting_str(&c, "desktop_setup_step", "ready").unwrap();
    db::set_setting_str(&c, "desktop_guide_access", "project").unwrap();
    assert_eq!(apply(guide::GROUP, layout()), Err(Error::Denied));
    assert_eq!(apply("x", layout()), Err(Error::Denied));
    for id in ["f", "u", "a", "missing"] {
        let mut room = layout();
        room.actors.push(Actor {
            member_id: id.into(),
            tone: Tone::Amber,
            accessory: Accessory::Crown,
        });
        assert_eq!(apply("g", room), Err(Error::Invalid));
    }
    let saved = apply("g", layout()).unwrap();
    assert_eq!(apply("g", layout()), Err(Error::Conflict));
    let reopened = db::open_db(file.path()).unwrap();
    assert_eq!(
        db::group_state(&reopened, "g").unwrap().scene,
        Some(saved.clone())
    );
    assert!(db::group_state(&reopened, "x").unwrap().scene.is_none());
    c.execute_batch(
        "CREATE TRIGGER ignore_scene BEFORE UPDATE ON app_settings
        WHEN new.key='group.scene.v1.g' BEGIN SELECT RAISE(IGNORE); END;",
    )
    .unwrap();
    assert_eq!(apply("g", saved.clone()), Err(Error::Storage));
    c.execute_batch("UPDATE members SET is_active=0 WHERE id='a'")
        .unwrap();
    assert_eq!(apply("g", saved), Err(Error::Invalid));
    assert!(db::group_state(&c, "g")
        .unwrap()
        .scene
        .unwrap()
        .actors
        .is_empty());
}
