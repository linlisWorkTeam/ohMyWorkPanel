//! A completed output and the tasks or handoffs it authorizes commit together.
use super::{delegation, handoff};
use crate::db::{self, insert_run_event, now, AppResult};
use crate::message_content::extract_channel_text;
use crate::models::TaskRun;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

fn run_by_id(conn: &Connection, id: &str) -> AppResult<TaskRun> {
    conn.query_row(
        &format!("{} WHERE id=?1", db::RUN_SELECT),
        [id],
        db::run_from_row,
    )
    .map_err(|e| e.to_string())
}

fn final_output(conn: &Connection, run: &TaskRun) -> AppResult<String> {
    let content:String=conn.query_row(
        "SELECT content FROM messages WHERE id=?1 AND group_id=?2 AND sender_member_id=?3 AND parent_run_id=?4",
        params![run.output_message_id,run.group_id,run.agent_member_id,run.id],|r|r.get(0),
    ).map_err(|e|e.to_string())?;
    Ok(extract_channel_text(&content, "final"))
}

fn terminated(conn: &Connection, run: &TaskRun) -> AppResult<bool> {
    let stopped: bool=conn.query_row(
        "WITH RECURSIVE ancestry(id,parent) AS (
           SELECT id,parent_run_id FROM task_runs WHERE id=?1 AND group_id=?2
           UNION
           SELECT t.id,t.parent_run_id FROM task_runs t JOIN ancestry a ON t.id=a.parent WHERE t.group_id=?2
         )
         SELECT EXISTS (SELECT 1 FROM ancestry JOIN run_events e ON e.run_id=ancestry.id WHERE e.kind='queue_terminated')",
        params![run.id,run.group_id],|r|r.get(0),
    ).map_err(|e|e.to_string())?;
    Ok(stopped)
}

fn publish(conn: &Connection, run: &TaskRun, output: &str) -> AppResult<()> {
    if terminated(conn, run)? {
        return Ok(());
    }
    let depth = db::get_settings_from(conn)?.max_delegation_depth;
    handoff::record(conn, run, output)?;
    delegation::on_completed(conn, run, output, depth)
}

fn decide(conn: &Connection, id: &str, decision: &str, reviewer: &str) -> AppResult<bool> {
    let status = match decision {
        "approved" => "completed",
        "rejected" => "changes_requested",
        _ => return Err("无效的审查决定。".into()),
    };
    if !db::set_run_review(conn, id, decision, status)? {
        return Ok(false);
    }
    conn.execute(
        "UPDATE task_runs SET error_message=NULL WHERE id=?1 AND reviewer_member_id IS NULL",
        [id],
    )
    .map_err(|e| e.to_string())?;
    insert_run_event(
        conn,
        id,
        &format!("review_{decision}"),
        &serde_json::json!({"reviewer":reviewer,"decision":decision}).to_string(),
    )?;
    if decision == "approved" {
        let run = run_by_id(conn, id)?;
        if run.output_message_id.is_some() {
            let output = final_output(conn, &run)?;
            publish(conn, &run, &output)?;
        }
    }
    Ok(true)
}

#[cfg(any(feature = "gui", test))]
pub(crate) fn human_review(conn: &Connection, id: &str, decision: &str) -> AppResult<bool> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let changed = human_review_in_tx(&tx, id, decision)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(changed)
}

pub(super) fn human_review_in_tx(conn: &Connection, id: &str, decision: &str) -> AppResult<bool> {
    if !decide(conn, id, decision, "human")? {
        return Ok(false);
    }

    // Retire only review requests, never a delegation assigned to the same
    // person. An in-flight reviewer keeps its execution slot until it exits.
    // Resolving it now prevents a late failure or restart from pausing the group.
    let mut stmt = conn
        .prepare(
            "SELECT r.id,r.status FROM task_runs r JOIN task_runs p ON p.id=r.parent_run_id
         WHERE p.id=?1 AND r.group_id=p.group_id AND r.root_message_id=p.output_message_id
           AND r.status IN ('queued','running','failed','cancelled','interrupted')
           AND EXISTS(SELECT 1 FROM run_events WHERE run_id=r.id AND kind='review_request')
           AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=r.id
                          AND kind IN ('queue_resolved','queue_terminated'))",
        )
        .map_err(|e| e.to_string())?;
    let requests = stmt
        .query_map([id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for (review, status) in requests {
        if status == "queued" {
            db::cancel_run_in_tx(conn, &review)?;
        }
        insert_run_event(
            conn,
            &review,
            "queue_resolved",
            r#"{"action":"human_review"}"#,
        )?;
    }
    Ok(true)
}

/// Only the designated reviewer's reply to this parent's output can resolve it.
/// Matching a substring such as "NOT APPROVED" can incorrectly release work.
fn review_parent(conn: &Connection, run: &TaskRun, output: &str) -> AppResult<bool> {
    let Some(parent_id) = run.parent_run_id.as_ref() else {
        return Ok(false);
    };
    let state: Option<String> = conn
        .query_row(
            "SELECT review_status FROM task_runs WHERE id=?1 AND group_id=?2
             AND output_message_id=?3 AND reviewer_member_id=?4 AND review_status IS NOT NULL
             AND EXISTS(SELECT 1 FROM run_events WHERE run_id=?5 AND kind='review_request')",
            params![
                parent_id,
                run.group_id,
                run.root_message_id,
                run.agent_member_id,
                run.id
            ],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(state) = state else { return Ok(false) };
    if state == "pending" {
        let mut approved = false;
        for line in handoff::command_lines(output, "").filter_map(|(_, line)| line) {
            let marker = line.trim_matches('*');
            if marker.to_ascii_uppercase().starts_with("CHANGES_REQUESTED") {
                approved = false;
                break;
            }
            approved |= marker.eq_ignore_ascii_case("APPROVED");
        }
        decide(
            conn,
            parent_id,
            if approved { "approved" } else { "rejected" },
            &run.agent_member_id,
        )?;
    }
    Ok(true)
}

pub(crate) fn finish(conn: &mut Connection, id: &str) -> AppResult<Option<(String, bool)>> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let mut run = run_by_id(&tx, id)?;
    if run.status != "running" {
        return Ok(None);
    }
    let output_id = run.output_message_id.clone().ok_or("任务缺少输出消息。")?;
    let output = final_output(&tx, &run)?;
    super::delivery::report(&tx, &run, &output)?;
    let stopped = terminated(&tx, &run)?;
    let continuing = !stopped && super::continuation::needs_next(&tx, id)?;
    let is_review = !stopped && !continuing && review_parent(&tx, &run, &output)?;
    let mut manual = None;
    let reviewer = if is_review || stopped || continuing {
        None
    } else {
        match super::rules::review(&tx, &run)? {
            super::rules::Review::None => delegation::reviewer(&tx, &run, &output)?,
            super::rules::Review::Agent(id) => Some(id),
            super::rules::Review::Human(reason) => {
                manual = Some(reason);
                None
            }
        }
    };
    let pending = reviewer.is_some() || manual.is_some();
    let status = if pending {
        "awaiting_review"
    } else {
        "completed"
    };
    tx.execute(
        "UPDATE messages SET content=CASE WHEN length(content)=0 THEN '已完成。' ELSE content END,status='completed' WHERE id=?1",
        [&output_id],
    ).map_err(|e|e.to_string())?;
    tx.execute(
        "UPDATE task_runs SET status=?1,completed_at=?2,review_status=?3,reviewer_member_id=?4,error_message=?6 WHERE id=?5",
        params![status,now(),pending.then_some("pending"),reviewer,id,manual],
    ).map_err(|e|e.to_string())?;
    if let Some(reason) = manual {
        insert_run_event(
            &tx,
            id,
            status,
            &serde_json::json!({"manual":true,"reason":reason}).to_string(),
        )?;
    } else if let Some(member) = reviewer {
        insert_run_event(
            &tx,
            id,
            status,
            &serde_json::json!({"reviewer":member}).to_string(),
        )?;
        let review_run = db::create_task_run(
            &tx,
            &run.group_id,
            &output_id,
            &member,
            Some(id),
            run.depth + 1,
        )?;
        insert_run_event(&tx, &review_run, "review_request", "{}")?;
    } else {
        insert_run_event(&tx, id, status, "{}")?;
        if continuing {
            super::continuation::enqueue(&tx, &run)?;
        } else if !is_review {
            run.status = status.into();
            let stored = if output.is_empty() {
                final_output(&tx, &run)?
            } else {
                output
            };
            publish(&tx, &run, &stored)?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(Some((output_id, pending)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::{
        queue::{self, QueueAction},
        queue_lifecycle,
    };

    fn fixture() -> (tempfile::NamedTempFile, Connection, String) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
             VALUES('g','G','','u','a',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
              ('u','g','user','User','','',1),('a','g','agent','Admin','','',1),
              ('b','g','agent','Coder','','',1),('r','g','agent','Reviewer','','',1);
             INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES
              ('m','g','u',NULL,'please help','completed',1),
              ('out','g','a','parent','!review @Reviewer'||char(10)||'!delegate @Coder','streaming',1);
             INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,output_message_id,created_at)
              VALUES('parent','g','m','a',0,'running','out',1);"
        ).unwrap();
        insert_run_event(&conn, "parent", "user_dispatch", "{}").unwrap();
        assert!(finish(&mut conn, "parent").unwrap().unwrap().1);
        let review = tagged(&conn, "review_request");
        (file, conn, review)
    }

    fn tagged(conn: &Connection, role: &str) -> String {
        conn.query_row("SELECT run_id FROM run_events WHERE kind=?1", [role], |r| {
            r.get(0)
        })
        .unwrap()
    }

    fn start(conn: &Connection, id: &str, content: &str) {
        let run = run_by_id(conn, id).unwrap();
        let msg = db::id();
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
             VALUES(?1,'g',?2,?3,?4,'streaming',1)",
             params![msg,run.agent_member_id,id,content],
        ).unwrap();
        conn.execute(
            "UPDATE task_runs SET status='running',output_message_id=?2 WHERE id=?1",
            params![id, msg],
        )
        .unwrap();
    }

    fn retry(conn: &mut Connection, id: &str, agent: Option<&str>) -> AppResult<Option<String>> {
        let action = QueueAction {
            group_id: "g".into(),
            action: "retry".into(),
            run_id: Some(id.into()),
            agent_member_id: agent.map(str::to_owned),
            ..Default::default()
        };
        let tx = conn.transaction().unwrap();
        let result = queue::apply(&tx, &action)?;
        tx.commit().unwrap();
        Ok(result)
    }

    #[test]
    fn manual_verdict_retires_queued_and_failed_reviews() {
        let (_file, conn, review) = fixture();
        assert!(human_review(&conn, "parent", "rejected").unwrap());
        assert_eq!(run_by_id(&conn, &review).unwrap().status, "cancelled");

        let (_file, mut conn, review) = fixture();
        start(&conn, &review, "");
        queue_lifecycle::fail(&mut conn, &review, "offline").unwrap();
        assert_eq!(queue::snapshot(&conn, "g").unwrap().pending.len(), 1);
        assert!(human_review(&conn, "parent", "approved").unwrap());
        assert!(queue::snapshot(&conn, "g").unwrap().pending.is_empty());
        assert!(retry(&mut conn, &review, None).is_err());
        assert_eq!(queue::next(&conn, "g").unwrap().unwrap().1, "b");
    }

    #[test]
    fn late_review_failure_does_not_reopen_a_manual_verdict() {
        let (_file, mut conn, review) = fixture();
        start(&conn, &review, "");
        assert!(human_review(&conn, "parent", "approved").unwrap());
        queue_lifecycle::fail(&mut conn, &review, "late failure").unwrap();
        assert!(queue::snapshot(&conn, "g").unwrap().pending.is_empty());
        assert_eq!(queue::next(&conn, "g").unwrap().unwrap().1, "b");
    }

    #[test]
    fn same_reviewer_retry_requires_parent_still_pending() {
        let (_file, mut conn, review) = fixture();
        start(&conn, &review, "");
        queue_lifecycle::fail(&mut conn, &review, "offline").unwrap();
        db::set_run_review(&conn, "parent", "approved", "completed").unwrap();
        assert!(retry(&mut conn, &review, None).is_err());
        assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 2);
    }

    #[test]
    fn former_reviewer_can_complete_a_reassigned_delegation() {
        let (_file, mut conn, review) = fixture();
        start(&conn, &review, "APPROVED");
        finish(&mut conn, &review).unwrap();
        let original = tagged(&conn, "delegated");
        start(&conn, &original, "");
        queue_lifecycle::fail(&mut conn, &original, "offline").unwrap();
        let replacement = retry(&mut conn, &original, Some("r")).unwrap().unwrap();
        start(&conn, &replacement, "finished the work");
        finish(&mut conn, &replacement).unwrap();
        let next = queue::next(&conn, "g")
            .unwrap()
            .expect("administrator summary");
        assert_eq!(next.0, tagged(&conn, "delegation_summary"));
    }
}
