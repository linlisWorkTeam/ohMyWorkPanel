//! Read-only, on-demand system metrics. Device identifiers never cross the API.
use serde::Serialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
#[path = "host/linux.rs"]
mod platform;
#[cfg(windows)]
#[path = "host/windows.rs"]
mod platform;

#[derive(Clone, Copy, Serialize)]
pub struct Capacity {
    available: u64,
    total: u64,
}

impl Capacity {
    pub(super) fn usage(self) -> f64 {
        (self.total - self.available) as f64 * 100.0 / self.total as f64
    }

    fn new(available: u64, total: u64) -> Option<Self> {
        (total > 0 && available <= total).then_some(Self { available, total })
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    ts: i64,
    pub(super) cpu_pct: Option<f64>,
    pub(super) memory: Option<Capacity>,
    pub(super) disk: Option<Capacity>,
    pub(super) received_per_sec: Option<u64>,
    pub(super) sent_per_sec: Option<u64>,
}

type Interfaces = BTreeMap<String, (u64, u64)>;

#[derive(Default)]
struct Counters {
    cpu: Option<(u64, u64)>, // idle, total
    network: Option<Interfaces>,
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::*;
    pub(super) fn counters() -> Counters {
        Counters::default()
    }
    pub(super) fn memory() -> Option<Capacity> {
        None
    }
    pub(super) fn disk(_: &Path) -> Option<Capacity> {
        None
    }
}

fn cpu_pct(before: (u64, u64), after: (u64, u64)) -> Option<f64> {
    let idle = after.0.checked_sub(before.0)?;
    let total = after.1.checked_sub(before.1)?;
    let busy = total.checked_sub(idle)?;
    (total > 0).then(|| busy as f64 * 100.0 / total as f64)
}

fn rates(before: &Interfaces, after: &Interfaces, elapsed: Duration) -> Option<(u64, u64)> {
    if before.is_empty() || before.len() != after.len() || elapsed.is_zero() {
        return None;
    }
    let (mut rx, mut tx) = (0_u64, 0_u64);
    for (id, &(old_rx, old_tx)) in before {
        let &(r, t) = after.get(id)?;
        rx = rx.checked_add(r.checked_sub(old_rx)?)?;
        tx = tx.checked_add(t.checked_sub(old_tx)?)?;
    }
    let per_sec = |v: u64| u64::try_from(v as u128 * 1_000_000_000 / elapsed.as_nanos()).ok();
    Some((per_sec(rx)?, per_sec(tx)?))
}

struct Cached {
    path: PathBuf,
    at: Instant,
    sample: Sample,
}

pub async fn sample(db: &Path) -> Result<Sample, String> {
    static CACHE: tokio::sync::Mutex<Option<Cached>> = tokio::sync::Mutex::const_new(None);
    let mut cache = CACHE.lock().await;
    if let Some(last) = cache.as_ref() {
        if last.path == db && last.at.elapsed() < Duration::from_secs(5) {
            return Ok(last.sample);
        }
    }
    let fail = |_| "主机采样暂时不可用。".to_string();
    let (first, start) = tokio::task::spawn_blocking(|| (platform::counters(), Instant::now()))
        .await
        .map_err(fail)?;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let path = db.to_owned();
    let result = tokio::task::spawn_blocking(move || {
        let last = platform::counters();
        let elapsed = start.elapsed();
        let network = first
            .network
            .zip(last.network)
            .and_then(|(a, b)| rates(&a, &b, elapsed));
        Sample {
            ts: chrono::Utc::now().timestamp_millis(),
            cpu_pct: first.cpu.zip(last.cpu).and_then(|(a, b)| cpu_pct(a, b)),
            memory: platform::memory(),
            disk: path.parent().and_then(platform::disk),
            received_per_sec: network.map(|v| v.0),
            sent_per_sec: network.map(|v| v.1),
        }
    })
    .await
    .map_err(fail)?;
    *cache = Some(Cached {
        path: db.to_owned(),
        at: Instant::now(),
        sample: result,
    });
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_counters_require_two_consistent_samples() {
        assert_eq!(cpu_pct((0, 10), (30, 50)), Some(25.0));
        assert_eq!(cpu_pct((0, 10), (0, 10)), None);
        assert_eq!(cpu_pct((5, 10), (4, 20)), None);
        assert_eq!(cpu_pct((5, 10), (10, 11)), None);
        assert!(Capacity::new(1, 0).is_none());
        assert!(Capacity::new(2, 1).is_none());
        let old = Interfaces::from([("a".into(), (1, 2)), ("b".into(), (10, 10))]);
        let mut new = Interfaces::from([("a".into(), (101, 12)), ("b".into(), (20, 30))]);
        let dt = Duration::from_millis(500);
        assert_eq!(rates(&old, &new, dt), Some((220, 60)));
        new.insert("b".into(), (9, 30));
        assert_eq!(rates(&old, &new, dt), None);
        new.remove("b");
        new.insert("c".into(), (20, 30));
        assert_eq!(rates(&old, &new, dt), None);
    }

    #[test]
    fn alert_thresholds_include_exact_matches_without_treating_unknowns_as_zero() {
        let file = tempfile::NamedTempFile::new().unwrap();
        crate::db::init_db(file.path()).unwrap();
        let mut conn = crate::db::open_db(file.path()).unwrap();
        let tx = conn.transaction().unwrap();
        let sample = Sample {
            ts: 1,
            cpu_pct: Some(89.99),
            memory: Capacity::new(10, 100),
            disk: None,
            received_per_sec: Some(100 * 1024 * 1024),
            sent_per_sec: Some(100 * 1024 * 1024 - 1),
        };
        let alerts = crate::operations::monitor::alerts::snapshot(&tx, sample, 100).unwrap();
        let json = serde_json::to_value(alerts).unwrap();
        assert_eq!(json["active"], serde_json::json!(["memory", "received"]));
        assert_eq!(json["missing"], serde_json::json!(["disk"]));
    }
}
