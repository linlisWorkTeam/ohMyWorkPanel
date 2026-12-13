//! A completed output and the tasks or handoffs it authorizes commit together.
use super::{delegation, handoff, rework};
use crate::db::{self, insert_run_event, now, AppResult};
use crate::message_content::extract_channel_text;
use crate::models::TaskRun;
use rusqlite::{params, Connection, TransactionBehavior};

pub(super) fn run_by_id(conn: &Connection, id: &str) -> AppResult<TaskRun> {
    conn.query_row(
        &format!("{} WHERE id=?1", db::RUN_SELECT),
        [id],
        db::run_from_row,
    )
    .map_err(|e| e.to_string())
}

pub(super) fn final_output(conn: &Connection, run: &TaskRun) -> AppResult<String> {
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
        super::collaboration::unavailable(conn, &run.id)?;
        return Ok(());
    }
    if super::knowledge::marked(conn, &run.id)? {
        super::knowledge::publish(conn, run, output)?;
        return Ok(());
    }
    if super::collaboration::isolated(conn, &run.id)? {
        super::collaboration::publish(conn, run, output)?;
        return Ok(());
    }
    // Both direct success and later human/Agent approval enter here. A
    // workflow owns its downstream actions, including stale or invalid replies.
    if crate::goals::scheduler_adapter::publish(conn, run, output)?
        || crate::workflow::precheck::publish(conn, run, output)?
        || crate::workflow::wave::publish(conn, run, output)?
        || super::knowledge::publish(conn, run, output)?
        || crate::goals::scheduler_adapter::intervention::publish(conn, run, output)?
        || handoff::workflow_control(output)
    {
        return Ok(());
    }
    if super::collaboration::control(output) {
        super::collaboration::publish(conn, run, output)?;
        return Ok(());
    }
    if crate::workflow::ask::publish(conn, run, output)?
        || super::git_actions::publish(conn, run, output)?
    {
        return Ok(());
    }
    let depth = db::get_settings_from(conn)?.max_delegation_depth;
    handoff::record(conn, run, output)?;
    delegation::on_completed(conn, run, output, depth)
}

pub(super) fn decide(
    conn: &Connection,
    id: &str,
    decision: &str,
    reviewer: &str,
) -> AppResult<bool> {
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
    if decision == "rejected"
        && crate::goals::scheduler_adapter::fail(conn, id, "本轮审查未通过，请核实后继续。")?
    {
        super::review_context::release(conn, id)?;
    }
    if decision == "rejected" && super::knowledge::marked(conn, id)? {
        super::knowledge::rejected(conn, &run_by_id(conn, id)?)?;
    }
    if decision == "rejected" && reviewer == "human" {
        super::collaboration::unavailable(conn, id)?;
        let reason = "人工审查未通过，请处理后继续。";
        crate::workflow::wave::abandon(conn, id, reason)?;
        crate::workflow::precheck::abandon(conn, id, reason)?;
    }
    if decision == "approved" || reviewer == "human" {
        super::review_context::release(conn, id)?;
    }
    // Snapshot a final Wave only after retiring the superseded review.
    // Otherwise its later cancellation instantly invalidates the new report.
    if reviewer == "human" {
        retire_reviews(conn, id)?;
    }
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
    decide(conn, id, decision, "human")
}

fn retire_reviews(conn: &Connection, id: &str) -> AppResult<()> {
    // Retire only review requests, never a delegation assigned to the same
    // person. An in-flight reviewer keeps its execution slot until it exits.
    // Resolving it now prevents a late failure or restart from pausing the group.
    let mut stmt = conn
        .prepare(
            "SELECT r.id,r.status FROM task_runs r JOIN task_runs p ON p.id=r.parent_run_id
         WHERE p.id=?1 AND r.group_id=p.group_id AND r.root_message_id=p.output_message_id
           AND r.status IN ('queued','running','failed','cancelled','interrupted')
           AND EXISTS(SELECT 1 FROM run_events WHERE run_id=r.id AND kind IN ('review_request','review_decision'))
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
            if db::is_review_decision(conn, &review)? {
                continue; // Cancellation already resolved this administrator decision.
            }
        }
        insert_run_event(
            conn,
            &review,
            "queue_resolved",
            r#"{"action":"human_review"}"#,
        )?;
    }
    Ok(())
}

pub(crate) fn finish(conn: &mut Connection, id: &str) -> AppResult<Option<(String, bool)>> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let mut run = run_by_id(&tx, id)?;
    if run.status != "running" {
        return Ok(None);
    }
    if crate::marketing::retirement::intercept(&tx, &run.group_id, id)?
        || !crate::goals::scheduler_adapter::ready(&tx, id)?
    {
        super::retirement::settle(&tx, &run.group_id)?;
        tx.commit().map_err(|e| e.to_string())?;
        return Ok(None);
    }
    let output_id = run.output_message_id.clone().ok_or("任务缺少输出消息。")?;
    let output = final_output(&tx, &run)?;
    let stopped = terminated(&tx, &run)?;
    let decision = db::is_review_decision(&tx, id)?;
    let knowledge = super::knowledge::marked(&tx, id)? || super::knowledge::control(&output);
    let planning = !knowledge && crate::workflow::ask::reserved(&tx, &run, &output)?;
    let step = super::conversation::workflow_step(&tx, id)?;
    let workflow_command =
        knowledge || handoff::workflow_control(&output) || crate::goals::changes::control(&output);
    let collaboration =
        super::collaboration::isolated(&tx, id)? || super::collaboration::control(&output);
    if decision {
        if !stopped {
            rework::finish_decision(&tx, &run, &output)?;
        }
        tx.execute(
            "UPDATE messages SET content=?2 WHERE id=?1",
            params![output_id, rework::PUBLIC_DECISION],
        )
        .map_err(|e| e.to_string())?;
    } else if !collaboration
        && !planning
        && !workflow_command
        && !crate::goals::scheduler_adapter::related(&tx, id)?
        && !crate::workflow::precheck::marked(&tx, id)?
    {
        super::delivery::report(&tx, &run, &output)?;
    }
    // Keep earlier appends in history. A worker that can no longer receive
    // new work must still be able to commit its current answer.
    let continuing = !decision
        && !stopped
        && super::continuation::needs_next(&tx, id)?
        && super::rules::assignable(&tx, &run.group_id, &run.agent_member_id)?;
    let is_review = decision || (!stopped && !continuing && rework::is_review(&tx, id)?);
    let mut manual = None;
    let reviewer = if is_review || stopped || continuing {
        None
    } else {
        match super::rules::review(&tx, &run)? {
            super::rules::Review::None if collaboration || (workflow_command && !step) => None,
            super::rules::Review::None => {
                let reviewer = delegation::reviewer(&tx, &run, &output)?;
                if step
                    && reviewer.is_none()
                    && handoff::command_lines(&output, "!review @").any(|(_, name)| name.is_some())
                {
                    manual = Some("没有可独立审查本轮任务的指定成员，请人工处理。".to_string());
                }
                match reviewer {
                    Some(member) if !super::rules::can_receive(&tx, &member)? => {
                        manual = Some("指定的审查人已不可用，需要人工审查。".into());
                        None
                    }
                    other => other,
                }
            }
            super::rules::Review::Agent(id) => Some(id),
            super::rules::Review::Human(reason) => {
                manual = Some(reason);
                None
            }
        }
    };
    let pending = reviewer.is_some() || manual.is_some();
    if !pending && !is_review {
        super::review_context::discard(&tx, id)?;
    }
    let status = if pending {
        "awaiting_review"
    } else {
        "completed"
    };
    // Never convert an empty workflow delivery to a display placeholder. A
    // later review reloads this very row and must still see an empty result.
    tx.execute(
        "UPDATE messages SET content=CASE WHEN NOT ?2 AND length(content)=0 THEN '已完成。' ELSE content END,status='completed' WHERE id=?1",
        params![output_id,step],
    ).map_err(|e|e.to_string())?;
    tx.execute(
        "UPDATE task_runs SET status=?1,completed_at=?2,review_status=?3,reviewer_member_id=?4,error_message=?6 WHERE id=?5",
        params![status,now(),pending.then_some("pending"),reviewer,id,manual],
    ).map_err(|e|e.to_string())?;
    if !is_review && !continuing && !stopped && !planning && !step && !workflow_command {
        crate::workflow::suggestions::record(&tx, &run, &output)?;
    }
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
        } else if is_review && !decision {
            // The review must be final before its parent's approval may
            // take a delivery snapshot in the same transaction.
            rework::review_parent(&tx, &run, &output)?;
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
    super::retirement::settle(&tx, &run.group_id)?;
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

    fn count(conn: &Connection, kind: &str) -> usize {
        conn.query_row(
            "SELECT count(*) FROM run_events WHERE kind=?1",
            [kind],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn ambiguous_verdict_requires_a_human_and_does_not_publish() {
        for response in [
            "NOT APPROVED\n```\nAPPROVED\n```",
            "APPROVED\nCHANGES_REQUESTED: fix it",
            "CHANGES_REQUESTED: ",
            "CHANGES_REQUESTED: x\nCHANGES_REQUESTED: y",
            "CHANGES_REQUESTED: !handoff private",
            "APPROVED\nNOT APPROVED: missing input",
            "no verdict",
        ] {
            let (_file, mut conn, review) = fixture();
            start(&conn, &review, response);
            finish(&mut conn, &review).unwrap();
            let parent = run_by_id(&conn, "parent").unwrap();
            assert_eq!(parent.status, "awaiting_review", "{response}");
            assert_eq!(parent.review_status.as_deref(), Some("pending"));
            assert!(parent.reviewer_member_id.is_none());
            assert!(parent.error_message.unwrap().contains("人工"));
            assert_eq!(
                count(&conn, "delegated") + count(&conn, "review_decision"),
                0
            );
            assert!(human_review(&conn, "parent", "approved").unwrap());
            assert!(!human_review(&conn, "parent", "approved").unwrap());
            assert_eq!(count(&conn, "delegated"), 1);
        }
    }

    #[test]
    fn older_task_without_frozen_context_escalates_to_human() {
        let (_file, mut conn, review) = fixture();
        start(&conn, &review, "CHANGES_REQUESTED: fix missing test");
        finish(&mut conn, &review).unwrap();
        let parent = run_by_id(&conn, "parent").unwrap();
        assert_eq!(parent.review_status.as_deref(), Some("pending"));
        assert!(parent.error_message.unwrap().contains("上下文"));
        assert_eq!(count(&conn, "review_decision"), 0);
    }

    const REQUEST: &str = "CHANGES_REQUESTED: add regression test";
    const REWORK: &str = r#"!rework {"action":"rework","feedback":"verify edge cases"}"#;

    fn reviewed() -> (tempfile::NamedTempFile, Connection, String) {
        let (file, conn, review) = fixture();
        let run = run_by_id(&conn, "parent").unwrap();
        crate::groups::review_context::capture(&conn, &run, "original", "history", "experience")
            .unwrap();
        conn.execute("UPDATE messages SET content='visible result'||char(10)||'!review @Reviewer'||char(10)||'!handoff private' WHERE id='out'",[]).unwrap();
        (file, conn, review)
    }

    fn reject(conn: &mut Connection, review: &str) -> String {
        start(conn, review, REQUEST);
        finish(conn, review).unwrap();
        let (id, _) = queue::next(conn, "g")
            .unwrap()
            .expect("administrator decision");
        assert!(
            crate::groups::rework::decision_prompt(conn, &run_by_id(conn, &id).unwrap())
                .unwrap()
                .unwrap()
                .contains("add regression test")
        );
        id
    }

    #[test]
    fn unavailable_rework_never_erases_a_rejection_or_starts_another_round() {
        for phase in ["before_decision", "before_rework"] {
            let (_file, mut c, review) = reviewed();
            let (id, text) = if phase == "before_decision" {
                (review, REQUEST)
            } else {
                (reject(&mut c, &review), REWORK)
            };
            start(&c, &id, text);
            c.execute("INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES('a','mock','unavailable',1)",[]).unwrap();
            finish(&mut c, &id).unwrap().unwrap();
            let parent = run_by_id(&c, "parent").unwrap();
            assert_eq!(parent.status, "awaiting_review");
            assert!(parent.reviewer_member_id.is_none());
            assert!(parent.error_message.unwrap().contains("人工"));
            assert_eq!(count(&c, "review_rework"), 0);
            assert!(queue::next(&c, "g").unwrap().is_none());
            assert!(human_review(&c, "parent", "rejected").unwrap());
        }
    }

    fn decide_rework(conn: &mut Connection, decision: &str) -> TaskRun {
        start(conn, decision, REWORK);
        finish(conn, decision).unwrap();
        let child = run_by_id(conn, decision).unwrap();
        assert_eq!(
            final_output(conn, &child).unwrap(),
            "管理员已提交审查处理决定。"
        );
        let (id, _) = queue::next(conn, "g").unwrap().expect("new attempt");
        run_by_id(conn, &id).unwrap()
    }

    #[test]
    fn review_snapshot_follows_retry_but_is_released_when_work_is_abandoned() {
        use crate::groups::review_context::saved;
        for action in ["cancel", "clear", "skip", "terminate", "cancel_conflict"] {
            let (_file, mut conn, review) = reviewed();
            let decision = reject(&mut conn, &review);
            let next = decide_rework(&mut conn, &decision);
            let original = run_by_id(&conn, "parent").unwrap();
            if matches!(action, "skip" | "terminate") {
                start(&conn, &next.id, "working");
                queue_lifecycle::fail(&mut conn, &next.id, "stopped").unwrap();
            }
            if action == "cancel_conflict" {
                conn.execute(
                    "UPDATE members SET auth_user_id='seed-user-root' WHERE id='u'",
                    [],
                )
                .unwrap();
                crate::groups::rules::save(
                    &conn,
                    None,
                    &crate::groups::rules::RuleConfig {
                        group_id: "g".into(),
                        conflict_keywords: vec!["please".into()],
                        ..Default::default()
                    },
                )
                .unwrap();
                assert!(!crate::groups::rule_conflicts::prepare(&conn, "g", &next.id).unwrap());
            }
            assert!(saved(&conn, &original).unwrap());
            crate::groups::queue_access::act(
                &mut conn,
                None,
                &QueueAction {
                    group_id: "g".into(),
                    run_id: Some(next.id),
                    action: action.into(),
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(
                !saved(&conn, &original).unwrap(),
                "{action} retained the original snapshot"
            );
        }
    }

    #[test]
    fn review_rework_is_limited_per_chain_and_reuses_only_visible_context() {
        let (_file, mut conn, mut review) = reviewed();
        let mut last = "parent".to_string();
        for attempt in 1..=3 {
            let decision = reject(&mut conn, &review);
            let next = decide_rework(&mut conn, &decision);
            assert_eq!(run_by_id(&conn, &last).unwrap().status, "changes_requested");
            let ctx = crate::groups::rework::context(&conn, &next)
                .unwrap()
                .unwrap();
            assert_eq!(ctx.original_id, "parent");
            assert_eq!(ctx.reviewer_id, "r");
            assert!(
                ctx.feedback.contains("visible result")
                    && ctx.feedback.contains("add regression test")
                    && ctx.feedback.contains("verify edge cases")
            );
            assert!(!ctx.feedback.contains('!') && !ctx.feedback.contains("private"));
            assert_eq!(next.agent_member_id, "a");
            assert_eq!(count(&conn, "review_rework"), attempt);
            start(&conn, &next.id, "visible result\n!delegate @Coder");
            assert!(finish(&mut conn, &next.id).unwrap().unwrap().1);
            assert_eq!(count(&conn, "delegated"), 0);
            last = next.id;
            review = queue::next(&conn, "g").unwrap().unwrap().0;
        }
        start(&conn, &review, REQUEST);
        finish(&mut conn, &review).unwrap();
        let parent = run_by_id(&conn, &last).unwrap();
        assert_eq!(parent.status, "awaiting_review");
        assert!(parent.error_message.unwrap().contains("3"));
        assert_eq!(count(&conn, "review_decision"), 3);
        assert_eq!(queue::next(&conn, "g").unwrap(), None);
        assert!(human_review(&conn, &last, "approved").unwrap());
        assert_eq!(count(&conn, "delegated"), 1);
    }

    #[test]
    fn changed_assignee_loses_access_but_must_still_pass_independent_review() {
        let (_file, mut conn, review) = reviewed();
        let decision = reject(&mut conn, &review);
        let work = decide_rework(&mut conn, &decision);
        let (retry, _) = db::retry_run_in_tx(&conn, &work.id).unwrap().unwrap();
        let retried = run_by_id(&conn, &retry).unwrap();
        assert_eq!(
            crate::groups::rework::context(&conn, &retried)
                .unwrap()
                .unwrap()
                .original_id,
            "parent"
        );
        conn.execute(
            "UPDATE task_runs SET agent_member_id='r' WHERE id=?1",
            [&retry],
        )
        .unwrap();
        let changed = run_by_id(&conn, &retry).unwrap();
        let ctx = crate::groups::rework::context(&conn, &changed)
            .unwrap()
            .unwrap();
        assert_eq!(ctx.original_id, retry);
        assert!(ctx.feedback.is_empty());
        let state = db::group_state(&conn, "g").unwrap();
        let cards = serde_json::to_value(&state.reworks).unwrap();
        assert_eq!(cards[&retry]["round"], 1);
        assert_eq!(cards[&retry]["feedback"], "");
        assert_eq!(cards[&retry]["requesterMemberId"], "u");
        assert!(matches!(
            crate::groups::rules::review(&conn, &changed).unwrap(),
            crate::groups::rules::Review::Human(_)
        ));
        // Reassignment can meet a rule conflict before its first actual run.
        // The first executed retry must create the new member's own snapshot.
        let (fresh, _) = db::retry_run_in_tx(&conn, &retry).unwrap().unwrap();
        db::insert_run_event(&conn, &fresh, "rule_revised", "{}").unwrap();
        let replacement = run_by_id(&conn, &fresh).unwrap();
        let ctx = crate::groups::rework::context(&conn, &replacement)
            .unwrap()
            .unwrap();
        assert_eq!(ctx.original_id, fresh);
        assert!(ctx.feedback.is_empty());
        start(&conn, &fresh, "replacement");
        crate::groups::review_context::capture(
            &conn,
            &run_by_id(&conn, &fresh).unwrap(),
            "new",
            "new",
            "new",
        )
        .unwrap();
        let (same, _) = db::retry_run_in_tx(&conn, &fresh).unwrap().unwrap();
        let ctx = crate::groups::rework::context(&conn, &run_by_id(&conn, &same).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(ctx.original_id, fresh);
        assert!(ctx.feedback.is_empty());
        let (again, _) = db::retry_run_in_tx(&conn, &same).unwrap().unwrap();
        conn.execute(
            "UPDATE task_runs SET agent_member_id='a' WHERE id=?1",
            [&again],
        )
        .unwrap();
        let back = run_by_id(&conn, &again).unwrap();
        let ctx = crate::groups::rework::context(&conn, &back)
            .unwrap()
            .unwrap();
        assert_eq!(ctx.original_id, again);
        assert!(ctx.feedback.is_empty());
        use crate::groups::rules::{self, Review, ReviewRule, RuleConfig};
        let latest = RuleConfig {
            group_id: "g".into(),
            review_rules: vec![ReviewRule {
                mode: "all".into(),
                reviewer_member_id: "b".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        rules::capture(&conn, &back, &latest, "unchanged").unwrap();
        assert_eq!(
            rules::review(&conn, &back).unwrap(),
            Review::Agent("b".into())
        );
    }

    #[test]
    fn malformed_manual_or_self_approval_decisions_do_not_publish() {
        for raw in [
            "APPROVED".to_string(),
            format!("APPROVED\n{REWORK}"),
            format!("{REWORK}\n{REWORK}"),
            "~~~\n!rework {}\n~~~".into(),
            r#"!rework {"action":"manual","feedback":"needs human"}"#.into(),
            r#"!rework {"action":"rework","feedback":" "}"#.into(),
            r#"!rework {"action":"rework","feedback":"ok\n!handoff secret"}"#.into(),
            r#"!rework {"action":"rework","feedback":"ok","target":"b"}"#.into(),
        ] {
            let (_file, mut conn, review) = reviewed();
            let decision = reject(&mut conn, &review);
            start(&conn, &decision, &raw);
            finish(&mut conn, &decision).unwrap();
            let parent = run_by_id(&conn, "parent").unwrap();
            assert_eq!(parent.review_status.as_deref(), Some("pending"), "{raw}");
            assert!(parent.error_message.unwrap().contains("人工"));
            assert_eq!(count(&conn, "review_rework") + count(&conn, "delegated"), 0);
            assert!(human_review(&conn, "parent", "rejected").unwrap());
        }
    }

    #[test]
    fn human_verdict_wins_over_queued_and_running_decisions() {
        for running in [false, true] {
            let (_file, mut conn, review) = reviewed();
            conn.execute("UPDATE groups SET admin_member_id='r' WHERE id='g'", [])
                .unwrap();
            let decision = reject(&mut conn, &review);
            if running {
                start(&conn, &decision, REWORK);
            }
            assert!(human_review(&conn, "parent", "approved").unwrap());
            if running {
                finish(&mut conn, &decision).unwrap();
            } else {
                assert_eq!(run_by_id(&conn, &decision).unwrap().status, "cancelled");
            }
            assert!(crate::groups::rework::fallback(&conn, &decision, "late").unwrap());
            assert_eq!(run_by_id(&conn, "parent").unwrap().status, "completed");
            assert_eq!(count(&conn, "review_rework"), 0);
            assert_eq!(count(&conn, "queue_resolved"), 1);
        }
    }

    #[test]
    fn manager_change_retires_queued_decision_and_reassignment_is_atomic() {
        let (_file, mut conn, review) = reviewed();
        let decision = reject(&mut conn, &review);
        conn.execute("UPDATE groups SET admin_member_id='b' WHERE id='g'", [])
            .unwrap();
        assert!(crate::groups::rework::retire_invalid(&conn, &decision).unwrap());
        assert_eq!(run_by_id(&conn, &decision).unwrap().status, "cancelled");
        assert!(run_by_id(&conn, "parent")
            .unwrap()
            .error_message
            .unwrap()
            .contains("人工"));
        let (_file, mut conn, review) = reviewed();
        let decision = reject(&mut conn, &review);
        start(&conn, &decision, REWORK);
        conn.execute_batch("CREATE TRIGGER reject_attempt BEFORE INSERT ON run_events WHEN NEW.kind='review_rework'
            BEGIN SELECT RAISE(ABORT,'test failure'); END;").unwrap();
        assert!(finish(&mut conn, &decision).is_err());
        assert_eq!(run_by_id(&conn, &decision).unwrap().status, "running");
        assert_eq!(
            run_by_id(&conn, "parent").unwrap().status,
            "awaiting_review"
        );
        assert_eq!(count(&conn, "retry_of"), 0);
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
