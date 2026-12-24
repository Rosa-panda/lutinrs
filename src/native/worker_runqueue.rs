//! Bounded read-only Linux scheduler accounting for the calling thread.
use std::{fs::File, io::{self, Read}, thread::ThreadId, time::Duration};

const MAX_RECORD: usize = 96;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WorkerRunQueueCounters {
    pub running: Duration,
    pub runnable_wait: Duration,
    pub scheduling_slices: u64,
}

/// A point-in-time kernel reading tied to one Rust worker identity.
#[derive(Clone, Debug)]
pub struct WorkerRunQueueUsage {
    owner: ThreadId,
    value: WorkerRunQueueCounters,
}

fn malformed() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid calling-thread schedstat counters")
}

fn decimal(field: &[u8]) -> Option<u64> {
    field.iter().try_fold(0_u64, |current, &byte| {
        if !byte.is_ascii_digit() { return None; }
        current.checked_mul(10)?.checked_add(u64::from(byte - b'0'))
    })
}

fn decode(record: &[u8]) -> io::Result<Option<WorkerRunQueueCounters>> {
    let mut fields = record.split(u8::is_ascii_whitespace).filter(|field| !field.is_empty());
    let runtime = fields.next().and_then(decimal).ok_or_else(malformed)?;
    let wait = fields.next().and_then(decimal).ok_or_else(malformed)?;
    let slices = fields.next().and_then(decimal).ok_or_else(malformed)?;
    if fields.next().is_some() { return Err(malformed()); }
    // Linux can emit 0 0 0 when scheduler accounting is switched off.
    // Do not report this ambiguous row as a measurement of inactivity.
    if runtime == 0 && wait == 0 && slices == 0 { return Ok(None); }
    Ok(Some(WorkerRunQueueCounters {
        running: Duration::from_nanos(runtime),
        runnable_wait: Duration::from_nanos(wait),
        scheduling_slices: slices,
    }))
}

impl WorkerRunQueueUsage {
    /// Read only `/proc/thread-self/schedstat` for this calling worker.
    /// None means a valid all-zero row, ambiguous between disabled
    /// accounting and zero counters. Missing/denied procfs is an I/O
    /// error, and no global accounting switch is queried or modified.
    pub fn snapshot() -> io::Result<Option<Self>> {
        let mut file = File::open("/proc/thread-self/schedstat")?;
        let mut record = [0_u8; MAX_RECORD + 1];
        let mut size = 0;
        while size < record.len() {
            match file.read(&mut record[size..]) {
                Ok(0) => break,
                Ok(n) => size += n,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        if size > MAX_RECORD { return Err(malformed()); }
        Ok(decode(&record[..size])?.map(|value| Self { owner: std::thread::current().id(), value }))
    }

    pub const fn counters(&self) -> WorkerRunQueueCounters {
        self.value
    }

    /// Subtract two readings from the same worker only. Reject counter
    /// regression instead of silently wrapping or fabricating a delta.
    pub fn since(&self, earlier: &Self) -> io::Result<WorkerRunQueueCounters> {
        if self.owner != earlier.owner {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "schedstat readings belong to different workers"));
        }
        Ok(WorkerRunQueueCounters {
            running: self.value.running.checked_sub(earlier.value.running).ok_or_else(malformed)?,
            runnable_wait: self.value.runnable_wait.checked_sub(earlier.value.runnable_wait).ok_or_else(malformed)?,
            scheduling_slices: self.value.scheduling_slices.checked_sub(earlier.value.scheduling_slices).ok_or_else(malformed)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_bad_schedstat_shape_and_keeps_all_zero_ambiguous() {
        assert_eq!(decode(b"0 0 0\n").unwrap(), None);
        assert_eq!(decode(b"2000001 34 5\n").unwrap(), Some(WorkerRunQueueCounters {
            running: Duration::from_nanos(2_000_001),
            runnable_wait: Duration::from_nanos(34),
            scheduling_slices: 5,
        }));
        for raw in [b"1 2".as_slice(), b"1 2 3 4", b"1 -2 3", b"18446744073709551616 1 1"] {
            assert_eq!(decode(raw).unwrap_err().kind(), io::ErrorKind::InvalidData);
        }
    }

    #[test]
    fn schedstat_delta_refuses_regression_and_different_workers() {
        let a = decode(b"5 8 2").unwrap().unwrap();
        let b = decode(b"7 11 2").unwrap().unwrap();
        let before = WorkerRunQueueUsage { owner: std::thread::current().id(), value: a };
        let now = WorkerRunQueueUsage { owner: before.owner, value: b };
        assert_eq!(now.since(&before).unwrap(), WorkerRunQueueCounters {
            running: Duration::from_nanos(2),
            runnable_wait: Duration::from_nanos(3),
            scheduling_slices: 0,
        });
        assert_eq!(before.since(&now).unwrap_err().kind(), io::ErrorKind::InvalidData);
        let other = std::thread::spawn(move || WorkerRunQueueUsage { owner: std::thread::current().id(), value: b })
            .join().unwrap();
        assert_eq!(other.since(&before).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        match WorkerRunQueueUsage::snapshot() {
            Ok(_) => {}
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied) => {}
            Err(error) => panic!("could not read bounded Linux schedstat: {error}"),
        }
    }
}
