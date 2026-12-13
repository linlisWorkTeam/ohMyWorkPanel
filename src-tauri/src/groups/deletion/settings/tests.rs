use super::*;
use crate::{db, groups::collaboration};
use rusqlite::{params, Connection};
use serde_json::json;
use sha2::{Digest, Sha256};

const GROUP: &str = "群%_*";
const SIBLING: &str = "群%_*.copy";

fn fixture() -> (tempfile::NamedTempFile, Connection) {
    let f = tempfile::NamedTempFile::new().unwrap();
    db::init_db(f.path()).unwrap();
    let c = db::open_db(f.path()).unwrap();
    for g in [GROUP, SIBLING, "other", "peer"] {
        for sql in [
            "INSERT INTO groups(id,name,owner_member_id,workspace_path,created_at) VALUES(?1,'same','u'||?1,'shared',1)",
            "INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
             VALUES('u'||?1,?1,'user','U','','',1),('a'||?1,?1,'agent','A','','',1)",
            "INSERT INTO messages(id,group_id,sender_member_id,status,content,created_at)
             VALUES('m'||?1,?1,'u'||?1,'completed','plain',1)",
            "INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at)
             VALUES('r'||?1,?1,'m'||?1,'a'||?1,0,'queued',1)",
            "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
             VALUES('v'||?1,?1,'Draft','feature','planning',1,1)",
            "INSERT INTO waves(id,group_id,version_id,idx,title,status,created_at,updated_at)
             VALUES('w'||?1,?1,'v'||?1,1,'Wave','paused',1,1)",
            "INSERT INTO goals(id,group_id,objective,status,budget_json,created_at)
             VALUES('goal'||?1,?1,'Plan','paused','{}',1)",
            "INSERT INTO experiences(id,group_id,source_member_id,title,content,created_at,updated_at)
             VALUES('k'||?1,?1,'a'||?1,'knowledge','long term',1,1)",
        ] {c.execute(sql,[g]).unwrap();}
    }
    (f, c)
}

fn seed(c: &Connection, g: &str) -> Vec<String> {
    let v = format!("v{g}");
    let mut keys = vec![
        format!("group_avatar:{g}"),
        format!("project_rules:{g}"),
        format!("group.scene.v1.{g}"),
        format!("rule_files.notice.{g}"),
        format!("queue.order.{g}"),
        format!("group.git.activity.{g}"),
        format!("version.manager.{g}"),
        format!("member.retiring.u{g}"),
        format!("worker.prompt.a{g}"),
        format!("worker.avatar.a{g}"),
        format!("worker.effort.a{g}"),
        format!("worker.tools.a{g}"),
        format!("worker.limits.a{g}"),
        format!("waiting.requests.u{g}"),
        format!("review.context.v1.r{g}"),
        format!("group.git.result.r{g}"),
        format!("knowledge.publisher.k{g}"),
        format!("version.wave.w{g}"),
        format!("version.git.bound.{}.{g}.{v}", g.len()),
        format!("version.git.preview.{}.{v}.actor", v.len()),
        format!("version.git-release.preview.{}.{v}.null", v.len()),
        format!(
            "{}{}",
            crate::groups::conversation::session::legacy_prefix(g),
            r#""member","version"].rules"#
        ),
        format!("{}current", crate::groups::admin::transfer::prefix(g)),
        format!("{}term", crate::groups::admin::transfer::prefix(g)),
        format!("cli.v3.{:x}.member.version", Sha256::digest(g.as_bytes())),
    ];
    for prefix in [
        "goal.state.",
        "goal.inflight.",
        "goal.change.offer.",
        "goal.change.revision.",
    ] {
        keys.push(format!("{prefix}goal{g}"));
    }
    for prefix in [
        "version.approved.",
        "version.readonly.",
        "version.inheritance.",
        "version.acceptance.",
        "version.clarification.",
        "version.roadmap.reviewed.",
        "version.git-release.operation.",
    ] {
        keys.push(format!("{prefix}{v}"));
    }
    for key in &keys {
        db::set_setting_str(c, key, "stored").unwrap();
    }
    for (key, value) in [
        (
            format!("goal.decision.accept{g}"),
            json!({"groupId":g,"goalId":format!("goal{g}")}),
        ),
        (
            format!("version.git-release.audit.audit{g}"),
            json!({"group":g,"versionId":v}),
        ),
        (
            format!("version.report.report{g}"),
            json!({"group":g,"result":{"versionId":v,"reportId":format!("report{g}")}}),
        ),
        (
            format!("group.git.op.op{g}"),
            json!({"id":format!("op{g}"),"grant":{"group":g,"run":format!("r{g}")}}),
        ),
    ] {
        db::set_setting_str(c, &key, &value.to_string()).unwrap();
        keys.push(key);
    }
    keys
}

#[test]
fn settings_purge_resolves_exact_ownership_even_with_shared_path_and_metacharacters() {
    let (_file, mut c) = fixture();
    let gone = seed(&c, GROUP);
    let mut keep = seed(&c, SIBLING);
    for key in [
        "goal.change.epoch",
        "web_jwt_signing_key",
        "agent_config",
        "desktop_setup_step",
        "retired.knowledge.id",
        "version.report.damaged",
        "web_account_profile:name",
    ] {
        db::set_setting_str(&c, key, GROUP).unwrap();
        keep.push(key.into());
    }
    let tx = c.transaction().unwrap();
    assert!(purge(&tx, GROUP).unwrap().is_empty());
    tx.commit().unwrap();
    for key in gone {
        assert!(
            db::get_setting_str(&c, &key).unwrap().is_none(),
            "left {key}"
        );
    }
    for key in keep {
        assert!(
            db::get_setting_str(&c, &key).unwrap().is_some(),
            "lost {key}"
        );
    }
}

#[test]
fn cross_group_grants_and_old_notifications_retire_without_replaying_a_peer_as_chat() {
    let (_file, mut c) = fixture();
    for (id, source, target) in [
        ("one", GROUP, SIBLING),
        ("two", "other", GROUP),
        ("keep", "other", "peer"),
    ] {
        let value = json!({"id":id,"grant":{"source":{"group":source},"run":format!("r{source}")},
            "target":{"group":target},"target_run":format!("r{target}"),"summary":"private"});
        db::set_setting_str(&c, &format!("a2a.context.{id}"), &value.to_string()).unwrap();
        db::set_setting_str(
            &c,
            &format!("collab.refresh.true.{}.{source}.{id}", source.len()),
            target,
        )
        .unwrap();
    }
    let req = format!("r{SIBLING}");
    db::insert_run_event(
        &c,
        &req,
        "collab_request",
        r#"{"sessionId":"one","payload":{"web":true}}"#,
    )
    .unwrap();
    let tx = c.transaction().unwrap();
    let mut peers = purge(&tx, GROUP).unwrap();
    peers.sort();
    assert_eq!(peers, ["other", SIBLING]);
    assert_eq!(tx.query_row("SELECT count(*) FROM app_settings WHERE key GLOB 'a2a.context.*' OR key GLOB 'collab.refresh.*'",[],|r|r.get::<_,i64>(0)).unwrap(),2);
    assert!(db::get_setting_str(&tx, "a2a.context.keep")
        .unwrap()
        .is_some());
    assert!(collaboration::isolated(&tx, &req).unwrap());
    assert!(collaboration::retire_invalid(&tx, &req, true).unwrap());
    assert_eq!(db::get_runs(&tx, SIBLING).unwrap()[0].status, "cancelled");
}

#[test]
fn stale_publication_provenance_does_not_outlive_the_authoritative_run() {
    let (_file, mut c) = fixture();
    let run = format!("r{GROUP}");
    let peer = format!("r{SIBLING}");
    db::set_setting_str(&c, "knowledge.publisher.old", &run).unwrap();
    db::set_setting_str(&c, "knowledge.publisher.peer", &peer).unwrap();
    db::set_setting_str(&c, "version.acceptance.vother", "foreign-report").unwrap();
    db::set_setting_str(&c, "version.report.foreign-report", "invalid").unwrap();
    db::set_setting_str(&c, &format!("version.acceptance.v{GROUP}"), "local-report").unwrap();
    db::set_setting_str(&c, "version.report.local-report", "invalid").unwrap();
    let tx = c.transaction().unwrap();
    purge(&tx, GROUP).unwrap();
    for key in ["knowledge.publisher.old", "version.report.local-report"] {
        assert!(
            db::get_setting_str(&tx, key).unwrap().is_none(),
            "left {key}"
        );
    }
    for key in ["knowledge.publisher.peer", "version.report.foreign-report"] {
        assert!(
            db::get_setting_str(&tx, key).unwrap().is_some(),
            "lost {key}"
        );
    }
}

#[test]
fn forwarded_authority_revokes_only_a_reciprocal_route_and_an_explicit_future_hop() {
    let (_file, mut c) = fixture();
    for (id, source, target, route) in [
        ("first", GROUP, "other", json!({"child":"child"})),
        ("child", "other", "peer", json!({"parent":"first"})),
        (
            "future",
            "other",
            SIBLING,
            json!({"remaining":[{"group":GROUP}]}),
        ),
        ("unlinked", "other", "peer", json!({"parent":"first"})),
    ] {
        let record = json!({"id":id,"grant":{"source":{"group":source}},"target":{"group":target},"route":route});
        db::set_setting_str(&c, &format!("a2a.context.{id}"), &record.to_string()).unwrap();
    }
    let tx = c.transaction().unwrap();
    assert_eq!(purge(&tx, GROUP).unwrap(), ["other", "peer", SIBLING]);
    assert!(db::get_setting_str(&tx, "a2a.context.unlinked")
        .unwrap()
        .is_some());
    assert_eq!(
        tx.query_row(
            "SELECT count(*) FROM app_settings WHERE key GLOB 'a2a.context.*'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}

#[test]
fn mismatched_version_journal_is_not_deleted_on_the_strength_of_a_group_name() {
    let (_file, mut c) = fixture();
    let audit = json!({"group": GROUP, "versionId":format!("v{SIBLING}")});
    db::set_setting_str(
        &c,
        "version.git-release.audit.inconsistent",
        &audit.to_string(),
    )
    .unwrap();
    let tx = c.transaction().unwrap();
    assert!(purge(&tx, GROUP).is_err());
    assert!(
        db::get_setting_str(&tx, "version.git-release.audit.inconsistent")
            .unwrap()
            .is_some()
    );
}

#[test]
fn damaged_ledger_requires_a_trusted_session_binding_not_an_ordinary_message() {
    let (_file, mut c) = fixture();
    db::set_setting_str(&c, "a2a.context.stale", "damaged journal").unwrap();
    db::set_setting_str(&c, "a2a.context.private", "damaged peer journal").unwrap();
    db::insert_run_event(&c, &format!("r{GROUP}"), "collab_sent", "stale").unwrap();
    db::insert_run_event(&c, "rother", "collab_request", r#"{"sessionId":"stale"}"#).unwrap();
    db::insert_run_event(&c, &format!("r{GROUP}"), "collab_request", "not-json").unwrap();
    db::insert_run_event(&c, &format!("r{GROUP}"), "output", "private").unwrap();
    let tx = c.transaction().unwrap();
    assert_eq!(purge(&tx, GROUP).unwrap(), ["other"]);
    assert!(db::get_setting_str(&tx, "a2a.context.stale")
        .unwrap()
        .is_none());
    assert!(db::get_setting_str(&tx, "a2a.context.private")
        .unwrap()
        .is_some());
}

#[test]
fn silently_ignored_setting_removal_rolls_back_the_project_cleanup() {
    let (_file, mut c) = fixture();
    let keys = seed(&c, GROUP);
    c.execute("CREATE TRIGGER keep_owner BEFORE DELETE ON app_settings WHEN OLD.key GLOB 'version.approved.*' BEGIN SELECT RAISE(IGNORE); END;",params![]).unwrap();
    let tx = c.transaction().unwrap();
    assert!(purge(&tx, GROUP).is_err());
    tx.rollback().unwrap();
    for key in keys {
        assert!(db::get_setting_str(&c, &key).unwrap().is_some());
    }
}
