use super::{Capacity, Counters, Interfaces};
use std::{mem::size_of, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::Win32::{
    Foundation::FILETIME,
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::GetSystemTimes,
    },
};

pub(super) fn counters() -> Counters {
    Counters {
        cpu: cpu(),
        network: network(),
    }
}

fn cpu() -> Option<(u64, u64)> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: each pointer refers to a distinct writable FILETIME.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    let value = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    // Windows includes idle ticks in kernel time.
    Some((value(idle), value(kernel).checked_add(value(user))?))
}

pub(super) fn memory() -> Option<Capacity> {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: the output struct is writable and includes its required size.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return None;
    }
    Capacity::new(m.ullAvailPhys, m.ullTotalPhys)
}

pub(super) fn disk(path: &Path) -> Option<Capacity> {
    let dir: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    let mut total = 0;
    // SAFETY: dir is NUL terminated. The final unused output is optional.
    if unsafe { GetDiskFreeSpaceExW(dir.as_ptr(), &mut available, &mut total, ptr::null_mut()) }
        == 0
    {
        return None;
    }
    Capacity::new(available, total)
}

struct Table(*mut MIB_IF_TABLE2);
impl Drop for Table {
    fn drop(&mut self) {
        // SAFETY: this guard owns the single allocation returned by GetIfTable2.
        unsafe { FreeMibTable(self.0.cast()) }
    }
}

fn network() -> Option<Interfaces> {
    let mut raw = ptr::null_mut();
    // SAFETY: raw is a writable out pointer. Only success transfers ownership.
    if unsafe { GetIfTable2(&mut raw) } != 0 || raw.is_null() {
        return None;
    }
    let table = Table(raw);
    // SAFETY: the OS allocation contains NumEntries rows starting at Table.
    // The guard stays alive until all counter values have been copied.
    let rows = unsafe {
        std::slice::from_raw_parts(
            ptr::addr_of!((*table.0).Table).cast::<MIB_IF_ROW2>(),
            (*table.0).NumEntries as usize,
        )
    };
    Some(
        rows.iter()
            .filter(|r| r.Type != IF_TYPE_SOFTWARE_LOOPBACK && r.OperStatus == IfOperStatusUp)
            .map(|r| (r.InterfaceIndex.to_string(), (r.InOctets, r.OutOctets)))
            .collect(),
    )
}
