//! Read-only task metrics. Work is counted by persisted run, not by messages.
//! Select only identity and timing columns; private event bodies stay server-side.
use crate::{db::AppResult, groups::delivery};
use rusqlite::{params, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub mod alerts;
mod identity;
pub mod trace;
pub(crate) use identity::capture_model;

const PAGE: usize = 20;

#[derive(Debug, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum Dimension {
    Global,
    Group,
    Agent,
    Task,
    User,
    Model,
    Goal,
    Version,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Window {
    from: i64,
    to: i64,
    by: Dimension,
    #[serde(default)]
    offset: usize,
}

impl Window {
    pub(crate) fn valid(&self) -> bool {
        self.from >= 0 && self.from < self.to && self.to <= 8_640_000_000_000_000
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    runs: usize,
    completed: usize,
    failed: usize,
    running: usize,
    queued: usize,
    other: usize,
    timed: usize,
    mean_ms: Option<f64>,
    agents: usize,
    known_tokens: Option<u64>,
    unknown_runs: usize,
    known_usd_micros: Option<u64>,
    incomplete_costs: usize,
}

#[derive(Default)]
struct Fold {
    counts: Counts,
    agents: HashSet<String>,
    elapsed: u128,
}

struct Run {
    group: String,
    group_name: String,
    agent: String,
    agent_name: String,
    status: String,
    start: Option<i64>,
    end: Option<i64>,
    created: i64,
}

impl Fold {
    fn record(&mut self, run: &Run, usage: delivery::Usage) {
        let v = &mut self.counts;
        v.runs += 1;
        self.agents.insert(run.agent.clone());
        match run.status.as_str() {
            "completed" => v.completed += 1,
            "failed" => v.failed += 1,
            "running" => v.running += 1,
            "queued" => v.queued += 1,
            _ => v.other += 1,
        }
        if matches!(run.status.as_str(), "completed" | "failed") {
            if let Some((a, b)) = run.start.zip(run.end).filter(|&(a, b)| a >= 0 && a <= b) {
                self.elapsed += (b - a) as u128;
                v.timed += 1;
            }
        }
        if let Some(cost) = usage.usd_micros {
            v.known_usd_micros = Some(v.known_usd_micros.unwrap_or(0).saturating_add(cost));
        }
        if !usage.complete_cost {
            v.incomplete_costs += 1;
        }
        if let Some(value) = usage.tokens {
            v.known_tokens = Some(v.known_tokens.unwrap_or(0).saturating_add(value));
        } else {
            v.unknown_runs += 1;
        }
    }

    fn finish(mut self) -> Counts {
        self.counts.agents = self.agents.len();
        if self.counts.timed > 0 {
            self.counts.mean_ms = Some(self.elapsed as f64 / self.counts.timed as f64);
        }
        self.counts
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    totals: Counts,
    total_rows: usize,
    rows: Vec<Bucket>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Bucket {
    id: String,
    name: String,
    last_at: i64,
    counts: Counts,
}

fn selected(tx: &Transaction<'_>, window: &Window) -> rusqlite::Result<(Vec<String>, Vec<Run>)> {
    let mut stmt = tx.prepare(
        "SELECT t.id,t.group_id,g.name,t.agent_member_id,a.display_name,t.status,
                t.started_at,t.completed_at,t.created_at
         FROM task_runs t
         JOIN groups g ON g.id=t.group_id
         JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
         WHERE t.created_at>=?1 AND t.created_at<?2 AND a.kind IN ('agent','chatbot')
         ORDER BY t.created_at DESC,t.id DESC",
    )?;
    let rows = stmt.query_map(params![window.from, window.to], |row| {
        Ok((
            row.get(0)?,
            Run {
                group: row.get(1)?,
                group_name: row.get(2)?,
                agent: row.get(3)?,
                agent_name: row.get(4)?,
                status: row.get(5)?,
                start: row.get(6)?,
                end: row.get(7)?,
                created: row.get(8)?,
            },
        ))
    })?;
    let mut ids = Vec::new();
    let mut runs = Vec::new();
    for row in rows {
        let (id, run) = row?;
        ids.push(id);
        runs.push(run);
    }
    Ok((ids, runs))
}

pub(crate) fn report(tx: &Transaction<'_>, window: Window) -> AppResult<Report> {
    if !window.valid() {
        return Err("请选择有效的监控时间范围。".into());
    }
    let (ids, runs) = selected(tx, &window).map_err(|e| e.to_string())?;
    let mut measurements = HashMap::new();
    delivery::measured_usage(tx, &ids, |id, value| {
        measurements.insert(id.to_owned(), value);
    })?;
    let labels = identity::labels(tx, window.by, &ids)?;
    let unknown = String::new();
    let mut all = Fold::default();
    let mut index = HashMap::<&str, usize>::new();
    let mut buckets = Vec::<(String, String, i64, Fold)>::new();
    // Inputs are newest first, with a stable tie-break. Build aggregates
    // only for the requested page but keep whole-window denominators.
    for (id, run) in ids.iter().zip(&runs) {
        let usage = measurements.remove(id).unwrap_or_default();
        all.record(run, usage);
        let (key, label) = match window.by {
            Dimension::Global => continue,
            Dimension::Group => (&run.group, run.group_name.as_str()),
            Dimension::Agent => (&run.agent, run.agent_name.as_str()),
            Dimension::Task => (id, run.agent_name.as_str()),
            Dimension::User | Dimension::Model | Dimension::Goal | Dimension::Version => labels
                .get(id)
                .map(|(id, label)| (id, label.as_str()))
                .unwrap_or((&unknown, "未确认")),
        };
        let next = index.len();
        let slot = *index.entry(key).or_insert(next);
        let Some(local) = slot.checked_sub(window.offset).filter(|i| *i < PAGE) else {
            continue;
        };
        if local == buckets.len() {
            let name = match window.by {
                Dimension::Agent | Dimension::Task => format!("{} · {label}", run.group_name),
                _ => label.to_owned(),
            };
            buckets.push((key.clone(), name, run.created, Fold::default()));
        }
        buckets[local].3.record(run, usage);
    }
    Ok(Report {
        totals: all.finish(),
        total_rows: index.len(),
        rows: buckets
            .into_iter()
            .map(|(id, name, last_at, fold)| Bucket {
                id,
                name,
                last_at,
                counts: fold.finish(),
            })
            .collect(),
    })
}
