use super::*;
use serde_json::{json, Value};

const HISTORY: &str = r#"!context-read {"kind":"history","query":""}"#;
const KNOWLEDGE: &str = r#"!context-read {"kind":"knowledge","query":"ci"}"#;

fn target(c: &mut Connection, text: &str, mentions: &[&str]) -> TaskRun {
    let ids = mentions.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let sent = dispatch::send_with_fixture_cli(c, "g", "guest", text.into(), &ids, USER).unwrap();
    let t = completion::run_by_id(c, &sent.result.run_ids[0]).unwrap();
    start(c, &t, "")
}
fn read(c: &Connection, t: &TaskRun, cmd: &str) -> Value {
    lookup::fetch(c, t, true, cmd).unwrap()
}

#[test]
fn strict_single_request_and_canonical_identity() {
    for text in [
        "!",
        "normal\n  !cont",
        "\t!context-read",
        "   !context-read {}",
        "~~~\n!context-read {}\n~~~",
    ] {
        assert!(lookup::fragment(text), "{text}");
    }
    for text in [
        "",
        "text !context-read {",
        "a\ncontext-read",
        "!knowledge {}",
        "> !context-read {}",
    ] {
        assert!(!lookup::fragment(text), "{text}");
    }
    assert!(!lookup::control("!con"));
    assert!(lookup::control("explanation\n !context-read {"));
    assert_eq!(
        lookup::fingerprint(KNOWLEDGE).unwrap(),
        lookup::fingerprint(
            r#"!context-read {"limit":5,"offset":0,"query":" CI ","kind":"knowledge"}"#
        )
        .unwrap()
    );
    for bad in [
        r#"!context-read ["history","",0,5]"#,
        r#"!context-read {"kind":"history","query":"","groupId":"other"}"#,
        r#"!context-read {"kind":"history","query":"","offset":-1}"#,
        r#"!context-read {"kind":"history","query":"","limit":0}"#,
        r#"!context-read {"kind":"history","query":"","limit":11}"#,
        r#"!context-read {"kind":"history","query":"","limit":1,"limit":1}"#,
        r#"!context-read {"kind":"history","query":"","offset":1.5}"#,
        r#"!context-read {"kind":"knowledge","query":" "}"#,
        r#"!context-read {"kind":"files","query":"*"}"#,
        r#"!context-read {"kind":"history"}"#,
        &format!("  {KNOWLEDGE}"),
        &format!("{KNOWLEDGE}\n!delegate @Other"),
        &format!("~~~\n{KNOWLEDGE}\n~~~"),
    ] {
        assert!(lookup::fingerprint(bad).is_err(), "{bad}");
    }
}

#[test]
fn active_member_only_and_every_fetch_rechecks_identity_scope_and_version() {
    let (_d, mut c) = setup();
    let normal = target(&mut c, "请核实", &["r"]);
    assert!(lookup::eligible(&c, &normal, true).unwrap());
    assert!(!lookup::eligible(&c, &normal, false).unwrap());
    assert_eq!(
        read(&c, &normal, HISTORY),
        json!({"kind":"history","items":[],"more":false})
    );
    for (deny, restore) in [
        (
            "UPDATE members SET is_active=0 WHERE id='guest'",
            "UPDATE members SET is_active=1 WHERE id='guest'",
        ),
        (
            "UPDATE members SET auth_user_id='seed-user-root' WHERE id='guest'",
            "UPDATE members SET auth_user_id='guest-user' WHERE id='guest'",
        ),
        (
            "UPDATE members SET roster_hidden=1 WHERE id='r'",
            "UPDATE members SET roster_hidden=0 WHERE id='r'",
        ),
        (
            "UPDATE agent_profiles SET system_locked=1 WHERE member_id='r'",
            "UPDATE agent_profiles SET system_locked=0 WHERE member_id='r'",
        ),
        (
            "UPDATE groups SET archived=1 WHERE id='g'",
            "UPDATE groups SET archived=0 WHERE id='g'",
        ),
        (
            "UPDATE messages SET content='改了' WHERE sender_member_id='guest'",
            "UPDATE messages SET content='请核实' WHERE sender_member_id='guest'",
        ),
        (
            "UPDATE project_versions SET status='released', released_at=9 WHERE group_id='g'",
            "UPDATE project_versions SET status='planning', released_at=NULL WHERE group_id='g'",
        ),
    ] {
        c.execute(deny, []).unwrap();
        assert!(
            lookup::fetch(&c, &normal, true, KNOWLEDGE).is_err(),
            "{deny}"
        );
        c.execute(restore, []).unwrap();
        assert!(lookup::eligible(&c, &normal, true).unwrap(), "{restore}");
    }
    db::insert_run_event(&c, &normal.id, "handoff_received", r#"{"offerId":null}"#).unwrap();
    assert!(lookup::eligible(&c, &normal, true).unwrap());
    db::insert_run_event(
        &c,
        &normal.id,
        "handoff_received",
        r#"{"offerId":"foreign"}"#,
    )
    .unwrap();
    assert!(lookup::fetch(&c, &normal, true, HISTORY).is_err());
    let manager = target(&mut c, "请整理", &[]);
    assert!(lookup::eligible(&c, &manager, true).unwrap());
    let desktop =
        dispatch::send_with_fixture_cli(&mut c, "g", "u", "请核实".into(), &[], None).unwrap();
    let owner = start(
        &c,
        &completion::run_by_id(&c, &desktop.result.run_ids[0]).unwrap(),
        "",
    );
    assert!(lookup::eligible(&c, &owner, false).unwrap());
    assert!(!lookup::eligible(&c, &owner, true).unwrap());
}

#[test]
fn no_replays_quotes_other_workflows_or_impersonation() {
    let (_d, mut c) = setup();
    for (text, mentions) in [
        (ADD, vec![]),
        ("[引用消息 abc]\nhello", vec!["r"]),
        ("共同完成", vec!["r", "a"]),
    ] {
        let t = target(&mut c, text, &mentions);
        assert!(!lookup::eligible(&c, &t, true).unwrap());
    }
    let fake = dispatch::send_with_fixture_cli(
        &mut c,
        "g",
        "guest",
        "test".into(),
        &[],
        Some("seed-user-root"),
    )
    .unwrap();
    let r = start(
        &c,
        &completion::run_by_id(&c, &fake.result.run_ids[0]).unwrap(),
        "",
    );
    assert!(!lookup::eligible(&c, &r, true).unwrap());
    let t = target(&mut c, "正常问题", &["r"]);
    for kind in [
        "retry_of",
        "review_request",
        "delegated",
        "wave_step",
        "goal_round",
        "goal_change_grant",
        "queue_instruction",
        "collab_result",
        "review_rework",
        "knowledge_request",
    ] {
        db::insert_run_event(&c, &t.id, kind, "{}").unwrap();
        assert!(lookup::fetch(&c, &t, true, KNOWLEDGE).is_err(), "{kind}");
        c.execute(
            "DELETE FROM run_events WHERE run_id=?1 AND kind=?2",
            params![t.id, kind],
        )
        .unwrap();
    }
    assert!(lookup::eligible(&c, &t, true).unwrap());
}

#[test]
fn bounded_keyword_lookup_skips_private_same_path_and_unpublished_entries() {
    let (_d, mut c) = setup();
    for (group, agent, title, body) in [
        ("g", "u", "Owner", "ci rules"),
        ("g", "a", "Admin", "CI policy"),
        ("g", "r", "Private", "ci private"),
        ("other", "b", "Other", "ci other"),
        ("g", "a", "Sensitive", "ci password:fixture"),
    ] {
        db::insert_experience(&c, group, agent, title, body, "").unwrap();
    }
    let t = target(&mut c, "review", &["r"]);
    let hits = read(&c, &t, KNOWLEDGE);
    assert_eq!(
        hits,
        json!({"kind":"knowledge","items":[
        {"title":"Admin","content":"CI policy","tags":""},{"title":"Owner","content":"ci rules","tags":""}],"more":false})
    );
    assert_eq!(
        read(&c, &t, r#"!context-read {"kind":"knowledge","query":"%"}"#)["items"],
        json!([])
    );
    assert_eq!(
        read(&c, &t, r#"!context-read {"kind":"knowledge","query":"_"}"#)["items"],
        json!([])
    );
    let query = r#"!context-read {"kind":"knowledge","query":"owner"}"#;
    assert_eq!(read(&c, &t, query)["items"][0]["content"], "ci rules");
}

#[test]
fn publishing_binds_public_knowledge_to_approved_content_across_manager_changes() {
    let (_d, mut c) = setup();
    let post = send(&mut c, ADD);
    assert!(apply(&mut c, &post, "create").contains("项目知识已新增"));
    let entry = &db::query_experiences(&c, "g", "Rust", 1).unwrap()[0];
    let t = target(&mut c, "review", &["r"]);
    assert_eq!(
        read(&c, &t, KNOWLEDGE)["items"][0]["content"],
        entry.content
    );
    crate::groups::admin::set(&c, "g", Some("r")).unwrap();
    let t = target(&mut c, "review", &["r"]);
    assert_eq!(
        read(&c, &t, KNOWLEDGE)["items"][0]["content"],
        entry.content
    );
    c.execute(
        "UPDATE experiences SET content='tampered' WHERE id=?1",
        [&entry.id],
    )
    .unwrap();
    assert_eq!(read(&c, &t, KNOWLEDGE)["items"], json!([]));
    crate::groups::admin::set(&c, "g", Some("a")).unwrap();
    let t = target(&mut c, "review", &["r"]);
    assert_eq!(read(&c, &t, KNOWLEDGE)["items"], json!([]));
    let edit = send(
        &mut c,
        &format!("请修改项目知识 {} {}\n修正", entry.id, entry.updated_at),
    );
    assert!(apply(&mut c, &edit, "update").contains("项目知识已修改"));
    assert_eq!(
        read(&c, &t, KNOWLEDGE)["items"][0]["content"],
        "本组测试方法 update"
    );
    c.execute(
        "UPDATE run_events SET payload='corrupt' WHERE kind='knowledge_request' AND run_id=?1",
        [edit.id],
    )
    .unwrap();
    assert_eq!(read(&c, &t, KNOWLEDGE)["items"], json!([]));
}

#[test]
fn only_prior_user_roots_of_this_version_are_visible_in_reverse_order() {
    let (_d, mut c) = setup();
    let old = target(&mut c, "old-version", &["r"]);
    c.execute("INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at,released_at) VALUES('old','g','Old','feature','released',1,1,2)",[]).unwrap();
    c.execute("UPDATE run_events SET payload='{\"versionId\":\"old\"}' WHERE run_id=?1 AND kind='version_binding'",[old.id]).unwrap();
    let recent = target(&mut c, "One", &["r"]);
    c.execute(
        "UPDATE messages SET content='hidden-output',status='completed' WHERE id=?1",
        [recent.output_message_id],
    )
    .unwrap();
    target(&mut c, ADD, &[]);
    target(&mut c, "token:private", &["r"]);
    target(&mut c, "two", &["r"]);
    target(&mut c, "[引用消息 old]\nforeign", &["r"]);
    let current = target(&mut c, "now", &["r"]);
    target(&mut c, "later", &["r"]);
    c.execute("UPDATE messages SET created_at=1 WHERE content='later'", [])
        .unwrap();
    assert_eq!(
        read(&c, &current, HISTORY),
        json!({"kind":"history","items":[{"content":"two"},{"content":"One"}],"more":false})
    );
    let one = read(
        &c,
        &current,
        r#"!context-read {"kind":"history","query":"","limit":1}"#,
    );
    assert_eq!(one["items"], json!([{"content":"two"}]));
    assert_eq!(one["more"], true);
    let next = read(
        &c,
        &current,
        r#"!context-read {"kind":"history","query":"","offset":1,"limit":1}"#,
    );
    assert_eq!(next["items"], json!([{"content":"One"}]));
    assert_eq!(next["more"], false);
    assert_eq!(
        read(
            &c,
            &current,
            r#"!context-read {"kind":"history","query":"ONE"}"#
        )["items"],
        next["items"]
    );
}

#[test]
fn readers_can_page_past_the_default_window_and_very_long_utf8_fields() {
    let (_d, mut c) = setup();
    for i in 0..56 {
        db::insert_experience(&c, "g", "u", "note", &format!("ci {i}"), "").unwrap();
    }
    let long = "图示 📘\\\" 会议记录\n".repeat(590);
    db::insert_experience(&c, "g", "u", "long-note", &long, "").unwrap();
    target(&mut c, &long, &["r"]);
    let current = target(&mut c, "需求", &["r"]);
    let page = read(
        &c,
        &current,
        r#"!context-read {"kind":"knowledge","query":"ci","offset":51,"limit":10}"#,
    );
    assert_eq!(page["items"][0]["content"], "ci 4");
    assert_eq!(page["items"].as_array().unwrap().len(), 5);
    for (kind, query) in [("history", ""), ("knowledge", "long-note")] {
        let mut body = String::new();
        for offset in 0..50 {
            let req = json!({"kind":kind,"query":query,"offset":offset,"limit":1});
            let result = read(&c, &current, &format!("!context-read {req}"));
            assert!(result.to_string().len() <= 3500);
            body.push_str(result["items"][0]["content"].as_str().unwrap());
            if result["more"] == false {
                break;
            }
        }
        assert_eq!(body.len(), long.len());
        assert_eq!(body, long);
    }
}

#[test]
fn new_manager_cannot_promote_their_old_private_notes_and_panel_keeps_legacy_search() {
    let (_d, mut c) = setup();
    db::insert_experience(&c, "g", "r", "ci", "private note", "").unwrap();
    db::insert_experience(&c, "g", "a", "ci", "legacy manager", "").unwrap();
    db::insert_experience(&c, "g", "u", "ci", "shared by user", "").unwrap();
    let t = target(&mut c, "核对", &["r"]);
    assert_eq!(
        read(&c, &t, KNOWLEDGE)["items"].as_array().unwrap().len(),
        2
    );
    crate::groups::admin::set(&c, "g", Some("r")).unwrap();
    let after = target(&mut c, "再次核对", &["a"]);
    assert_eq!(
        read(&c, &after, KNOWLEDGE)["items"],
        json!([{"title":"ci","content":"shared by user","tags":""}])
    );
    assert_eq!(db::query_experiences(&c, "g", "ci", 50).unwrap().len(), 3);
}

#[test]
fn no_hidden_channels_and_no_mixed_version_history_even_if_a_run_has_multiple_bindings() {
    let (_d, mut c) = setup();
    let doc = crate::message_content::apply_channel_delta(
        "可见原文",
        "thinking",
        "hidden channel",
        false,
    );
    target(&mut c, &doc, &["r"]);
    let old = target(&mut c, "old-version", &["r"]);
    db::insert_run_event(&c, &old.id, "version_binding", "not-json").unwrap();
    let current = target(&mut c, "查找", &["r"]);
    assert_eq!(
        read(&c, &current, HISTORY)["items"],
        json!([{"content":"可见原文"}])
    );
}

#[test]
fn damaged_panel_permissions_block_existing_context_reads() {
    let (_d, mut c) = setup();
    let r = target(&mut c, "context", &["r"]);
    assert!(lookup::eligible(&c, &r, true).unwrap());
    db::set_setting_str(&c, "worker.tools.r", "malformed").unwrap();
    assert!(!lookup::eligible(&c, &r, true).unwrap());
    assert!(lookup::fetch(&c, &r, true, HISTORY).is_err());
    assert!(lookup::fetch(&c, &r, true, KNOWLEDGE).is_err());
}

#[test]
fn panel_context_permission_is_bound_to_one_member_and_one_grant() {
    use crate::agents::panel_tools::{self, Permissions};
    let (_d, mut c) = setup();
    let configure = |c: &mut Connection, context_lookup: bool, git_actions: bool| {
        let tx = c.transaction().unwrap();
        let input = Permissions {
            context_lookup,
            git_actions,
            cross_group: true,
        };
        panel_tools::update(&tx, "g", "r", input).unwrap();
        tx.commit().unwrap();
    };
    let blocked = |c: &Connection, r: &TaskRun| {
        assert!(!lookup::eligible(c, r, true).unwrap());
        assert!(lookup::fetch(c, r, true, HISTORY).is_err());
        assert!(lookup::fetch(c, r, true, KNOWLEDGE).is_err());
    };
    let held = target(&mut c, "first", &["r"]);
    let pause = |c: &Connection, r: &TaskRun| {
        c.execute(
            "UPDATE task_runs SET status='interrupted' WHERE id=?1",
            [&r.id],
        )
        .unwrap();
    };
    let resume = |c: &Connection, r: &TaskRun| {
        c.execute("UPDATE task_runs SET status='running' WHERE id=?1", [&r.id])
            .unwrap();
    };
    assert!(lookup::eligible(&c, &held, true).unwrap());
    pause(&c, &held);
    configure(&mut c, true, false);
    resume(&c, &held);
    assert!(lookup::eligible(&c, &held, true).unwrap());
    pause(&c, &held);
    configure(&mut c, false, false);
    let denied = target(&mut c, "second", &["r"]);
    blocked(&c, &denied);
    assert_eq!(
        c.query_row(
            "SELECT COUNT(*) FROM run_events WHERE run_id=?1 AND kind='context_grant'",
            [&denied.id],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
    let peer = target(&mut c, "independent", &["a"]);
    assert!(lookup::eligible(&c, &peer, true).unwrap());
    pause(&c, &denied);
    configure(&mut c, true, false);
    resume(&c, &denied);
    resume(&c, &held);
    blocked(&c, &held);
    blocked(&c, &denied);
    assert!(lookup::eligible(&c, &peer, true).unwrap());
    let fresh = target(&mut c, "fresh", &["r"]);
    assert!(lookup::fetch(&c, &fresh, true, KNOWLEDGE).is_ok());
}

#[test]
fn manager_identity_does_not_restrict_a_chatbots_explicit_project_lookup() {
    let (_dir, mut c) = setup();
    let post = send(&mut c, ADD);
    apply(&mut c, &post, "create");
    chatbot(&c, "a");
    let t = target(&mut c, "请查阅已发布的 CI 项目知识", &["a"]);
    assert_eq!(
        read(&c, &t, KNOWLEDGE)["items"][0]["content"],
        "本组测试方法 create"
    );
    assert!(!marked(&c, &t.id).unwrap());
}
