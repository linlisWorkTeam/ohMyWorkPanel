//! Read-only alerts. The only write here is an administrator editing limits.
use super::{report, Dimension, Window};
use crate::{
    db::{self, AppResult},
    operations::host,
};
use rusqlite::Transaction;
use serde::{Deserialize, Serialize};

const KEY: &str = "monitor:limits:v1";
const DAY: i64 = 86_400_000;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    cpu: u32,
    memory: u32,
    disk: u32,
    network_mib: u32,
    tokens: u64,
    usd_micros: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            cpu: 90,
            memory: 90,
            disk: 90,
            network_mib: 100,
            tokens: 1_000_000,
            usd_micros: 10_000_000,
        }
    }
}

impl Limits {
    fn valid(&self) -> bool {
        [self.cpu, self.memory, self.disk]
            .into_iter()
            .all(|n| (1..=100).contains(&n))
            && (1..=1_000_000).contains(&self.network_mib)
            && [self.tokens, self.usd_micros]
                .into_iter()
                .all(|n| (1..=1_000_000_000_000).contains(&n))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    expected: Limits,
    limits: Limits,
}

#[derive(Debug)]
pub(crate) enum Failure {
    Invalid,
    Changed,
    Unavailable,
}

impl Failure {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::Invalid => "阈值超出范围。",
            Self::Changed => "阈值已更改，请重新读取后再保存。",
            Self::Unavailable => "暂时无法保存告警阈值。",
        }
        .into()
    }
}

fn load(tx: &Transaction<'_>) -> AppResult<Limits> {
    let Some(raw) = db::get_setting_str(tx, KEY)? else {
        return Ok(Limits::default());
    };
    serde_json::from_str::<Limits>(&raw)
        .ok()
        .filter(Limits::valid)
        .ok_or_else(|| "无法读取告警阈值。".to_string())
}

pub(crate) fn save(tx: &Transaction<'_>, edit: Edit) -> Result<Limits, Failure> {
    if !edit.limits.valid() {
        return Err(Failure::Invalid);
    }
    if load(tx).map_err(|_| Failure::Unavailable)? != edit.expected {
        return Err(Failure::Changed);
    }
    let raw = serde_json::to_string(&edit.limits).map_err(|_| Failure::Unavailable)?;
    db::set_setting_str(tx, KEY, &raw).map_err(|_| Failure::Unavailable)?;
    if load(tx).map_err(|_| Failure::Unavailable)? != edit.limits {
        return Err(Failure::Unavailable);
    }
    Ok(edit.limits)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alerts {
    limits: Limits,
    active: Vec<&'static str>,
    missing: Vec<&'static str>,
    known_tokens: Option<u64>,
    unknown_runs: usize,
    known_usd_micros: Option<u64>,
    incomplete_costs: usize,
}

impl Alerts {
    fn check(&mut self, key: &'static str, reached: Option<bool>) {
        match reached {
            Some(true) => self.active.push(key),
            Some(false) => (),
            None => self.missing.push(key),
        }
    }
}

pub(crate) fn snapshot(tx: &Transaction<'_>, sample: host::Sample, now: i64) -> AppResult<Alerts> {
    let limits = load(tx)?;
    let totals = report(
        tx,
        Window {
            from: (now - DAY).max(0),
            to: now.saturating_add(1),
            by: Dimension::Global,
            offset: 0,
        },
    )?
    .totals;
    let mut data = Alerts {
        limits,
        active: vec![],
        missing: vec![],
        known_tokens: totals.known_tokens,
        unknown_runs: totals.unknown_runs,
        known_usd_micros: totals.known_usd_micros,
        incomplete_costs: totals.incomplete_costs,
    };
    data.check("cpu", sample.cpu_pct.map(|n| n >= limits.cpu as f64));
    data.check(
        "memory",
        sample.memory.map(|v| v.usage() >= limits.memory as f64),
    );
    data.check("disk", sample.disk.map(|v| v.usage() >= limits.disk as f64));
    let speed = u64::from(limits.network_mib) * 1024 * 1024;
    data.check("received", sample.received_per_sec.map(|v| v >= speed));
    data.check("sent", sample.sent_per_sec.map(|v| v >= speed));
    if totals.known_tokens.is_some_and(|n| n >= limits.tokens) {
        data.active.push("tokens");
    }
    if totals
        .known_usd_micros
        .is_some_and(|n| n >= limits.usd_micros)
    {
        data.active.push("usdMicros");
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_reject_zero_and_detect_silently_ignored_writes() {
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE app_settings(key TEXT PRIMARY KEY,value TEXT);
        CREATE TRIGGER blocked BEFORE INSERT ON app_settings BEGIN SELECT RAISE(IGNORE); END;",
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        let set = |tokens| {
            save(
                &tx,
                Edit {
                    expected: Limits::default(),
                    limits: Limits {
                        tokens,
                        ..Limits::default()
                    },
                },
            )
        };
        assert!(matches!(set(0), Err(Failure::Invalid)));
        assert!(matches!(set(1), Err(Failure::Unavailable)));
    }
}
