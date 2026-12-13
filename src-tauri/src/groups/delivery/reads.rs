//! Context lookup is an invocation boundary within the same output message.
//! Only the scheduler's receipt can advance usage or add a public count.
use super::{AppResult, Connection, TaskRun};
use crate::{groups::knowledge::lookup, models::ContextRead};
use rusqlite::params;
use serde::Deserialize;
use std::collections::HashMap;

pub(crate) const MAX_READS: usize = 3;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receipt {
    output_message_id: String,
    kind: String,
    count: u8,
}

pub(super) fn receipt(payload: &str, output: &str) -> Option<ContextRead> {
    if payload.len() > 512 {
        return None;
    }
    let receipt: Receipt = serde_json::from_str(payload).ok()?;
    (receipt.output_message_id == output
        && matches!(receipt.kind.as_str(), "knowledge" | "history")
        && receipt.count <= 10)
        .then_some(ContextRead {
            kind: receipt.kind,
            count: receipt.count,
        })
}

// run_events is shared by all groups. Load the entire requested window
// in one pass. Historic outputs remain private even after a requeue, but
// only the task's current output may contribute to its public read count.
#[derive(Default)]
pub(crate) struct Receipts {
    reads: HashMap<String, (String, Vec<ContextRead>)>,
    sessions: HashMap<String, (String, String)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CliReceipt {
    state: String,
    output_message_id: Option<String>,
}

impl Receipts {
    pub(crate) fn load<'a>(c: &Connection, ids: impl Iterator<Item = &'a str>) -> AppResult<Self> {
        Self::collect(c, ids, false)
    }

    fn collect<'a>(
        c: &Connection,
        ids: impl Iterator<Item = &'a str>,
        sessions: bool,
    ) -> AppResult<Self> {
        let ids: Vec<_> = ids.collect();
        let mut result = Self::default();
        if ids.is_empty() {
            return Ok(result);
        }
        // Old CLI receipts lack a message ID. Associate them only when the
        // run has a single output. New receipts always identify the output.
        let mut stmt = c
            .prepare(
                "WITH selected AS (SELECT value FROM json_each(?1)),
             ambiguous AS (SELECT parent_run_id FROM messages WHERE parent_run_id IN selected
               GROUP BY parent_run_id HAVING COUNT(*)>1)
             SELECT e.run_id,m.id,e.payload,e.kind FROM run_events e
             JOIN task_runs t ON t.id=e.run_id
             JOIN messages m ON m.parent_run_id=e.run_id AND m.group_id=t.group_id
               AND m.sender_member_id=t.agent_member_id
               AND m.id=CASE WHEN json_valid(e.payload) THEN CASE
                 WHEN e.kind='cli_session' AND json_type(e.payload,'$.outputMessageId') IS NULL
                 THEN CASE WHEN t.id NOT IN ambiguous THEN t.output_message_id END
                 ELSE json_extract(e.payload,'$.outputMessageId') END END
             WHERE (e.kind='context_read' OR (?2 AND e.kind='cli_session')) AND e.run_id IN selected
             ORDER BY e.seq,e.rowid",
            )
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query(params![
                serde_json::to_string(&ids).map_err(|e| e.to_string())?,
                sessions
            ])
            .map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let run: String = row.get(0).map_err(|e| e.to_string())?;
            let output: String = row.get(1).map_err(|e| e.to_string())?;
            let kind: String = row.get(3).map_err(|e| e.to_string())?;
            if kind == "cli_session" {
                let Ok(payload) = row.get::<_, String>(2) else {
                    continue;
                };
                if payload.len() > 512 {
                    continue;
                }
                let Ok(cli) = serde_json::from_str::<CliReceipt>(&payload) else {
                    continue;
                };
                if cli.output_message_id.as_ref().is_some_and(|v| v != &output) {
                    continue;
                }
                if matches!(
                    cli.state.as_str(),
                    "new" | "resumed" | "rebuilt" | "isolated" | "unavailable"
                ) {
                    result.sessions.insert(output, (run, cli.state));
                }
                continue;
            }
            // Malformed data that identifies an output can still require
            // masking. Only a strict receipt may contribute public metadata.
            let (_, reads) = result
                .reads
                .entry(output.clone())
                .or_insert_with(|| (run, Vec::new()));
            if reads.len() < MAX_READS {
                if let Ok(payload) = row.get::<_, String>(2) {
                    if let Some(read) = receipt(&payload, &output) {
                        reads.push(read)
                    }
                }
            }
        }
        Ok(result)
    }

    pub(crate) fn contains(&self, output: &str, parent: Option<&str>) -> bool {
        self.reads
            .get(output)
            .is_some_and(|(run, _)| Some(run.as_str()) == parent)
    }
}

pub(crate) fn project(c: &Connection, runs: &mut [TaskRun]) -> AppResult<()> {
    let mut data = Receipts::collect(
        c,
        runs.iter()
            .filter(|r| r.output_message_id.is_some())
            .map(|r| r.id.as_str()),
        true,
    )?;
    for run in runs {
        let Some(output) = run.output_message_id.as_deref() else {
            continue;
        };
        if let Some((id, reads)) = data.reads.get_mut(output) {
            if *id == run.id {
                run.context_reads = std::mem::take(reads)
            }
        }
        if let Some((id, state)) = data.sessions.get(output) {
            if *id == run.id {
                run.cli_session = Some(state.clone())
            }
        }
    }
    Ok(())
}

pub(crate) fn protocol(content: &str) -> bool {
    use crate::message_content::parse_content_doc;
    let internal = |text: &str| lookup::fragment(text) || text.contains("[CONTEXT_RESULT]");
    if !content.contains('!') && !content.contains("[CONTEXT_RESULT]") && !content.contains("\\u") {
        return false;
    }
    match parse_content_doc(content) {
        Some(doc) => doc.parts.iter().any(|p| internal(&p.text)),
        None => internal(content),
    }
}

pub(crate) fn guarded(
    c: &Connection,
    group: &str,
    id: &str,
    parent: Option<&str>,
    content: &str,
) -> AppResult<bool> {
    let internal = protocol(content);
    if parent.is_some() {
        return Ok(internal);
    }
    if !internal {
        return Ok(false);
    }
    // User text and inline examples are not internal Agent requests.
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM messages m JOIN members a
          ON a.id=m.sender_member_id AND a.group_id=m.group_id
          WHERE m.id=?1 AND m.group_id=?2 AND a.kind IN ('agent','chatbot'))",
        params![id, group],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}
