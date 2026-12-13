//! Explicit delegation and a single administrator summary for one user-dispatched task tree.
pub(crate) mod projection;
use super::handoff;
use crate::{
    db::{self, AppResult},
    message_content::extract_channel_text,
    models::TaskRun,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashSet;

fn marked(conn: &Connection, id: &str, kind: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind=?2)",
        params![id, kind],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

// Bind every supplied identity to the stored task, including the group
// and upstream output. A run id alone is not authorization to read a tree.
fn current_task(conn: &Connection, run: &TaskRun, requesting_review: bool) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_runs t JOIN members a
         ON a.id=t.agent_member_id AND a.group_id=t.group_id
         WHERE t.id=?1 AND t.group_id=?2 AND t.agent_member_id=?3 AND t.root_message_id=?4
           AND a.kind IN ('agent','chatbot') AND a.is_active=1 AND a.roster_hidden=0
           AND t.parent_run_id IS ?5 AND t.depth=?6 AND (?7=0 OR t.status IN ('queued','running')))",
        params![
            run.id,
            run.group_id,
            run.agent_member_id,
            run.root_message_id,
            run.parent_run_id,
            run.depth,
            requesting_review
        ],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

// Only user tasks and their explicit delegates participate. Review runs,
// workflow runs and summaries cannot turn copied instructions into new work.
pub(crate) fn reviewer(
    conn: &Connection,
    run: &TaskRun,
    final_text: &str,
) -> AppResult<Option<String>> {
    let mut names = handoff::command_lines(final_text, "!review @")
        .filter_map(|(_, name)| name)
        .peekable();
    if names.peek().is_none() || !current_task(conn, run, true)? {
        return Ok(None);
    }
    let Some(root) = origin(conn, run)? else {
        return Ok(None);
    };
    if !tree(conn, &run.group_id, &root)?
        .iter()
        .any(|n| n.id == run.id)
    {
        return Ok(None);
    }
    for name in names {
        if let Some(id) = handoff::target(conn, &run.group_id, name)? {
            if id != run.agent_member_id {
                return Ok(Some(id));
            }
        }
    }
    Ok(None)
}

struct Node {
    id: String,
    agent: String,
    name: String,
    output_id: Option<String>,
    reviewer: Option<String>,
    result: Option<String>,
}

// Only a retry_of edge replaces a prior attempt. A replacement agent
// may already have a separate assignment with the same parent.
fn tree(conn: &Connection, group: &str, origin: &str) -> AppResult<Vec<Node>> {
    let sql = "WITH RECURSIVE replaced(id) AS (
           SELECT prior.id FROM run_events e JOIN task_runs retry ON retry.id=e.run_id
           JOIN task_runs prior ON prior.id=CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.runId') END
           WHERE e.kind='retry_of' AND retry.group_id=?1 AND prior.group_id=retry.group_id
             AND prior.root_message_id=retry.root_message_id AND prior.parent_run_id IS retry.parent_run_id
             AND prior.rowid<retry.rowid
         ), branch(id,output,depth) AS (
           SELECT t.id,t.output_message_id,t.depth FROM task_runs t
           JOIN messages u ON u.id=t.root_message_id AND u.group_id=t.group_id
           JOIN members sender ON sender.id=u.sender_member_id AND sender.group_id=t.group_id
           WHERE t.group_id=?1 AND t.id=?2 AND t.depth=0 AND t.parent_run_id IS NULL
             AND u.status='completed' AND sender.kind='user'
             AND EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='user_dispatch')
             AND t.id NOT IN (SELECT id FROM replaced)
           UNION ALL
           SELECT t.id,t.output_message_id,t.depth FROM branch b JOIN task_runs t
             ON t.parent_run_id=b.id AND t.root_message_id=b.output AND t.depth=b.depth+1
           WHERE t.group_id=?1 AND EXISTS(
             SELECT 1 FROM run_events WHERE run_id=t.id AND kind='delegated')
             AND t.id NOT IN (SELECT id FROM replaced)
         )
         SELECT t.id,t.agent_member_id,s.display_name,t.output_message_id,t.reviewer_member_id,
                CASE WHEN t.status='completed' AND COALESCE(t.review_status,'approved')='approved'
                     THEN m.content END
         FROM branch b JOIN task_runs t ON t.id=b.id
         JOIN members s ON s.id=t.agent_member_id AND s.group_id=t.group_id
         LEFT JOIN messages m ON m.id=b.output AND m.group_id=t.group_id
           AND m.parent_run_id=t.id AND m.sender_member_id=s.id AND m.status='completed'
         ORDER BY t.depth,t.rowid";
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let nodes = stmt
        .query_map(params![group, origin], |r| {
            let content: Option<String> = r.get(5)?;
            Ok(Node {
                id: r.get(0)?,
                agent: r.get(1)?,
                name: r.get(2)?,
                output_id: r.get(3)?,
                reviewer: r.get(4)?,
                result: content.map(|s| handoff::visible_text(&extract_channel_text(&s, "final"))),
            })
        })
        .map_err(|e| e.to_string())?;
    nodes
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

fn admin(conn: &Connection, group: &str) -> AppResult<Option<String>> {
    conn.query_row(
        "SELECT s.id FROM groups g JOIN members s ON s.id=g.admin_member_id AND s.group_id=g.id
         LEFT JOIN agent_profiles p ON p.member_id=s.id
         WHERE g.id=?1 AND s.kind='agent' AND s.is_active=1 AND s.roster_hidden=0
           AND COALESCE(p.system_locked,0)=0",
        [group],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn origin(conn: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    if marked(conn, &run.id, "user_dispatch")? {
        return Ok(Some(run.id.clone()));
    }
    conn.query_row(
        "SELECT CASE WHEN json_valid(payload) THEN json_extract(payload,'$.userRunId') END FROM run_events
         WHERE run_id=?1 AND kind='delegated'",
        [&run.id],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn ready(nodes: &[Node]) -> bool {
    nodes.len() > 1
        && nodes
            .iter()
            .all(|n| n.result.as_ref().is_some_and(|s| !s.trim().is_empty()))
}

// Called inside the completion transaction, after approval if a review was requested.
pub(crate) fn on_completed(
    conn: &Connection,
    run: &TaskRun,
    final_text: &str,
    max_depth: i64,
) -> AppResult<()> {
    let names: Vec<_> = handoff::command_lines(final_text, "!delegate @")
        .filter_map(|(_, name)| name)
        .collect();
    if names.is_empty() && run.parent_run_id.is_none() {
        return Ok(());
    }
    let Some(root_id) = origin(conn, run)? else {
        return Ok(());
    };
    if !current_task(conn, run, false)? {
        return Ok(());
    }
    let nodes = tree(conn, &run.group_id, &root_id)?;
    let Some(current) = nodes
        .iter()
        .find(|n| n.id == run.id && n.agent == run.agent_member_id)
    else {
        return Ok(());
    };
    let Some(output) = current.output_id.as_deref() else {
        return Ok(());
    };
    let visible = handoff::visible_text(final_text);
    if current.result.as_deref().map(str::trim) != Some(visible.trim())
        || marked(conn, &run.id, "delegation_checked")?
    {
        return Ok(());
    }
    db::insert_run_event(conn, &run.id, "delegation_checked", "{}")?;
    let mut created = false;
    if run.depth < max_depth && !names.is_empty() {
        let mut assigned: HashSet<_> = nodes.iter().map(|n| n.agent.clone()).collect();
        let mut stmt = conn
            .prepare(
                "SELECT t.agent_member_id FROM task_runs t JOIN run_events e ON e.run_id=t.id
             WHERE e.kind='user_dispatch' AND t.group_id=?1 AND t.root_message_id=(
               SELECT root_message_id FROM task_runs WHERE id=?2 AND group_id=?1)",
            )
            .map_err(|e| e.to_string())?;
        let selected = stmt
            .query_map(params![run.group_id, root_id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        for id in selected {
            assigned.insert(id.map_err(|e| e.to_string())?);
        }
        // Validate the full batch before creating a mention or child run.
        // A worker becoming unavailable must not roll back the original reply.
        let mut recipients = Vec::new();
        for name in names {
            let Some(agent) = handoff::target(conn, &run.group_id, name)? else {
                continue;
            };
            if !assigned.insert(agent.clone()) || current.reviewer.as_ref() == Some(&agent) {
                continue;
            }
            if !super::rules::can_receive(conn, &agent)? {
                return db::insert_run_event(
                    conn,
                    &run.id,
                    "delegation_unavailable",
                    db::UNAVAILABLE,
                );
            }
            recipients.push(agent);
        }
        for agent in recipients {
            conn.execute(
                "INSERT OR IGNORE INTO mentions(message_id,member_id) VALUES(?1,?2)",
                params![output, agent],
            )
            .map_err(|e| e.to_string())?;
            let id = db::create_task_run(
                conn,
                &run.group_id,
                output,
                &agent,
                Some(&run.id),
                run.depth + 1,
            )?;
            db::insert_run_event(
                conn,
                &id,
                "delegated",
                &serde_json::json!({"userRunId":root_id}).to_string(),
            )?;
            created = true;
        }
    }
    if created || !ready(&nodes) {
        return Ok(());
    }
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM task_runs t JOIN run_events e ON e.run_id=t.id
         WHERE t.group_id=?1 AND t.parent_run_id=?2 AND e.kind='delegation_summary')",
            params![run.group_id, root_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if !exists {
        if let (Some(agent), Some(output)) =
            (admin(conn, &run.group_id)?, nodes[0].output_id.as_deref())
        {
            if !super::rules::assignable(conn, &run.group_id, &agent)? {
                return db::insert_run_event(
                    conn,
                    &run.id,
                    "delegation_unavailable",
                    db::UNAVAILABLE,
                );
            }
            let id = db::create_task_run(conn, &run.group_id, output, &agent, Some(&root_id), 1)?;
            db::insert_run_event(conn, &id, "delegation_summary", "{}")?;
        }
    }
    Ok(())
}

pub(crate) fn summary_input(conn: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    if !marked(conn, &run.id, "delegation_summary")? {
        return Ok(None);
    }
    if !current_task(conn, run, false)? {
        return Err("汇总任务与群不匹配。".into());
    }
    let parent = run.parent_run_id.as_deref().ok_or("缺少委派来源。")?;
    let nodes = tree(conn, &run.group_id, parent)?;
    if !ready(&nodes)
        || nodes[0].output_id.as_ref() != Some(&run.root_message_id)
        || admin(conn, &run.group_id)?.as_ref() != Some(&run.agent_member_id)
    {
        return Err("委派结果或群管理员发生变化，无法汇总。".into());
    }
    // Split the root prompt budget among all recipients so a long first
    // result cannot hide the remaining team members from the administrator.
    let mut text = String::from(
        "请以群管理员身份汇总以下已完成的委派结果，说明结论、验证和遗留问题。请勿再次委派。\n",
    );
    let budget = 7600 / (nodes.len() - 1);
    for child in &nodes[1..] {
        let name: String = child.name.chars().take(48).collect();
        let result = child.result.as_deref().unwrap_or_default();
        let limit = budget.saturating_sub(name.chars().count() + 8);
        text.push_str(&format!("\n【{name}】\n"));
        text.extend(result.chars().take(limit));
        if result.chars().nth(limit).is_some() {
            text.push('…');
        }
    }
    Ok(Some(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::NamedTempFile, Connection, TaskRun) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
              VALUES('g','G','','u','a',1),('x','X','','v','other',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
              ('u','g','user','User','','',1),('a','g','agent','Admin','','',1),
              ('b','g','agent','Code','','',1),('c','g','agent','Code Plus','','',1),
              ('d','g','agent','Tester','','',1),('e','g','agent','Review','','',1),
              ('v','x','user','V','','',1),('other','x','agent','Foreign','','',1);
             INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
              VALUES('m','g','u','please help','completed',1);"
        ).unwrap();
        let root = dispatch(&conn, "a");
        (file, conn, root)
    }

    fn dispatch(conn: &Connection, agent: &str) -> TaskRun {
        let id = db::create_task_run(conn, "g", "m", agent, None, 0).unwrap();
        db::insert_run_event(conn, &id, "user_dispatch", "{}").unwrap();
        get(conn, &id)
    }

    fn get(conn: &Connection, id: &str) -> TaskRun {
        conn.query_row(
            &format!("{} WHERE id=?1", db::RUN_SELECT),
            [id],
            db::run_from_row,
        )
        .unwrap()
    }

    fn tagged(conn: &Connection, event: &str) -> Vec<TaskRun> {
        let mut stmt = conn
            .prepare(&format!(
                "{} WHERE id IN (SELECT run_id FROM run_events WHERE kind=?1) ORDER BY rowid",
                db::RUN_SELECT
            ))
            .unwrap();
        let rows = stmt.query_map([event], db::run_from_row).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    fn finish(conn: &Connection, run: &TaskRun, text: &str) -> TaskRun {
        let out = db::id();
        let content = serde_json::json!({"v":1,"parts":[
            {"channel":"thinking","text":"private\n!delegate @Review"},
            {"channel":"final","text":text}
        ]})
        .to_string();
        conn.execute(
            "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
             VALUES(?1,?2,?3,?4,?5,'completed',1)",
            params![out,run.group_id,run.agent_member_id,run.id,content]
        ).unwrap();
        conn.execute(
            "UPDATE task_runs SET status='completed',output_message_id=?2 WHERE id=?1",
            params![run.id, out],
        )
        .unwrap();
        get(conn, &run.id)
    }

    #[test]
    fn directives_are_explicit_group_bound_and_replay_safe() {
        let (_file, conn, root) = fixture();
        dispatch(&conn, "b");
        let text =
            "@Code Plus is available\n!delegate @Admin\n!delegate @Foreign\n!delegate @Code\n\
            ~~~rust\n!delegate @Tester\n~~~\n```text\n!review @Tester\n```\n\
            !delegate @Tester please\n!delegate @Code Plus\n!delegate @Code Plus\n!review @Review";
        assert_eq!(reviewer(&conn, &root, text).unwrap().as_deref(), Some("e"));
        let root = finish(&conn, &root, text);
        conn.execute(
            "UPDATE task_runs SET review_status='approved',reviewer_member_id='e' WHERE id=?1",
            [&root.id],
        )
        .unwrap();
        for _ in 0..2 {
            on_completed(&conn, &root, text, 3).unwrap();
        }
        let children = tagged(&conn, "delegated");
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].agent_member_id, "c");
        assert_eq!(children[0].parent_run_id.as_ref(), Some(&root.id));
        assert_eq!(
            Some(&children[0].root_message_id),
            root.output_message_id.as_ref()
        );
        assert!(tagged(&conn, "delegation_summary").is_empty());
        let child = finish(
            &conn,
            &children[0],
            "!delegate @Admin\n!delegate @Code\n!delegate @Code Plus",
        );
        on_completed(
            &conn,
            &child,
            "!delegate @Admin\n!delegate @Code\n!delegate @Code Plus",
            3,
        )
        .unwrap();
        assert_eq!(tagged(&conn, "delegated").len(), 1);
        assert_eq!(tagged(&conn, "delegation_summary").len(), 1);
    }

    #[test]
    fn summary_waits_for_latest_approved_results_and_cannot_delegate() {
        let (_file, conn, root) = fixture();
        let text = "!delegate @Code Plus\n!delegate @Code";
        let root = finish(&conn, &root, text);
        on_completed(&conn, &root, text, 3).unwrap();
        let children = tagged(&conn, "delegated");
        assert_eq!(children.len(), 2);
        assert_eq!(children[0].agent_member_id, "c");
        let failed = finish(&conn, &children[0], "obsolete");
        conn.execute(
            "UPDATE task_runs SET status='changes_requested',review_status='rejected' WHERE id=?1",
            [&failed.id],
        )
        .unwrap();
        let b = finish(&conn, &children[1], "B result");
        on_completed(&conn, &b, "B result", 3).unwrap();
        assert!(tagged(&conn, "delegation_summary").is_empty());
        let (retry, _) = db::retry_run(&conn, &failed.id).unwrap().unwrap();
        let c = finish(&conn, &get(&conn, &retry), "C result");
        conn.execute(
            "UPDATE task_runs SET status='awaiting_review',review_status='pending' WHERE id=?1",
            [&c.id],
        )
        .unwrap();
        on_completed(&conn, &c, "C result", 3).unwrap();
        assert!(tagged(&conn, "delegation_summary").is_empty());
        conn.execute(
            "UPDATE task_runs SET status='completed',review_status='approved' WHERE id=?1",
            [&c.id],
        )
        .unwrap();
        for _ in 0..2 {
            on_completed(&conn, &c, "C result", 3).unwrap();
        }
        let summaries = tagged(&conn, "delegation_summary");
        assert_eq!(summaries.len(), 1);
        let summary = &summaries[0];
        assert_eq!(summary.agent_member_id, "a");
        let prompt = summary_input(&conn, summary).unwrap().unwrap();
        for visible in ["B result", "C result"] {
            assert!(prompt.contains(visible));
        }
        for hidden in ["obsolete", "private", "!delegate"] {
            assert!(!prompt.contains(hidden));
        }
        assert!(summary_input(&conn, &b).unwrap().is_none());
        assert!(reviewer(&conn, summary, "!review @Review")
            .unwrap()
            .is_none());
        let summary = finish(&conn, summary, "!delegate @Tester");
        on_completed(&conn, &summary, "!delegate @Tester", 3).unwrap();
        assert_eq!(tagged(&conn, "delegation_summary").len(), 1);
        assert_eq!(tagged(&conn, "delegated").len(), 3);
    }

    #[test]
    fn scene_delegations_follow_real_edges_and_survive_restart() {
        let (file, conn, root) = fixture();
        let root = finish(&conn, &root, "!delegate @Code");
        on_completed(&conn, &root, "!delegate @Code", 2).unwrap();
        let code = finish(&conn, &tagged(&conn, "delegated")[0], "!delegate @Tester");
        on_completed(&conn, &code, "!delegate @Tester", 2).unwrap();
        let leaf = finish(&conn, &tagged(&conn, "delegated")[1], "done");
        on_completed(&conn, &leaf, "done", 2).unwrap();
        let expected = serde_json::json!([
            {"runId":code.id,"fromMemberId":"a","kind":"task"},
            {"runId":leaf.id,"fromMemberId":"b","kind":"task"}
        ]);
        let state =
            |c: &Connection| serde_json::to_value(db::group_state(c, "g").unwrap()).unwrap();
        assert_eq!(state(&conn)["delegations"], expected);
        let c = db::open_db(file.path()).unwrap();
        assert_eq!(state(&c)["delegations"], expected);
        let visible = db::get_runs(&c, "g").unwrap();
        assert!(projection::assignments(&c, "x", &visible)
            .unwrap()
            .is_empty());
        let partial: Vec<_> = visible.into_iter().filter(|r| r.id != root.id).collect();
        assert!(projection::assignments(&c, "g", &partial)
            .unwrap()
            .is_empty());
        // A review and a delegation referencing the same parent must not
        // be joined, even if a conflicting ticket survived a restore.
        c.execute_batch("SAVEPOINT mixed").unwrap();
        db::insert_run_event(&c, &code.id, "review_request", "{}").unwrap();
        assert!(state(&c).get("delegations").is_none());
        c.execute_batch("ROLLBACK TO mixed; RELEASE mixed").unwrap();
        c.execute(
            "UPDATE messages SET sender_member_id='other' WHERE id=?1",
            [&code.output_message_id],
        )
        .unwrap();
        assert_eq!(state(&c)["delegations"].as_array().unwrap().len(), 1);
        c.execute(
            "UPDATE messages SET sender_member_id='b' WHERE id=?1",
            [&code.output_message_id],
        )
        .unwrap();
        c.execute(
            "UPDATE run_events SET payload='invalid' WHERE run_id=?1 AND kind='delegated'",
            [&code.id],
        )
        .unwrap();
        assert!(state(&c).get("delegations").is_none());
    }

    #[test]
    fn nested_delegation_obeys_depth_and_summary_waits_for_leaf() {
        let (_file, conn, root) = fixture();
        let root = finish(&conn, &root, "!delegate @Code");
        on_completed(&conn, &root, "!delegate @Code", 2).unwrap();
        let b = finish(&conn, &tagged(&conn, "delegated")[0], "!delegate @Tester");
        on_completed(&conn, &b, "!delegate @Tester", 2).unwrap();
        assert!(tagged(&conn, "delegation_summary").is_empty());
        let d = finish(
            &conn,
            &tagged(&conn, "delegated")[1],
            "!delegate @Code Plus",
        );
        on_completed(&conn, &d, "!delegate @Code Plus", 2).unwrap();
        assert_eq!(tagged(&conn, "delegated").len(), 2);
        assert_eq!(tagged(&conn, "delegation_summary").len(), 1);
    }

    #[test]
    fn stale_or_foreign_requests_cannot_select_reviewers_or_publish_work() {
        let (_file, conn, root) = fixture();
        let mut foreign = root.clone();
        foreign.group_id = "x".into();
        assert!(reviewer(&conn, &foreign, "!review @Foreign")
            .unwrap()
            .is_none());
        conn.execute("UPDATE members SET roster_hidden=1 WHERE id='e'", [])
            .unwrap();
        assert!(reviewer(&conn, &root, "!review @Review").unwrap().is_none());
        let root = finish(&conn, &root, "no work");
        on_completed(&conn, &root, "!delegate @Code", 3).unwrap();
        assert!(tagged(&conn, "delegated").is_empty());
        assert!(reviewer(&conn, &root, "!review @Code").unwrap().is_none());
    }

    #[test]
    fn prose_code_and_ambiguous_names_do_not_assign_agents() {
        let (_file, conn, root) = fixture();
        conn.execute("UPDATE members SET display_name='Code' WHERE id='c'", [])
            .unwrap();
        let text = "Hello @Review\n    !delegate @Review\n!delegate @Code\n!review @Code\n\
            ````md\n```\n!delegate @Tester\n````\n> !delegate @Tester";
        assert!(reviewer(&conn, &root, text).unwrap().is_none());
        let root = finish(&conn, &root, text);
        on_completed(&conn, &root, text, 3).unwrap();
        assert!(tagged(&conn, "delegated").is_empty());
    }

    #[test]
    fn chatbot_review_and_delegation_follow_real_completion_transactions() {
        use crate::groups::completion;
        let (_file, mut conn, root) = fixture();
        conn.execute(
            "UPDATE members SET kind='chatbot' WHERE id IN ('d','e')",
            [],
        )
        .unwrap();
        let complete = |db: &mut Connection, run: &TaskRun, text: &str| {
            let output = db::id();
            db.execute(
                "INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at)
                 VALUES(?1,?2,?3,?4,?5,'streaming',1)",
                params![output, run.group_id, run.agent_member_id, run.id, text]
            ).unwrap();
            db.execute(
                "UPDATE task_runs SET status='running',output_message_id=?2 WHERE id=?1",
                params![run.id, output],
            )
            .unwrap();
            completion::finish(db, &run.id).unwrap().unwrap().1
        };
        assert!(!complete(&mut conn, &root, "!delegate @Tester"));
        let children = tagged(&conn, "delegated");
        assert_eq!(children.len(), 1);
        assert!(complete(
            &mut conn,
            &children[0],
            "plan complete\n!review @Review"
        ));
        assert!(tagged(&conn, "delegation_summary").is_empty());
        let review = db::get_runs(&conn, "g")
            .unwrap()
            .into_iter()
            .find(|r| r.agent_member_id == "e")
            .unwrap();
        assert!(!complete(&mut conn, &review, "APPROVED\n!delegate @Code"));
        assert_eq!(tagged(&conn, "delegated").len(), 1);
        assert_eq!(tagged(&conn, "delegation_summary").len(), 1);
    }

    #[test]
    fn failed_delegation_rolls_back_human_approval_and_all_siblings() {
        use crate::groups::completion;
        let (_file, conn, root) = fixture();
        let root = finish(
            &conn,
            &root,
            "!delegate @Code\n!delegate @Code Plus\n!review @Review",
        );
        conn.execute(
            "UPDATE task_runs SET status='awaiting_review',review_status='pending',reviewer_member_id='e'
             WHERE id=?1",[&root.id]
        ).unwrap();
        conn.execute_batch(
            "CREATE TRIGGER fail_second_child BEFORE INSERT ON task_runs
             WHEN NEW.agent_member_id='c' BEGIN SELECT RAISE(ABORT,'failed second task'); END;",
        )
        .unwrap();
        assert!(completion::human_review(&conn, &root.id, "approved").is_err());
        assert_eq!(get(&conn, &root.id).status, "awaiting_review");
        assert!(tagged(&conn, "delegated").is_empty());
        assert!(!marked(&conn, &root.id, "delegation_checked").unwrap());
        conn.execute_batch("DROP TRIGGER fail_second_child")
            .unwrap();
        assert!(completion::human_review(&conn, &root.id, "approved").unwrap());
        assert!(!completion::human_review(&conn, &root.id, "approved").unwrap());
        assert_eq!(tagged(&conn, "delegated").len(), 2);
    }
}
