//! Follow a user's own execution attempts without moving partial output to
//! another recipient. Only the final round may delegate, hand off or seek review.
use crate::{
    db::{self, AppResult},
    message_content::extract_channel_text,
    models::TaskRun,
};
use rusqlite::{params, Connection};

pub(crate) fn needs_next(conn: &Connection, id: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='run_append')
            AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind IN ('queue_resolved','queue_terminated'))",
        [id], |r|r.get(0),
    ).map_err(|e|e.to_string())
}

pub(crate) fn link(conn: &Connection, new: &str, reason: &str) -> AppResult<()> {
    db::insert_run_event(
        conn,
        new,
        "run_continuation",
        &serde_json::json!({"reason":reason}).to_string(),
    )
}

pub(crate) fn enqueue(conn: &Connection, run: &TaskRun) -> AppResult<()> {
    let (new, _) = db::retry_run_in_tx(conn, &run.id)?.ok_or("找不到原任务。")?;
    link(conn, &new, "append")?;
    super::queue::place_followup(conn, &run.group_id, &run.id, new)
}

// A frozen root already contains the user instructions preceding that run.
// Revised instructions replace the frozen root, so those notes must be
// collected again unless the revision explicitly reset them.
fn frozen_root(conn: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    let Some(ctx) = super::rework::context(conn, run)? else {
        return Ok(None);
    };
    if ctx.original_id == run.id {
        return Ok(None);
    }
    let edit = super::queue::instruction(conn, &run.id)?;
    Ok(super::review_context::load(conn, run, &ctx.original_id)?
        .filter(|snapshot| snapshot.edit == edit)
        .map(|_| ctx.original_id))
}

// Walk a verified retry chain in insertion order. A change of assignee
// permanently breaks the output link. Explicit user notes remain instructions.
// An ordinary retry never reads its failed predecessor's output.
const HISTORY: &str = "WITH RECURSIVE history(id,pos,same,include_output) AS (
            SELECT id,rowid,1,0 FROM task_runs
              WHERE id=?1 AND group_id=?2 AND agent_member_id=?3 AND root_message_id=?4 AND parent_run_id IS ?5
            UNION
            SELECT p.id,p.rowid,h.same AND p.agent_member_id=?3
                AND NOT EXISTS(SELECT 1 FROM run_events c WHERE c.run_id=h.id AND c.kind='review_rework'),
                EXISTS(SELECT 1 FROM run_events c WHERE c.run_id=h.id AND c.kind='run_continuation')
            FROM history h JOIN run_events r ON r.run_id=h.id AND r.kind='retry_of'
            JOIN task_runs p ON p.id=CASE WHEN json_valid(r.payload) THEN json_extract(r.payload,'$.runId') END
            WHERE p.group_id=?2 AND p.root_message_id=?4 AND p.parent_run_id IS ?5 AND p.rowid<h.pos
              AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=h.id AND kind='rule_revised')
         )";

// A conflict revision can keep the same base text and remove only the
// appended instructions. The old frozen root must stay invalid on retries.
pub(super) fn inherits_input(conn: &Connection, run: &TaskRun, original: &str) -> AppResult<bool> {
    conn.query_row(
        &format!("{HISTORY} SELECT EXISTS(SELECT 1 FROM history WHERE id=?6)"),
        params![
            run.id,
            run.group_id,
            run.agent_member_id,
            run.root_message_id,
            run.parent_run_id,
            original
        ],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

fn history(conn: &Connection, run: &TaskRun, include_output: bool) -> AppResult<(String, String)> {
    let mut stmt=conn.prepare(&format!(
        "{HISTORY} SELECT h.id,CASE WHEN ?6 AND h.same AND h.include_output THEN m.content END
         FROM history h JOIN task_runs t ON t.id=h.id
         LEFT JOIN messages m ON m.id=t.output_message_id AND m.parent_run_id=t.id AND m.group_id=t.group_id
              AND m.sender_member_id=t.agent_member_id AND m.status IN ('completed','interrupted')
         WHERE h.id<>?1 ORDER BY h.pos DESC"
    )).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map(
            params![
                run.id,
                run.group_id,
                run.agent_member_id,
                run.root_message_id,
                run.parent_run_id,
                include_output
            ],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .map_err(|e| e.to_string())?;
    let mut rows = rows.peekable();
    let frozen = if include_output && rows.peek().is_some() {
        frozen_root(conn, run)?
    } else {
        None
    };
    let mut results = String::new();
    let mut chunks = Vec::new();
    for row in rows {
        let (id, text) = row.map_err(|e| e.to_string())?;
        if let Some(text) = text {
            let visible = super::handoff::visible_text(&extract_channel_text(&text, "final"));
            if !visible.trim().is_empty() {
                results = recent(&format!("{visible}\n{results}"), 2000);
            }
        }
        let items = super::run_control::appended(conn, &id)?;
        if !items.is_empty() {
            chunks.push(format!("{}\n", items.join("\n")));
        }
        if frozen.as_ref() == Some(&id) {
            break;
        }
    }
    // A display budget must never remove a word from the preflight rule check.
    let notes = chunks.into_iter().rev().collect::<String>();
    Ok((
        results,
        if include_output {
            recent(&notes, 4000)
        } else {
            notes
        },
    ))
}

pub(super) fn notes(conn: &Connection, run: &TaskRun) -> AppResult<String> {
    Ok(history(conn, run, false)?.1)
}

pub(crate) fn context(conn: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    let (results, notes) = history(conn, run, true)?;
    if notes.is_empty() && results.is_empty() {
        return Ok(None);
    }
    let mut prompt = String::new();
    if !results.is_empty() {
        prompt.push_str(&format!("\n\n上轮已产生的输出（仅供参考，继续前先核对实际进度，不要重复已完成的操作）：\n{results}"));
    }
    if !notes.is_empty() {
        prompt.push_str(&format!("\n用户追加指令（按发送顺序）：\n{notes}"));
    }
    Ok(Some(prompt))
}

fn recent(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let tail: Vec<_> = text.chars().rev().take(limit - 1).collect();
    std::iter::once('…').chain(tail.into_iter().rev()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::{review_context, rule_conflicts, rules};

    fn setup() -> (tempfile::NamedTempFile, Connection, TaskRun) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES('g','G','','u',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
              VALUES('u','g','user','Owner','','',1,'seed-user-root'),('a','g','agent','A','','',1,NULL),
                    ('b','g','agent','B','','',1,NULL);
             INSERT INTO messages VALUES ('m','g','u',NULL,'original','completed',1);"
        ).unwrap();
        let id = db::create_task_run(&conn, "g", "m", "a", None, 0).unwrap();
        db::insert_run_event(&conn, &id, "user_dispatch", "{}").unwrap();
        let run = get(&conn, &id);
        (file, conn, run)
    }

    fn get(conn: &Connection, id: &str) -> TaskRun {
        conn.query_row(
            &format!("{} WHERE id=?1", db::RUN_SELECT),
            [id],
            db::run_from_row,
        )
        .unwrap()
    }

    fn note(conn: &Connection, run: &TaskRun, text: &str) {
        db::insert_run_event(
            conn,
            &run.id,
            "run_append",
            &serde_json::json!({"instruction":text}).to_string(),
        )
        .unwrap();
    }

    fn done(conn: &Connection, run: &TaskRun, text: &str) -> TaskRun {
        let msg = db::id();
        conn.execute(
            "INSERT INTO messages VALUES(?1,'g',?2,?3,?4,'completed',1)",
            params![msg, run.agent_member_id, run.id, text],
        )
        .unwrap();
        conn.execute(
            "UPDATE task_runs SET status='completed',output_message_id=?1 WHERE id=?2",
            params![msg, run.id],
        )
        .unwrap();
        get(conn, &run.id)
    }

    fn next(conn: &Connection, run: &TaskRun, kind: &str, original: &str, round: usize) -> TaskRun {
        let (id, _) = db::retry_run_in_tx(conn, &run.id).unwrap().unwrap();
        let payload = serde_json::json!({
            "originalRunId":original,"rejectedRunId":run.id,"attempt":round,"reviewRunId":"review",
            "decisionRunId":"admin","reviewerMemberId":"b","reviewFeedback":"revise","feedback":"follow-up"
        });
        db::insert_run_event(conn, &id, kind, &payload.to_string()).unwrap();
        get(conn, &id)
    }

    #[test]
    fn rework_keeps_append_order_without_repeating_frozen_notes_or_old_outputs() {
        let (_file, conn, first) = setup();
        note(&conn, &first, "frozen requirement");
        let first = done(&conn, &first, "early draft");
        let original = next(&conn, &first, "run_continuation", "", 0);
        let root = format!("original{}", context(&conn, &original).unwrap().unwrap());
        let original = done(&conn, &original, "initial delivery");
        review_context::capture(&conn, &original, &root, "history", "experience").unwrap();
        let round = next(&conn, &original, "review_rework", &original.id, 1);
        note(&conn, &round, "maintain v1");
        note(&conn, &round, "exercise v2");
        let round = done(&conn, &round, "private draft");
        let follow = next(&conn, &round, "run_continuation", "", 0);
        assert!(context(&conn, &follow)
            .unwrap()
            .unwrap()
            .contains("private draft"));
        let follow = done(&conn, &follow, "second delivery");
        let again = next(&conn, &follow, "review_rework", &original.id, 2);
        let prompt = format!(
            "{}{}",
            review_context::original(&conn, &again)
                .unwrap()
                .unwrap()
                .root,
            context(&conn, &again).unwrap().unwrap_or_default()
        );
        for required in [
            "frozen requirement",
            "maintain v1",
            "exercise v2",
            "second delivery",
        ] {
            assert_eq!(
                prompt.matches(required).count(),
                1,
                "{required} in {prompt}"
            );
        }
        assert!(!prompt.contains("private draft"));
        assert_eq!(
            notes(&conn, &again).unwrap(),
            "frozen requirement\nmaintain v1\nexercise v2\n"
        );
        let cfg = rules::RuleConfig {
            group_id: "g".into(),
            conflict_keywords: vec!["maintain v1".into()],
            ..Default::default()
        };
        rules::save(&conn, None, &cfg).unwrap();
        assert!(!rule_conflicts::prepare(&conn, "g", &again.id).unwrap());
        let revised = next(&conn, &again, "rule_revised", "", 0);
        assert!(notes(&conn, &revised).unwrap().is_empty());
    }

    #[test]
    fn revising_to_the_same_base_text_still_drops_conflicting_appends() {
        let (_file, conn, first) = setup();
        note(&conn, &first, "forbidden-append");
        let original = next(&conn, &first, "run_continuation", "", 0);
        crate::groups::queue::write_instruction(&conn, &original.id, "base text").unwrap();
        let root = format!("base text{}", context(&conn, &original).unwrap().unwrap());
        let original = done(&conn, &original, "first result");
        review_context::capture(&conn, &original, &root, "history", "experience").unwrap();
        let round = next(&conn, &original, "review_rework", &original.id, 1);
        crate::groups::queue::write_instruction(&conn, &round.id, "base text").unwrap();
        let cfg = rules::RuleConfig {
            group_id: "g".into(),
            conflict_keywords: vec!["forbidden-append".into()],
            ..Default::default()
        };
        rules::save(&conn, None, &cfg).unwrap();
        assert!(!rule_conflicts::prepare(&conn, "g", &round.id).unwrap());
        let action = crate::groups::queue::QueueAction {
            group_id: "g".into(),
            action: "revise_conflict".into(),
            run_id: Some(round.id),
            instruction: Some("base text".into()),
            ..Default::default()
        };
        let revised = rule_conflicts::decide(&conn, None, &action)
            .unwrap()
            .unwrap();
        assert!(rule_conflicts::prepare(&conn, "g", &revised).unwrap());
        let run = get(&conn, &revised);
        let retry = next(&conn, &run, "run_continuation", "", 0);
        crate::groups::queue::write_instruction(&conn, &retry.id, "base text").unwrap();
        for task in [run, retry] {
            let prompt = review_context::original(&conn, &task)
                .unwrap()
                .unwrap()
                .root;
            assert!(prompt.contains("base text"));
            assert!(!prompt.contains("forbidden-append"), "{prompt}");
        }
    }

    #[test]
    fn conflict_checks_include_early_append_even_when_the_prompt_budget_is_full() {
        let (_file, conn, first) = setup();
        note(&conn, &first, "older approval required");
        for _ in 0..3 {
            note(&conn, &first, &"x".repeat(1900));
        }
        let resumed = next(&conn, &first, "run_continuation", "", 0);
        assert!(notes(&conn, &resumed)
            .unwrap()
            .contains("older approval required"));
    }
}
