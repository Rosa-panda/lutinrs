//! Read-only scheduler diagnostics for the current Linux/Android thread.
use core::ffi::c_int;
use std::io;

const PRIO_PROCESS: c_int = 0;
const RESET_ON_FORK: c_int = 0x4000_0000;

#[repr(C)]
struct SchedParam {
    priority: c_int,
}
const _: () = assert!(core::mem::size_of::<SchedParam>() == core::mem::size_of::<c_int>());

#[link(name = "c")]
unsafe extern "C" {
    fn sched_getscheduler(pid: c_int) -> c_int;
    fn sched_getparam(pid: c_int, param: *mut SchedParam) -> c_int;
    fn getpriority(which: c_int, id: u32) -> c_int;
    #[cfg(target_os = "android")]
    fn __errno() -> *mut c_int;
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn __errno_location() -> *mut c_int;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeThreadPolicy {
    Normal,
    Fifo,
    RoundRobin,
    Batch,
    Idle,
    Deadline,
    Unrecognized(i32),
}

fn decode_policy(raw: i32) -> (NativeThreadPolicy, bool) {
    let policy = match raw & !RESET_ON_FORK {
        0 => NativeThreadPolicy::Normal,
        1 => NativeThreadPolicy::Fifo,
        2 => NativeThreadPolicy::RoundRobin,
        3 => NativeThreadPolicy::Batch,
        5 => NativeThreadPolicy::Idle,
        6 => NativeThreadPolicy::Deadline,
        other => NativeThreadPolicy::Unrecognized(other),
    };
    (policy, raw & RESET_ON_FORK != 0)
}

fn decode_nice(value: i32, errno: i32) -> io::Result<i8> {
    // -1 is a valid nice value, so it only represents syscall failure
    // when libc also wrote an errno into the freshly cleared slot.
    if value == -1 && errno != 0 {
        return Err(io::Error::from_raw_os_error(errno));
    }
    if !(-20..=19).contains(&value) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unexpected Linux nice value"));
    }
    Ok(value as i8)
}

fn read_nice() -> io::Result<i8> {
    #[cfg(target_os = "android")]
    let errno = unsafe { __errno() };
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    let errno = unsafe { __errno_location() };
    if errno.is_null() {
        return Err(io::Error::other("libc did not provide a thread-local errno slot"));
    }
    // SAFETY: libc provides the current thread's own writable errno cell.
    // Read it immediately after getpriority, then restore the saved value.
    // PRIO_PROCESS/id=0 means this calling thread under Linux.
    let (nice, failure) = unsafe {
        let saved = errno.read();
        errno.write(0);
        let nice = getpriority(PRIO_PROCESS, 0);
        let failure = errno.read();
        errno.write(saved);
        (nice, failure)
    };
    decode_nice(nice, failure)
}

fn read_policy() -> io::Result<i32> {
    // SAFETY: pid=0 asks for the calling thread; no foreign PID is accepted.
    let policy = unsafe { sched_getscheduler(0) };
    if policy < 0 { Err(io::Error::last_os_error()) } else { Ok(policy) }
}

/// Three read-only observations of the current native thread.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeThreadScheduling {
    pub policy: NativeThreadPolicy,
    pub reset_on_fork: bool,
    /// Kernel sched_getparam priority, distinct from the nice adjustment.
    pub priority: u32,
    pub nice: i8,
}

impl NativeThreadScheduling {
    /// Inspect the calling thread without setting scheduler policy or nice.
    /// WouldBlock means the scheduler policy changed across the observations.
    /// Even with a stable policy the reads are sequential, not a guarantee
    /// of an atomic snapshot or future thread treatment.
    pub fn snapshot() -> io::Result<Self> {
        let raw = read_policy()?;
        let mut param = SchedParam { priority: 0 };
        // SAFETY: pid=0 and one live C struct exactly matching sched_param.
        if unsafe { sched_getparam(0, &mut param) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let nice = read_nice()?;
        if read_policy()? != raw {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "scheduler policy changed during snapshot"));
        }
        let (policy, reset_on_fork) = decode_policy(raw);
        let priority = u32::try_from(param.priority)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "negative scheduler priority"))?;
        Ok(Self { policy, reset_on_fork, priority, nice })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nice_negative_one_requires_errno_and_policy_retains_unknown() {
        assert_eq!(decode_nice(-1, 0).unwrap(), -1);
        assert_eq!(decode_nice(-1, 3).unwrap_err().raw_os_error(), Some(3));
        assert_eq!(decode_nice(20, 0).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(decode_policy(RESET_ON_FORK | 2), (NativeThreadPolicy::RoundRobin, true));
        assert_eq!(decode_policy(17), (NativeThreadPolicy::Unrecognized(17), false));
    }

    #[test]
    fn reads_current_worker_scheduling_without_changing_it() {
        let measured = std::thread::spawn(|| {
            let a = NativeThreadScheduling::snapshot().unwrap();
            let b = NativeThreadScheduling::snapshot().unwrap();
            assert_eq!(a, b);
            assert!((-20..=19).contains(&b.nice));
        });
        measured.join().unwrap();
    }
}
