//! Read-only Bionic/Linux resource accounting for the app process or calling worker.
use core::{ffi::c_long, time::Duration};
use std::io;

#[repr(C)]
#[derive(Default)]
struct Timeval {
    seconds: c_long,
    microseconds: c_long,
}

#[repr(C)]
#[derive(Default)]
struct Usage {
    user: Timeval,
    system: Timeval,
    max_rss_kib: c_long,
    shared_integral: c_long,
    unshared_data_integral: c_long,
    unshared_stack_integral: c_long,
    minor_faults: c_long,
    major_faults: c_long,
    swaps: c_long,
    blocks_read: c_long,
    blocks_written: c_long,
    messages_sent: c_long,
    messages_received: c_long,
    signals: c_long,
    voluntary_switches: c_long,
    involuntary_switches: c_long,
}
const _: () = {
    let word = core::mem::size_of::<c_long>();
    assert!(core::mem::size_of::<Timeval>() == 2 * word);
    assert!(core::mem::size_of::<Usage>() == 18 * word);
    assert!(core::mem::offset_of!(Usage, max_rss_kib) == 4 * word);
    assert!(core::mem::offset_of!(Usage, minor_faults) == 8 * word);
    assert!(core::mem::offset_of!(Usage, voluntary_switches) == 16 * word);
};

const RUSAGE_SELF: i32 = 0;
const RUSAGE_THREAD: i32 = 1;
#[link(name = "c")]
unsafe extern "C" {
    fn getrusage(who: i32, usage: *mut Usage) -> i32;
}

/// Counters for all threads in the current process, excluding children.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessResourceUsage {
    pub user_cpu: Duration,
    pub kernel_cpu: Duration,
    pub minor_faults: u64,
    pub major_faults: u64,
    pub voluntary_switches: u64,
    pub involuntary_switches: u64,
    /// Lifetime maximum resident set size. This is not current allocation.
    pub peak_resident_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessResourceDelta {
    pub user_cpu: Duration,
    pub kernel_cpu: Duration,
    pub minor_faults: u64,
    pub major_faults: u64,
    pub voluntary_switches: u64,
    pub involuntary_switches: u64,
}

fn malformed() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid native resource accounting",
    )
}
fn nonnegative(value: c_long) -> io::Result<u64> {
    u64::try_from(value).map_err(|_| malformed())
}
fn time(value: Timeval) -> io::Result<Duration> {
    let seconds = nonnegative(value.seconds)?;
    let micros = nonnegative(value.microseconds)?;
    if micros >= 1_000_000 {
        return Err(malformed());
    }
    Ok(Duration::new(seconds, (micros * 1000) as u32))
}

impl ProcessResourceUsage {
    pub fn snapshot() -> io::Result<Self> {
        Self::decode(read_own_usage(RUSAGE_SELF)?)
    }

    fn decode(usage: Usage) -> io::Result<Self> {
        Ok(Self {
            user_cpu: time(usage.user)?,
            kernel_cpu: time(usage.system)?,
            minor_faults: nonnegative(usage.minor_faults)?,
            major_faults: nonnegative(usage.major_faults)?,
            voluntary_switches: nonnegative(usage.voluntary_switches)?,
            involuntary_switches: nonnegative(usage.involuntary_switches)?,
            peak_resident_bytes: nonnegative(usage.max_rss_kib)?
                .checked_mul(1024)
                .ok_or_else(malformed)?,
        })
    }

    /// Compare two snapshots from this same process. Peak RSS does not
    /// appear in the delta, since a high-water mark isn't a memory counter.
    pub fn since(self, earlier: Self) -> io::Result<ProcessResourceDelta> {
        let counter = |current: u64, old| current.checked_sub(old).ok_or_else(malformed);
        Ok(ProcessResourceDelta {
            user_cpu: self
                .user_cpu
                .checked_sub(earlier.user_cpu)
                .ok_or_else(malformed)?,
            kernel_cpu: self
                .kernel_cpu
                .checked_sub(earlier.kernel_cpu)
                .ok_or_else(malformed)?,
            minor_faults: counter(self.minor_faults, earlier.minor_faults)?,
            major_faults: counter(self.major_faults, earlier.major_faults)?,
            voluntary_switches: counter(self.voluntary_switches, earlier.voluntary_switches)?,
            involuntary_switches: counter(self.involuntary_switches, earlier.involuntary_switches)?,
        })
    }
}

fn read_own_usage(who: i32) -> io::Result<Usage> {
    let mut usage = Usage::default();
    // SAFETY: private caller supplies only fixed own-process or own-thread
    // selectors, and a live NDK-compatible output lives for the whole call.
    if unsafe { getrusage(who, &mut usage) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(usage)
}

/// One window of this worker's CPU time, faults and context switches.
/// Process-wide peak RSS is deliberately not a worker metric.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkerResourceDelta {
    pub user_cpu: Duration,
    pub kernel_cpu: Duration,
    pub minor_faults: u64,
    pub major_faults: u64,
    pub voluntary_switches: u64,
    pub involuntary_switches: u64,
}

/// Immutable measurement tied to one Rust thread identity. It can be
/// sent to another thread for analysis, but subtraction never crosses workers.
#[derive(Clone, Debug)]
pub struct WorkerResourceUsage {
    thread: std::thread::ThreadId,
    values: WorkerResourceDelta,
}

impl WorkerResourceUsage {
    /// Observe only the calling worker; no OS thread ID is accepted.
    pub fn snapshot() -> io::Result<Self> {
        let usage = read_own_usage(RUSAGE_THREAD)?;
        Ok(Self {
            thread: std::thread::current().id(),
            values: WorkerResourceDelta {
                user_cpu: time(usage.user)?,
                kernel_cpu: time(usage.system)?,
                minor_faults: nonnegative(usage.minor_faults)?,
                major_faults: nonnegative(usage.major_faults)?,
                voluntary_switches: nonnegative(usage.voluntary_switches)?,
                involuntary_switches: nonnegative(usage.involuntary_switches)?,
            },
        })
    }

    pub fn since(&self, earlier: &Self) -> io::Result<WorkerResourceDelta> {
        if self.thread != earlier.thread {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "resource samples belong to different workers",
            ));
        }
        let (now, before) = (self.values, earlier.values);
        let count = |current: u64, old| current.checked_sub(old).ok_or_else(malformed);
        Ok(WorkerResourceDelta {
            user_cpu: now
                .user_cpu
                .checked_sub(before.user_cpu)
                .ok_or_else(malformed)?,
            kernel_cpu: now
                .kernel_cpu
                .checked_sub(before.kernel_cpu)
                .ok_or_else(malformed)?,
            minor_faults: count(now.minor_faults, before.minor_faults)?,
            major_faults: count(now.major_faults, before.major_faults)?,
            voluntary_switches: count(now.voluntary_switches, before.voluntary_switches)?,
            involuntary_switches: count(now.involuntary_switches, before.involuntary_switches)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_actual_thread_counters_without_mixing_workers() {
        let (first, last) = std::thread::spawn(|| {
            let first = WorkerResourceUsage::snapshot().unwrap();
            std::thread::yield_now();
            let last = WorkerResourceUsage::snapshot().unwrap();
            (first, last)
        })
        .join()
        .unwrap();
        last.since(&first).unwrap();
        let other = WorkerResourceUsage::snapshot().unwrap();
        assert_eq!(
            other.since(&last).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let mut inconsistent = last.clone();
        inconsistent.values.voluntary_switches = u64::MAX;
        assert_eq!(
            last.since(&inconsistent).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn usage_conversion_keeps_peak_separate_and_rejects_invalid_counters() {
        let before = ProcessResourceUsage::decode(Usage {
            max_rss_kib: 10,
            ..Usage::default()
        })
        .unwrap();
        let after = ProcessResourceUsage::decode(Usage {
            user: Timeval {
                seconds: 1,
                microseconds: 2,
            },
            max_rss_kib: 12,
            voluntary_switches: 7,
            ..Usage::default()
        })
        .unwrap();
        assert_eq!(before.peak_resident_bytes, 10 * 1024);
        assert_eq!(after.peak_resident_bytes, 12 * 1024);
        let delta = after.since(before).unwrap();
        assert_eq!(delta.user_cpu, Duration::from_micros(1_000_002));
        assert_eq!(delta.voluntary_switches, 7);
        assert!(before.since(after).is_err());
        assert!(time(Timeval {
            seconds: 0,
            microseconds: 1_000_000
        })
        .is_err());
        assert!(ProcessResourceUsage::decode(Usage {
            minor_faults: -1,
            ..Usage::default()
        })
        .is_err());
        let first = ProcessResourceUsage::snapshot().unwrap();
        let second = ProcessResourceUsage::snapshot().unwrap();
        assert!(second.peak_resident_bytes >= first.peak_resident_bytes);
        second.since(first).unwrap();
    }
}
