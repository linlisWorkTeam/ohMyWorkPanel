//! Optional next-version advice. Only the host can mark a delivery as a
//! candidate. Approval, release and explicit user adoption are separate gates.
use super::{versions, CreateVersionInput, ProjectVersion};
use crate::{
    db::{self, AppResult},
    groups::{admin::manager_identity, handoff},
    message_content::extract_channel_text,
    models::TaskRun,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub run_id: String,
    pub version_id: String,
    pub name: String,
    pub reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Advice {
    name: String,
    reason: String,
}

fn parse(output: &str) -> Option<Advice> {
    let mut lines = handoff::command_lines(output.trim_end(), "!version ");
    let raw = lines.find_map(|(_, command)| command)?;
    if lines.next().is_some() || raw.len() > 4096 {
        return None;
    }
    let advice: Advice = serde_json::from_str(raw).ok()?;
    for (text, limit) in [(&advice.name, 80), (&advice.reason, 512)] {
        if text.trim().is_empty()
            || text.chars().count() > limit
            || text.chars().any(char::is_control)
        {
            return None;
        }
    }
    Some(Advice {
        name: advice.name.trim().into(),
        reason: advice.reason.trim().into(),
    })
}

// The same role and binding must be valid both at delivery and when reading
// the board. A promotion cannot retroactively authorize an old message.
const SOURCE: &str = "
    FROM task_runs t
    JOIN groups g ON g.id=t.group_id AND g.admin_member_id=t.agent_member_id
    JOIN members a ON a.id=t.agent_member_id AND a.group_id=g.id
    LEFT JOIN agent_profiles p ON p.member_id=a.id
    JOIN run_events b ON b.run_id=t.id AND b.kind='version_binding'
      AND b.run_id IN (SELECT run_id FROM run_events WHERE kind='version_binding'
        GROUP BY run_id HAVING count(*)=1)
    JOIN project_versions v ON v.group_id=g.id AND v.id=
       CASE WHEN json_valid(b.payload) THEN json_extract(b.payload,'$.versionId') END
    WHERE g.id=?1 AND g.group_kind='project' AND g.is_system=0 AND g.archived=0
      AND a.kind='agent' AND a.is_active=1 AND a.roster_hidden=0 AND COALESCE(p.system_locked,0)=0
      AND NOT EXISTS (SELECT 1 FROM run_events e WHERE e.run_id=t.id AND e.kind IN
          ('review_request','review_decision','queue_terminated','version_suggestion_accepted'))";

fn current_source(conn: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    let sql = format!("SELECT v.id {SOURCE} AND t.id=?2 AND t.agent_member_id=?3");
    let version: Option<String> = conn
        .query_row(
            &sql,
            params![run.group_id, run.id, run.agent_member_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(id) = version else { return Ok(None) };
    if !manager_identity(conn, &run.group_id, &run.agent_member_id)? {
        return Ok(None);
    }
    let current = versions::candidates(conn, &run.group_id)?;
    Ok((current.len() == 1 && current[0] == id).then_some(id))
}

pub(crate) fn instructions(conn: &Connection, run: &TaskRun) -> AppResult<&'static str> {
    if current_source(conn, run)?.is_none() {
        return Ok("");
    }
    Ok(r#"
作为项目管理员，如本次最终交付有明确的后续版本建议，可在答复最后独立一行写 !version {"name":"下一版本名称","reason":"具体原因"}。名称最多 80 字，理由最多 512 字，均为单行。无建议则省略，不要照抄示例。只有用户可以采纳建版。"#)
}

fn snapshot(
    run: &str,
    version: &str,
    member: &str,
    output: &str,
    advice: &Advice,
) -> serde_json::Value {
    json!({
        "runId":run,"versionId":version,"memberId":member,"outputId":output,
        "name":advice.name,"reason":advice.reason
    })
}

// Pin the source and normalized advice at delivery so edits cannot silently
// change what a user accepts. This internal event is private until approval.
pub(crate) fn record(conn: &Connection, run: &TaskRun, output: &str) -> AppResult<()> {
    if !output.contains("!version ") {
        return Ok(());
    }
    let Some(advice) = parse(output) else {
        return Ok(());
    };
    let Some(version) = current_source(conn, run)? else {
        return Ok(());
    };
    let Some(output_id) = run.output_message_id.as_deref() else {
        return Ok(());
    };
    let event = snapshot(&run.id, &version, &run.agent_member_id, output_id, &advice);
    db::insert_run_event(conn, &run.id, "version_suggestion", &event.to_string())
}

fn source_version(conn: &Connection, group_id: &str) -> AppResult<Option<String>> {
    let candidates = versions::candidates(conn, group_id)?;
    match candidates.as_slice() {
        [id] => Ok(Some(id.clone())),
        [] => super::inheritance::latest(conn, group_id),
        _ => Ok(None),
    }
}

pub(crate) fn latest(conn: &Connection, group_id: &str) -> AppResult<Option<Suggestion>> {
    let Some(version_id) = source_version(conn, group_id)? else {
        return Ok(None);
    };
    let sql = format!(
        "WITH eligible AS (
            SELECT t.id,t.output_message_id,t.agent_member_id {SOURCE}
              AND v.id=?2 AND t.status='completed'
              AND (t.review_status IS NULL OR t.review_status='approved')
         )
         SELECT r.id,m.id,m.sender_member_id,m.content,e.payload FROM eligible r
         JOIN messages m ON m.id=r.output_message_id AND m.parent_run_id=r.id AND m.group_id=?1
           AND m.sender_member_id=r.agent_member_id AND m.status='completed'
         JOIN run_events e ON e.run_id=r.id AND e.kind='version_suggestion'
         GROUP BY r.id HAVING count(*)=1
         ORDER BY e.rowid DESC LIMIT 1"
    );
    let result = conn
        .query_row(&sql, params![group_id, version_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((run_id, output, member, content, pointer)) = result else {
        return Ok(None);
    };
    if !manager_identity(conn, group_id, &member)? {
        return Ok(None);
    }
    let Some(advice) = parse(&extract_channel_text(&content, "final")) else {
        return Ok(None);
    };
    let expected = snapshot(&run_id, &version_id, &member, &output, &advice);
    if serde_json::from_str::<serde_json::Value>(&pointer)
        .ok()
        .as_ref()
        != Some(&expected)
    {
        return Ok(None);
    }
    Ok(Some(Suggestion {
        run_id,
        version_id,
        name: advice.name,
        reason: advice.reason,
    }))
}

pub(crate) fn accept(
    conn: &Connection,
    group_id: &str,
    run_id: &str,
    requester: Option<&str>,
) -> AppResult<ProjectVersion> {
    versions::write(conn, |conn| {
        if versions::current(conn, group_id)?.is_some() {
            return Err("请在当前版本发布后再采用下一版本建议。".into());
        }
        let advice = latest(conn, group_id)?
            .filter(|hint| hint.run_id == run_id)
            .ok_or("版本建议已失效，请刷新版本页。")?;
        let group = db::get_group(conn, group_id)?;
        let new = super::create_from(
            conn,
            &group,
            &CreateVersionInput {
                group_id: group_id.into(),
                name: Some(advice.name.clone()),
                mode: Some("create".into()),
                one_liner: Some(advice.reason.clone()),
                requester_member_id: requester.map(str::to_owned),
                what: None,
                who: None,
                how: None,
            },
            None,
            Some(&advice),
        )?;
        let accepted = json!({
            "sourceVersionId": advice.version_id,
            "createdVersionId": new.id,
            "requesterMemberId": requester
        });
        db::insert_run_event(
            conn,
            run_id,
            "version_suggestion_accepted",
            &accepted.to_string(),
        )?;
        Ok(new)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db,
        groups::{completion, conversation, dispatch},
        message_content::apply_channel_delta,
        workflow::{mark_released, versions},
    };
    use rusqlite::params;

    const NEXT: &str = r#"!version {"name":"v0.2.0","reason":"补齐离线配置"}"#;

    fn fixture() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES
                ('g','G','shared','u','a',1),('x','X','shared','v','z',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
                ('u','g','user','Owner','','',1),('a','g','agent','A','','',1),
                ('b','g','agent','B','','',1),('v','x','user','V','','',1),
                ('z','x','agent','Z','','',1);
             INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at) VALUES
                ('vg','g','v1','virtual','awaiting_release',1,1),
                ('vx','x','v1','virtual','awaiting_release',1,1);
             UPDATE members SET auth_user_id='seed-user-root' WHERE id IN ('u','v');"
        ).unwrap();
        (file, conn)
    }

    fn start(conn: &mut Connection, agent: &str, output: &str) -> String {
        let run = dispatch::send(conn, "g", "u", "deliver".into(), &[agent.into()], None)
            .unwrap()
            .result
            .run_ids
            .remove(0);
        let id = db::id();
        conn.execute(
            "INSERT INTO messages VALUES (?1,'g',?2,?3,?4,'streaming',2)",
            params![id, agent, run, output],
        )
        .unwrap();
        conn.execute(
            "UPDATE task_runs SET status='running',output_message_id=?1 WHERE id=?2",
            params![id, run],
        )
        .unwrap();
        run
    }

    fn finish(conn: &mut Connection, agent: &str, output: &str) -> String {
        let run = start(conn, agent, output);
        completion::finish(conn, &run).unwrap().unwrap();
        run
    }

    #[test]
    fn publication_does_not_create_a_version_and_accept_is_scoped_atomic_and_single_use() {
        let (file, mut conn) = fixture();
        let old = finish(&mut conn, "a", NEXT);
        let run = finish(&mut conn, "a", &format!("done\n{NEXT}\n"));
        let hint = latest(&conn, "g").unwrap().unwrap();
        assert_eq!(hint.run_id, run);
        assert_eq!(hint.version_id, "vg");
        assert!(accept(&conn, "g", &run, Some("u")).is_err());
        crate::workflow::acceptance::approve_fixture(&mut conn, "vg", "u");
        mark_released(&conn, "vg", None).unwrap();
        crate::workflow::acceptance::approve_fixture(&mut conn, "vx", "v");
        mark_released(&conn, "vx", None).unwrap();
        drop(conn);
        let mut conn = db::open_db(file.path()).unwrap();
        assert_eq!(latest(&conn, "g").unwrap().unwrap().run_id, run);
        assert!(latest(&conn, "x").unwrap().is_none());
        assert!(accept(&conn, "x", &run, Some("v")).is_err());
        assert!(accept(&conn, "g", &old, Some("u")).is_err());
        conn.execute_batch(
            "CREATE TRIGGER deny_accept BEFORE INSERT ON run_events
            WHEN NEW.kind='version_suggestion_accepted' BEGIN SELECT RAISE(ABORT,'denied'); END;",
        )
        .unwrap();
        assert!(accept(&conn, "g", &run, Some("u")).is_err());
        assert!(versions::current(&conn, "g").unwrap().is_none());
        conn.execute_batch("DROP TRIGGER deny_accept").unwrap();
        let new = accept(&conn, "g", &run, Some("u")).unwrap();
        assert_eq!(new.name, "v0.2.0");
        assert_eq!(new.one_liner, "补齐离线配置");
        let snapshots =
            crate::workflow::inheritance::board(&conn, std::slice::from_ref(&new)).unwrap();
        assert_eq!(snapshots[0].next_steps, vec!["补齐离线配置"]);
        assert_eq!(new.requester_member_id.as_deref(), Some("u"));
        // Two original tasks plus the explicit version precheck.
        assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 3);
        assert!(latest(&conn, "g").unwrap().is_none());
        assert!(accept(&conn, "g", &run, Some("u")).is_err());
        conn.execute(
            "UPDATE project_versions SET status='awaiting_release' WHERE id=?1",
            [&new.id],
        )
        .unwrap();
        crate::workflow::acceptance::approve_fixture(&mut conn, &new.id, "u");
        mark_released(&conn, &new.id, None).unwrap();
        assert!(latest(&conn, "g").unwrap().is_none());
        assert!(accept(&conn, "g", &run, Some("u")).is_err());
    }

    #[test]
    fn conflicting_versions_expire_the_suggestion_even_after_publication() {
        let (_file, mut c) = fixture();
        let id = finish(&mut c, "a", NEXT);
        crate::workflow::acceptance::approve_fixture(&mut c, "vg", "u");
        mark_released(&c, "vg", None).unwrap();
        assert!(latest(&c, "g").unwrap().is_some());
        db::insert_run_event(&c, &id, "version_binding", r#"{"versionId":"vx"}"#).unwrap();
        assert!(latest(&c, "g").unwrap().is_none());
        assert!(accept(&c, "g", &id, Some("u")).is_err());
    }

    #[test]
    fn legacy_manager_disguised_bot_cannot_publish_or_reuse_admin_suggestions() {
        for delivered in [false, true] {
            let (_file, mut conn) = fixture();
            let id = start(&mut conn, "a", NEXT);
            if delivered {
                completion::finish(&mut conn, &id).unwrap().unwrap();
                assert!(latest(&conn, "g").unwrap().is_some());
            }
            conn.execute(
                "INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at)
                          VALUES('a','chatbot-custom','ready',1)",
                [],
            )
            .unwrap();
            if !delivered {
                completion::finish(&mut conn, &id).unwrap().unwrap();
                let count:i64=conn.query_row("SELECT COUNT(*) FROM run_events WHERE run_id=?1 AND kind='version_suggestion'", [&id], |r|r.get(0)).unwrap();
                assert_eq!(count, 0);
            }
            assert!(latest(&conn, "g").unwrap().is_none());
        }
    }

    #[test]
    fn only_the_current_manager_can_suggest_and_a_newer_release_expires_the_hint() {
        let (_file, mut conn) = fixture();
        let other = finish(&mut conn, "b", NEXT);
        assert!(latest(&conn, "g").unwrap().is_none());
        let run = finish(&mut conn, "a", NEXT);
        conn.execute("UPDATE groups SET admin_member_id='b' WHERE id='g'", [])
            .unwrap();
        assert!(latest(&conn, "g").unwrap().is_none());
        crate::workflow::acceptance::approve_fixture(&mut conn, "vg", "u");
        mark_released(&conn, "vg", None).unwrap();
        for id in [&other, &run] {
            assert!(accept(&conn, "g", id, Some("u")).is_err());
        }
        conn.execute("UPDATE groups SET admin_member_id='a' WHERE id='g'", [])
            .unwrap();
        assert_eq!(latest(&conn, "g").unwrap().unwrap().run_id, run);
        conn.execute_batch("INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at,released_at)
            SELECT 'other','g','other','draft','released',2,2,released_at FROM project_versions WHERE id='vg'").unwrap();
        assert!(latest(&conn, "g").unwrap().is_none());
        assert!(accept(&conn, "g", &run, Some("u")).is_err());
    }

    #[test]
    fn replayed_events_and_replaced_output_cannot_authorize_a_different_advice() {
        let (_file, mut conn) = fixture();
        let first = finish(&mut conn, "a", NEXT);
        let second = finish(&mut conn, "a", &NEXT.replace("v0.2.0", "v0.3.0"));
        let replay: String = conn
            .query_row(
                "SELECT payload FROM run_events WHERE kind='version_suggestion' AND run_id=?1",
                [&first],
                |row| row.get(0),
            )
            .unwrap();
        db::insert_run_event(&conn, &first, "version_suggestion", &replay).unwrap();
        assert_eq!(latest(&conn, "g").unwrap().unwrap().run_id, second);
        conn.execute(
            "UPDATE messages SET content=?1 WHERE parent_run_id=?2",
            params![NEXT, second],
        )
        .unwrap();
        assert!(latest(&conn, "g").unwrap().is_none());
        crate::workflow::acceptance::approve_fixture(&mut conn, "vg", "u");
        mark_released(&conn, "vg", None).unwrap();
        for id in [&first, &second] {
            assert!(accept(&conn, "g", id, Some("u")).is_err());
        }
    }

    #[test]
    fn approval_gates_visibility_and_rejection_never_publishes() {
        let (_file, mut conn) = fixture();
        for verdict in ["rejected", "approved"] {
            let run = finish(&mut conn, "a", &format!("!review @B\n{NEXT}"));
            assert!(latest(&conn, "g").unwrap().is_none());
            assert!(completion::human_review(&conn, &run, verdict).unwrap());
            let hint = latest(&conn, "g").unwrap();
            assert_eq!(
                hint.map(|h| h.run_id),
                (verdict == "approved").then_some(run)
            );
        }
    }

    #[test]
    fn only_one_unquoted_final_control_line_counts_and_examples_stay_visible() {
        let (_file, mut conn) = fixture();
        let examples = format!("> {NEXT}\n```json\n{NEXT}\n```\n~~~\n{NEXT}\n~~~\n    {NEXT}");
        for text in [
            examples.clone(),
            format!("{NEXT}\n{NEXT}"),
            format!("{NEXT}\nnot last"),
            format!("prefix {NEXT}"),
            apply_channel_delta("", "thinking", NEXT, false),
            apply_channel_delta("", "artifact", NEXT, false),
            NEXT.replace("v0.2.0", "  "),
            NEXT.replace("v0.2.0", &"a".repeat(81)),
            NEXT.replace("补齐离线配置", &"a".repeat(513)),
            NEXT.replace("补齐离线配置", r#"ok\n!review @B"#),
            NEXT.replace("}", r#","mode":"create"}"#),
        ] {
            finish(&mut conn, "a", &text);
            assert!(latest(&conn, "g").unwrap().is_none(), "{text}");
        }
        let run = finish(&mut conn, "a", &format!("{examples}\n{NEXT}"));
        let output = db::get_messages_recent(&conn, "g", 100)
            .unwrap()
            .into_iter()
            .find(|m| m.parent_run_id.as_ref() == Some(&run))
            .unwrap();
        assert_eq!(
            db::get_message_channel_text(&conn, "g", &output.id, "final").unwrap(),
            examples
        );
        assert_eq!(db::project_message_for_client(output).content, examples);
        conn.execute(
            "INSERT INTO messages VALUES ('literal','g','u',NULL,?1,'completed',3)",
            [NEXT],
        )
        .unwrap();
        assert_eq!(
            db::get_message_channel_text(&conn, "g", "literal", "final").unwrap(),
            NEXT
        );
        assert_eq!(latest(&conn, "g").unwrap().unwrap().run_id, run);
    }

    #[test]
    fn no_advice_from_reviews_decisions_or_terminated_requests() {
        let (_file, mut conn) = fixture();
        for kind in ["review_request", "review_decision", "queue_terminated"] {
            let run = start(&mut conn, "a", NEXT);
            db::insert_run_event(&conn, &run, kind, "{}").unwrap();
            let task = db::get_runs(&conn, "g")
                .unwrap()
                .into_iter()
                .find(|r| r.id == run)
                .unwrap();
            assert!(!conversation::instructions(&conn, &task, &[])
                .unwrap()
                .contains("!version"));
            completion::finish(&mut conn, &run).unwrap();
            assert!(latest(&conn, "g").unwrap().is_none());
        }
        let run = finish(&mut conn, "a", NEXT);
        db::insert_run_event(&conn, &run, "queue_terminated", "{}").unwrap();
        assert!(latest(&conn, "g").unwrap().is_none());
    }

    #[test]
    fn instructions_and_visibility_require_a_unique_bound_version() {
        let (_file, mut conn) = fixture();
        for agent in ["a", "b"] {
            let id = start(&mut conn, agent, NEXT);
            let task = db::get_runs(&conn, "g")
                .unwrap()
                .into_iter()
                .find(|r| r.id == id)
                .unwrap();
            assert_eq!(
                conversation::instructions(&conn, &task, &[])
                    .unwrap()
                    .contains("!version"),
                agent == "a"
            );
            completion::finish(&mut conn, &id).unwrap();
        }
        assert!(latest(&conn, "g").unwrap().is_some());
        conn.execute_batch(
            "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
            VALUES ('other','g','other','draft','planning',2,2)",
        )
        .unwrap();
        assert!(latest(&conn, "g").unwrap().is_none());
    }
}
