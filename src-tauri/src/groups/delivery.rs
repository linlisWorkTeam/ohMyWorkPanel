//! Delivery evidence belongs to one attempt and its exact output message.
pub(crate) mod reads;
mod usage;
use crate::{
    adapters::evidence::Evidence,
    db::{self, AppResult},
    models::TaskRun,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
pub(crate) use usage::{measured_tokens, measured_usage, Usage};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Delivery {
    pub run_id: String,
    pub elapsed_ms: Option<i64>,
    pub adapter: Evidence,
    pub reported: Evidence,
}

const MAX_ITEMS: usize = 32;
const MAX_ITEM_BYTES: usize = 512;
const MAX_DIFF_BYTES: usize = 16 * 1024;
const MAX_EVENT_BYTES: usize = 64 * 1024;

fn add_items(out: &mut Vec<String>, items: &[String]) {
    for item in items {
        if out.len() == MAX_ITEMS {
            break;
        }
        let item = item.trim();
        if !item.is_empty()
            && item.len() <= MAX_ITEM_BYTES
            && !reads::protocol(item)
            && !out.iter().any(|s| s == item)
        {
            out.push(item.to_string());
        }
    }
}

// Usage and diff are cumulative snapshots within one invocation. A later
// callback without those fields carries no information about them.
fn merge(out: &mut Evidence, next: &Evidence) {
    add_items(&mut out.files, &next.files);
    add_items(&mut out.tests, &next.tests);
    add_items(&mut out.artifacts, &next.artifacts);
    if let Some(diff) = next
        .diff
        .as_ref()
        .filter(|s| s.len() <= MAX_DIFF_BYTES && !s.trim().is_empty() && !reads::protocol(s))
    {
        out.diff = Some(diff.clone());
    }
    out.usd_micros = out.usd_micros.max(next.usd_micros);
    out.tokens = next.tokens.filter(|&tokens| tokens > 0).or(out.tokens);
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    group_id: String,
    agent_member_id: String,
    output_message_id: String,
    evidence: Evidence,
}

// A background run may be requeued under the same id after a restart. Bind
// evidence to the specific output and check the live state in the INSERT.
fn store(conn: &Connection, run: &TaskRun, kind: &str, evidence: Evidence) -> AppResult<()> {
    let Some(output) = &run.output_message_id else {
        return Ok(());
    };
    if evidence == Evidence::default() {
        return Ok(());
    }
    let payload = serde_json::to_string(&Stored {
        group_id: run.group_id.clone(),
        agent_member_id: run.agent_member_id.clone(),
        output_message_id: output.clone(),
        evidence,
    })
    .map_err(|e| e.to_string())?;
    if payload.len() > MAX_EVENT_BYTES {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO run_events(id,run_id,kind,payload,seq,created_at)
         SELECT ?1,t.id,?2,?3,(SELECT COALESCE(MAX(seq),0)+1 FROM run_events WHERE run_id=t.id),?4
         FROM task_runs t
         JOIN messages m ON m.id=t.output_message_id AND m.parent_run_id=t.id
            AND m.group_id=t.group_id AND m.sender_member_id=t.agent_member_id
         JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
         JOIN messages root ON root.id=t.root_message_id AND root.group_id=t.group_id
         WHERE t.id=?5 AND t.group_id=?6 AND t.agent_member_id=?7 AND t.root_message_id=?8
           AND m.id=?9 AND t.status='running' AND m.status='streaming' AND a.kind IN ('agent','chatbot')",
        params![db::id(),kind,payload,db::now(),run.id,run.group_id,run.agent_member_id,run.root_message_id,output],
    ).map_err(|e|e.to_string())?;
    Ok(())
}

pub(crate) fn record(conn: &Connection, run: &TaskRun, evidence: &Evidence) -> AppResult<()> {
    if evidence.cli_login_expired {
        return store(
            conn,
            run,
            "cli_login_expired",
            Evidence {
                cli_login_expired: true,
                ..Default::default()
            },
        );
    }
    let mut clean = Evidence::default();
    merge(&mut clean, evidence);
    store(conn, run, "delivery_adapter", clean)
}

// Only completion supplies the final channel of the verified output message.
// Keep the wire type separate so an agent cannot assert measured usage or time.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Report {
    files: Vec<String>,
    diff: Option<String>,
    tests: Vec<String>,
    artifacts: Vec<String>,
}

pub(super) fn report(conn: &Connection, run: &TaskRun, output: &str) -> AppResult<()> {
    if !output.contains("!delivery ") {
        return Ok(());
    }
    let mut evidence = Evidence::default();
    for line in super::handoff::command_lines(output, "!delivery ").filter_map(|(_, line)| line) {
        if line.len() > MAX_EVENT_BYTES || !line.starts_with('{') {
            continue;
        }
        if let Ok(report) = serde_json::from_str::<Report>(line) {
            merge(
                &mut evidence,
                &Evidence {
                    cli_login_expired: false,
                    files: report.files,
                    diff: report.diff,
                    tests: report.tests,
                    artifacts: report.artifacts,
                    tokens: None,
                    usd_micros: None,
                },
            );
        }
    }
    store(conn, run, "delivery_reported", evidence)
}

// Each verified context read starts a new invocation. Both individual
// delivery cards and personal history fold snapshots in event order.
#[derive(Default)]
struct InvocationFold {
    reads: usize,
    previous_tokens: u64,
    previous_cost: Option<u64>,
    missing_cost: bool,
    adapter: Evidence,
    reported: Evidence,
}

impl InvocationFold {
    fn observe(&mut self, group: &str, agent: &str, output: &str, kind: &str, payload: &str) {
        if kind == "context_read" {
            if self.reads < reads::MAX_READS && reads::receipt(payload, output).is_some() {
                self.reads += 1;
                self.previous_tokens = self
                    .previous_tokens
                    .saturating_add(self.adapter.tokens.unwrap_or(0));
                if let Some(cost) = self.adapter.usd_micros {
                    self.previous_cost = Some(self.previous_cost.unwrap_or(0).saturating_add(cost));
                } else {
                    self.missing_cost = true;
                }
                self.adapter = Evidence::default();
                self.reported = Evidence::default();
            }
            return;
        }
        if payload.len() > MAX_EVENT_BYTES {
            return;
        }
        let Ok(stored) = serde_json::from_str::<Stored>(payload) else {
            return;
        };
        if stored.group_id != group
            || stored.agent_member_id != agent
            || stored.output_message_id != output
        {
            return;
        }
        if kind == "delivery_adapter" {
            merge(&mut self.adapter, &stored.evidence);
        } else if kind == "delivery_reported"
            && stored.evidence.tokens.is_none()
            && stored.evidence.usd_micros.is_none()
        {
            merge(&mut self.reported, &stored.evidence);
        }
    }

    fn tokens(&self) -> Option<u64> {
        let total = self
            .previous_tokens
            .saturating_add(self.adapter.tokens.unwrap_or(0));
        (total > 0).then_some(total)
    }
}

pub(crate) fn get(conn: &Connection, id: &str) -> AppResult<Delivery> {
    let run = conn
        .query_row(
            &format!("{} WHERE id=?1", db::RUN_SELECT),
            [id],
            db::run_from_row,
        )
        .map_err(|e| e.to_string())?;
    let mut result = Delivery {
        run_id: run.id.clone(),
        elapsed_ms: None,
        adapter: Evidence::default(),
        reported: Evidence::default(),
    };
    // Crash recovery records when the app restarted, not when execution stopped.
    let known_end = run.status != "interrupted"
        || conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM run_events WHERE run_id=?1 AND kind='interrupted'
            AND CASE WHEN json_valid(payload) THEN json_extract(payload,'$.reason')='pause' END)",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(|e| e.to_string())?;
    if known_end {
        result.elapsed_ms = run
            .started_at
            .zip(run.completed_at)
            .and_then(|(start, end)| end.checked_sub(start))
            .filter(|d| *d >= 0);
    }
    let Some(output) = &run.output_message_id else {
        return Ok(result);
    };
    let mut statement = conn.prepare(
        "SELECT e.kind,e.payload FROM run_events e
         JOIN messages m ON m.parent_run_id=e.run_id AND m.id=?2 AND m.group_id=?3 AND m.sender_member_id=?4
         WHERE e.run_id=?1 AND e.kind IN ('delivery_adapter','delivery_reported','context_read')
           AND (e.kind<>'delivery_reported' OR m.status='completed')
         ORDER BY e.seq,e.rowid"
    ).map_err(|e|e.to_string())?;
    let mut rows = statement
        .query(params![id, output, run.group_id, run.agent_member_id])
        .map_err(|e| e.to_string())?;
    let mut fold = InvocationFold::default();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let Ok(payload) = row.get::<_, String>(1) else {
            continue;
        };
        let kind: String = row.get(0).map_err(|e| e.to_string())?;
        fold.observe(&run.group_id, &run.agent_member_id, output, &kind, &payload);
    }
    let reads = fold.reads;
    fold.adapter.tokens = fold.tokens();
    // Cost is platform-only. Never broaden the ordinary delivery card.
    fold.adapter.usd_micros = None;
    result.adapter = fold.adapter;
    result.reported = fold.reported;
    // Do not publish intermediate tool evidence from an unanswered query.
    let (content, completed): (String, bool) = conn
        .query_row(
            "SELECT content,status='completed' FROM messages WHERE id=?1 AND parent_run_id=?2
            AND group_id=?3 AND sender_member_id=?4",
            params![output, id, run.group_id, run.agent_member_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    if (reads > 0 && !completed) || reads::protocol(&content) {
        result.adapter = Evidence {
            tokens: result.adapter.tokens,
            ..Default::default()
        };
        result.reported = Evidence::default();
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    mod reads;
    use super::*;
    use crate::groups::{completion, conversation, handoff};
    use crate::message_content::apply_channel_delta;

    fn fixture() -> (tempfile::NamedTempFile, Connection, TaskRun) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
             VALUES('g','G','/same','u','a',1),('h','H','/same','v','b',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
             VALUES ('u','g','user','User','','',1),('a','g','agent','A','','',1),
                    ('v','h','user','User','','',1),('b','h','agent','B','','',1);
             INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES
              ('m','g','u',NULL,'help','completed',1),('out','g','a','run','ok','streaming',1),
              ('n','h','v',NULL,'help','completed',1),('other','h','b','other-run','ok','streaming',1);
             INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,output_message_id,created_at,started_at)
             VALUES('run','g','m','a',0,'running','out',1,100),
                   ('other-run','h','n','b',0,'running','other',1,100);"
        ).unwrap();
        db::insert_run_event(&conn, "run", "user_dispatch", "{}").unwrap();
        let run = conn
            .query_row(
                &format!("{} WHERE id='run'", db::RUN_SELECT),
                [],
                db::run_from_row,
            )
            .unwrap();
        (file, conn, run)
    }

    const REPORT: &str = r#"!delivery {"files":["report.md"],"diff":"report diff","tests":["passed"],"artifacts":["doc"]}"#;

    #[test]
    fn login_expired_records_only_the_current_output_once_per_signal() {
        let (_file, conn, mut run) = fixture();
        let e = Evidence {
            cli_login_expired: true,
            ..Default::default()
        };
        record(&conn, &run, &e).unwrap();
        run.output_message_id = Some("other".into());
        record(&conn, &run, &e).unwrap();
        let rows:(i64,String) = conn.query_row("SELECT count(*),json_extract(payload,'$.outputMessageId') FROM run_events WHERE kind='cli_login_expired'",[],|row|Ok((row.get(0)?,row.get(1)?))).unwrap();
        assert_eq!(rows, (1, "out".to_string()));
    }

    #[test]
    fn separates_real_adapter_evidence_from_final_report_after_restart_and_retry() {
        let (file, mut conn, run) = fixture();
        let e = Evidence {
            files: vec![" a.rs ".into(), "".into()],
            tokens: Some(9),
            ..Default::default()
        };
        record(&conn, &run, &e).unwrap();
        let extra = Evidence {
            files: vec!["a.rs".into(), "b.rs".into()],
            diff: Some("+change".into()),
            ..Default::default()
        };
        record(&conn, &run, &extra).unwrap();
        let private = REPORT.replace("report.md", "private");
        let thought = apply_channel_delta("", "thinking", &private, false);
        let tools = apply_channel_delta(&thought, "artifact", &private, false);
        let content = apply_channel_delta(&tools, "final", &format!("done\n{REPORT}"), false);
        conn.execute("UPDATE messages SET content=?1 WHERE id='out'", [content])
            .unwrap();
        assert_eq!(get(&conn, &run.id).unwrap().reported, Evidence::default());
        completion::finish(&mut conn, &run.id).unwrap().unwrap();
        record(
            &conn,
            &run,
            &Evidence {
                tokens: Some(99),
                ..Default::default()
            },
        )
        .unwrap();
        drop(conn);
        let conn = db::open_db(file.path()).unwrap();
        let result = get(&conn, &run.id).unwrap();
        assert_eq!(result.adapter.files, ["a.rs", "b.rs"]);
        assert_eq!(result.adapter.diff.as_deref(), Some("+change"));
        assert_eq!(result.adapter.tokens, Some(9));
        assert_eq!(result.reported.files, ["report.md"]);
        assert_eq!(result.reported.tokens, None);
        assert_eq!(result.reported.artifacts, ["doc"]);
        assert_eq!(result.reported.tests, ["passed"]);
        assert_eq!(result.reported.diff.as_deref(), Some("report diff"));
        let finished: i64 = conn
            .query_row(
                "SELECT completed_at FROM task_runs WHERE id='run'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(result.elapsed_ms, Some(finished - 100));
        let (retry, _) = db::retry_run_in_tx(&conn, &run.id).unwrap().unwrap();
        for id in [&retry, "other-run"] {
            let empty = get(&conn, id).unwrap();
            assert_eq!(empty.adapter, Evidence::default());
            assert_eq!(empty.reported, Evidence::default());
            assert_eq!(empty.elapsed_ms, None);
        }
    }

    #[test]
    fn refuses_mismatched_or_empty_callbacks_and_does_not_guess_downtime() {
        let (_file, conn, run) = fixture();
        let e = Evidence {
            files: vec!["first.rs".into()],
            tokens: Some(5),
            ..Default::default()
        };
        for forged in [
            TaskRun {
                group_id: "h".into(),
                ..run.clone()
            },
            TaskRun {
                agent_member_id: "b".into(),
                ..run.clone()
            },
            TaskRun {
                output_message_id: Some("other".into()),
                ..run.clone()
            },
            TaskRun {
                root_message_id: "n".into(),
                ..run.clone()
            },
        ] {
            record(&conn, &forged, &e).unwrap();
        }
        record(
            &conn,
            &run,
            &Evidence {
                files: vec![" ".into()],
                diff: Some("\t".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let count = || {
            conn.query_row(
                "SELECT COUNT(*) FROM run_events WHERE kind LIKE 'delivery_%'",
                [],
                |r| r.get::<_, usize>(0),
            )
            .unwrap()
        };
        assert_eq!(count(), 0);
        record(&conn, &run, &e).unwrap();
        record(
            &conn,
            &run,
            &Evidence {
                tokens: Some(11),
                ..Default::default()
            },
        )
        .unwrap();
        crate::groups::queue_lifecycle::recover(&conn).unwrap();
        record(&conn, &run, &e).unwrap();
        assert_eq!(count(), 2);
        let result = get(&conn, &run.id).unwrap();
        assert_eq!(result.adapter.tokens, Some(11));
        assert_eq!(result.elapsed_ms, None);
        conn.execute(
            "UPDATE task_runs SET output_message_id='other' WHERE id='run'",
            [],
        )
        .unwrap();
        assert_eq!(get(&conn, &run.id).unwrap().adapter, Evidence::default());
    }

    #[test]
    fn control_lines_are_isolated_and_examples_or_spoofed_fields_never_become_reports() {
        let (_file, mut conn, run) = fixture();
        let examples = format!("text {REPORT}\n~~~json\n{REPORT}\n~~~\n    {REPORT}");
        let body=format!("{examples}\n!delivery {{\"files\":[\"bad\"],\"tokens\":999}}\n!delivery {{\"elapsedMs\":1,\"tests\":[\"bad\"]}}");
        conn.execute("UPDATE messages SET content=?1 WHERE id='out'", [body])
            .unwrap();
        completion::finish(&mut conn, &run.id).unwrap().unwrap();
        assert_eq!(get(&conn, &run.id).unwrap().reported, Evidence::default());
        assert_eq!(
            handoff::visible_text(&format!("{examples}\n{REPORT}")),
            examples
        );
        let rules = conversation::instructions(&conn, &run, &[]).unwrap();
        assert!(rules.contains("!delivery ") && !rules.contains("!handoff "));
    }

    #[test]
    fn report_and_completion_commit_together() {
        let (_file, mut conn, run) = fixture();
        conn.execute("UPDATE messages SET content=?1 WHERE id='out'", [REPORT])
            .unwrap();
        conn.execute_batch(
            "CREATE TRIGGER reject_delivery BEFORE INSERT ON run_events
            WHEN NEW.kind='delivery_reported' BEGIN SELECT RAISE(ABORT,'reject'); END;",
        )
        .unwrap();
        assert!(completion::finish(&mut conn, &run.id).is_err());
        let status: String = conn
            .query_row("SELECT status FROM task_runs WHERE id='run'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(status, "running");
        assert_eq!(get(&conn, &run.id).unwrap().reported, Evidence::default());
    }

    #[test]
    fn placeholder_usage_and_out_of_bounds_items_never_replace_valid_values() {
        let (_file, conn, run) = fixture();
        let empty = Evidence {
            tokens: Some(0),
            diff: Some("+".repeat(MAX_DIFF_BYTES + 1)),
            tests: vec!["x".repeat(MAX_ITEM_BYTES + 1)],
            ..Default::default()
        };
        record(&conn, &run, &empty).unwrap();
        assert_eq!(get(&conn, &run.id).unwrap().adapter, Evidence::default());
        let changes = Evidence {
            files: (0..128).map(|i| format!("file-{i}.rs")).collect(),
            diff: Some("+".repeat(MAX_DIFF_BYTES)),
            tokens: Some(77),
            ..Default::default()
        };
        record(&conn, &run, &changes).unwrap();
        record(&conn, &run, &empty).unwrap();
        let e = get(&conn, &run.id).unwrap().adapter;
        assert_eq!(e.files.len(), MAX_ITEMS);
        assert_eq!(e.tokens, Some(77));
        assert_eq!(e.diff, changes.diff);
    }

    #[test]
    fn quoted_and_delegated_results_share_only_the_visible_reply() {
        let (_file, mut conn, run) = fixture();
        conn.execute(
            "UPDATE messages SET content=?1 WHERE id='out'",
            [format!("done\n{REPORT}")],
        )
        .unwrap();
        completion::finish(&mut conn, &run.id).unwrap().unwrap();
        conn.execute_batch(
            "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES
             ('quote','g','u','[引用消息 out]'||char(10)||'Comment','completed',2);",
        )
        .unwrap();
        let mut next = TaskRun {
            id: "next".into(),
            root_message_id: "quote".into(),
            ..run.clone()
        };
        let quoted = conversation::input(&conn, &next).unwrap();
        assert!(quoted.contains("done") && !quoted.contains("report.md"));
        next.parent_run_id = Some(run.id);
        next.root_message_id = "out".into();
        assert_eq!(conversation::input(&conn, &next).unwrap(), "done");
    }

    #[test]
    fn explicit_pause_keeps_known_duration() {
        let (_file, conn, run) = fixture();
        conn.execute_batch(
            "UPDATE task_runs SET status='interrupted',completed_at=160 WHERE id='run';",
        )
        .unwrap();
        db::insert_run_event(&conn, &run.id, "interrupted", r#"{"reason":"pause"}"#).unwrap();
        assert_eq!(get(&conn, &run.id).unwrap().elapsed_ms, Some(60));
    }
}
