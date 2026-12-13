use super::{Capacity, Counters, Interfaces};
use std::{ffi::CString, fs, mem::MaybeUninit, os::unix::ffi::OsStrExt, path::Path};

pub(super) fn counters() -> Counters {
    Counters {
        cpu: fs::read_to_string("/proc/stat").ok().and_then(|s| cpu(&s)),
        network: fs::read_to_string("/proc/net/dev")
            .ok()
            .and_then(|s| network(&s)),
    }
}

fn cpu(s: &str) -> Option<(u64, u64)> {
    let mut parts = s.lines().next()?.split_whitespace();
    if parts.next()? != "cpu" {
        return None;
    }
    // The guest fields are already counted in user and nice.
    let ticks: Vec<u64> = parts
        .take(8)
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let idle = ticks.get(3)?.checked_add(*ticks.get(4)?)?;
    Some((idle, ticks.into_iter().try_fold(0_u64, u64::checked_add)?))
}

fn network(s: &str) -> Option<Interfaces> {
    let mut counters = Interfaces::new();
    for line in s.lines().skip(2) {
        let (name, fields) = line.split_once(':')?;
        if name.trim() == "lo" {
            continue;
        }
        let mut fields = fields.split_whitespace();
        counters.insert(
            name.trim().to_owned(),
            (fields.next()?.parse().ok()?, fields.nth(7)?.parse().ok()?),
        );
    }
    Some(counters)
}

pub(super) fn memory() -> Option<Capacity> {
    let s = fs::read_to_string("/proc/meminfo").ok()?;
    let bytes = |name: &str| {
        let line = s.lines().find_map(|line| line.strip_prefix(name))?;
        line.split_whitespace()
            .next()?
            .parse::<u64>()
            .ok()?
            .checked_mul(1024)
    };
    Capacity::new(bytes("MemAvailable:")?, bytes("MemTotal:")?)
}

pub(super) fn disk(path: &Path) -> Option<Capacity> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut out = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path is terminated and statvfs writes out on success.
    let stat = unsafe {
        if libc::statvfs(path.as_ptr(), out.as_mut_ptr()) != 0 {
            return None;
        }
        out.assume_init()
    };
    let bytes = |blocks| u64::try_from(u128::from(stat.f_frsize) * u128::from(blocks)).ok();
    Capacity::new(bytes(stat.f_bavail)?, bytes(stat.f_blocks)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proc_counts_guest_only_once_and_skips_loopback() {
        assert_eq!(cpu("cpu 20 1 3 4 5 6 7 8 10 11"), Some((9, 54)));
        let stats = network("header\nheader\n lo: 42\n eth0: 7 0 0 0 0 0 0 0 8 1").unwrap();
        assert_eq!(stats, Interfaces::from([("eth0".into(), (7, 8))]));
    }
}
