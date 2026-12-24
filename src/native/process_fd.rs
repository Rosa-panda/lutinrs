//! Count descriptors in the current process without reading symlink targets.
use core::{
    ffi::{c_char, c_int, c_void, CStr},
    mem::offset_of,
    ptr::NonNull,
};
use std::{fmt, io};

// https://android.googlesource.com/platform/bionic/+/refs/tags/android-15.0.0_r1/libc/include/dirent.h
// Bionic Android 15 __DIRENT64_BODY has the same readdir64
// prefix on the GNU test host. Only the NUL-terminated name is borrowed;
// readdir64 may return a record shorter than the full C struct.
#[repr(C)]
struct Dirent64Prefix {
    inode: u64,
    offset: i64,
    reclen: u16,
    kind: u8,
    name: [c_char; 0],
}
const NAME_OFFSET: usize = offset_of!(Dirent64Prefix, name);
const _: () = assert!(NAME_OFFSET == 19);

#[link(name = "c")]
unsafe extern "C" {
    fn opendir(path: *const c_char) -> *mut c_void;
    fn readdir64(dir: *mut c_void) -> *const c_void;
    fn dirfd(dir: *mut c_void) -> c_int;
    fn closedir(dir: *mut c_void) -> c_int;
    #[cfg_attr(target_os = "android", link_name = "__errno")]
    #[cfg_attr(not(target_os = "android"), link_name = "__errno_location")]
    fn errno_slot() -> *mut c_int;
}

// Bionic and the GNU test host use two unsigned 64-bit limit words.
// GNU resource/sys/resource.h declares an int parameter without GNU extensions.
#[repr(C)]
#[derive(Default)]
struct NativeFdLimits {
    soft: u64,
    hard: u64,
}

#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
#[link(name = "c")]
unsafe extern "C" {
    fn getrlimit64(resource: c_int, result: *mut NativeFdLimits) -> c_int;
}

struct Directory(NonNull<c_void>);
impl Drop for Directory {
    fn drop(&mut self) {
        // SAFETY: this guard exclusively owns the successful opendir result.
        unsafe { closedir(self.0.as_ptr()) };
    }
}

/// One nofile limit reported by Android for the current app process.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessFdLimit {
    Finite(u64),
    Unlimited,
}

/// Soft and hard descriptor number limits. These are not promises that
/// opening a file will succeed and querying them changes no process state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessFdLimits {
    pub soft: ProcessFdLimit,
    pub hard: ProcessFdLimit,
}

impl ProcessFdLimits {
    fn decode(limits: NativeFdLimits) -> io::Result<Self> {
        let bounded = |value| if value == u64::MAX { ProcessFdLimit::Unlimited } else {
            ProcessFdLimit::Finite(value)
        };
        if limits.soft > limits.hard {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "soft descriptor limit exceeds hard limit"));
        }
        Ok(Self { soft: bounded(limits.soft), hard: bounded(limits.hard) })
    }

    /// Query the calling process's current limits without opening a new
    /// descriptor. This also works when a procfs census cannot open a directory.
    pub fn snapshot() -> io::Result<Self> {
        const RLIMIT_NOFILE: c_int = 7;
        let mut result = NativeFdLimits::default();
        // SAFETY: exact Bionic layout and a live writable result. This
        // get-only API accepts no target PID or new resource settings.
        if unsafe { getrlimit64(RLIMIT_NOFILE, &mut result) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Self::decode(result)
    }
}

/// Bounded process census with its observed nofile limits. Descriptors
/// already open above a lowered soft limit need not disappear, so the
/// total is deliberately separate from the count below that threshold.
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessFdPressure {
    pub limits: ProcessFdLimits,
    pub open_descriptors: usize,
    /// None for an unlimited threshold. Excludes the census's own descriptor.
    pub open_below_soft_limit: Option<usize>,
}

#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
impl ProcessFdPressure {
    /// Observe limits before and after one bounded census. Reject a visible
    /// change instead of mixing different limits. Concurrent opens/closes
    /// make the count non-atomic even if the two limit samples agree.
    pub fn snapshot(max_descriptors: usize) -> io::Result<Self> {
        let limits = ProcessFdLimits::snapshot()?;
        let soft = match limits.soft {
            ProcessFdLimit::Finite(value) => Some(value),
            ProcessFdLimit::Unlimited => None,
        };
        let census = Census::scan(max_descriptors, soft)?;
        if ProcessFdLimits::snapshot()? != limits {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "descriptor limits changed during census"));
        }
        Ok(Self {
            limits,
            open_descriptors: census.open,
            open_below_soft_limit: soft.map(|_| census.below_soft),
        })
    }
}

/// Descriptor census exceeded the caller's count limit, without returning a
/// partial result. This is the cause of a specific `io::ErrorKind::InvalidData`;
/// callers can downcast the inner error instead of matching a message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessFdBudgetExceeded {
    pub max_descriptors: usize,
}

impl fmt::Display for ProcessFdBudgetExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "descriptor count exceeds budget of {}", self.max_descriptors)
    }
}

impl std::error::Error for ProcessFdBudgetExceeded {}

/// Bounded sample of this process's open descriptor count, including sockets and
/// pipes. It is not atomic with concurrent opens or closes. No descriptor
/// numbers, linked paths, or other processes' data are exposed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessFdSnapshot {
    pub open_descriptors: usize,
}

impl ProcessFdSnapshot {
    /// Read `/proc/self/fd` without following any entry or including the
    /// directory stream's own descriptor. Returns InvalidInput for a zero
    /// budget, or InvalidData with a [`ProcessFdBudgetExceeded`] cause when
    /// the count exceeds the budget. Never returns a partial count. Procfs and I/O errors otherwise propagate. Use this
    /// off the UI or real-time audio thread, especially with a large budget.
    pub fn snapshot(max_descriptors: usize) -> io::Result<Self> {
        let count = Census::scan(max_descriptors, None)?;
        Ok(Self { open_descriptors: count.open })
    }
}

#[derive(Debug, Default)]
struct Census {
    open: usize,
    below_soft: usize,
    soft: Option<u64>,
    scanner_seen: bool,
}

impl Census {
    fn scan(max_descriptors: usize, soft: Option<u64>) -> io::Result<Self> {
        if max_descriptors == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "zero descriptor budget"));
        }
        // SAFETY: fixed, NUL-terminated own-process path.
        let dir = Directory(
            NonNull::new(unsafe { opendir(c"/proc/self/fd".as_ptr()) })
                .ok_or_else(io::Error::last_os_error)?,
        );
        // SAFETY: directory is live until the guard drops.
        let scanner = unsafe { dirfd(dir.0.as_ptr()) };
        if scanner < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut count = Self { soft, ..Self::default() };
        loop {
            // SAFETY: errno is thread-local. The stream is exclusive. POSIX
            // requires zeroing errno before distinguishing readdir EOF from error.
            let entry = unsafe {
                *errno_slot() = 0;
                readdir64(dir.0.as_ptr())
            };
            if entry.is_null() {
                // SAFETY: no intervening libc operation on this thread.
                let errno = unsafe { *errno_slot() };
                return if errno == 0 {
                    count.finish()
                } else {
                    Err(io::Error::from_raw_os_error(errno))
                };
            }
            // SAFETY: readdir64 provides a valid terminated name at the checked
            // ABI offset; the borrow ends before the next readdir64 call.
            let name = unsafe { CStr::from_ptr(entry.cast::<c_char>().add(NAME_OFFSET)) };
            count.record(name.to_bytes(), scanner, max_descriptors)?;
        }
    }
    fn record(&mut self, name: &[u8], scanner: c_int, budget: usize) -> io::Result<()> {
        if name == b"." || name == b".." {
            return Ok(());
        }
        let number = (!name.is_empty() && name.iter().all(u8::is_ascii_digit))
            .then(|| {
                name.iter().try_fold(0_i32, |acc, digit| {
                    acc.checked_mul(10)?.checked_add(i32::from(digit - b'0'))
                })
            })
            .flatten()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid proc descriptor entry"))?;
        if number == scanner {
            if self.scanner_seen {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "duplicate scanner descriptor"));
            }
            self.scanner_seen = true;
        } else if self.open >= budget {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                ProcessFdBudgetExceeded { max_descriptors: budget },
            ));
        } else {
            self.open += 1;
            if self.soft.is_some_and(|limit| (number as u64) < limit) {
                self.below_soft += 1;
            }
        }
        Ok(())
    }

    fn finish(self) -> io::Result<Self> {
        if !self.scanner_seen {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "scanner descriptor absent from proc fd table"));
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_finite_limits_unlimited_and_preexisting_high_descriptors() {
        let limits = ProcessFdLimits::decode(NativeFdLimits { soft: 5, hard: u64::MAX }).unwrap();
        assert_eq!(limits, ProcessFdLimits { soft: ProcessFdLimit::Finite(5), hard: ProcessFdLimit::Unlimited });
        assert_eq!(ProcessFdLimits::decode(NativeFdLimits { soft: u64::MAX, hard: 5 }).unwrap_err().kind(), io::ErrorKind::InvalidData);
        let mut count = Census { soft: Some(5), ..Census::default() };
        for descriptor in [b"0".as_slice(), b"2", b"4", b"5", b"80"] {
            count.record(descriptor, 2, 5).unwrap();
        }
        let count = count.finish().unwrap();
        assert_eq!((count.open, count.below_soft), (4, 2));
    }

    #[test]
    fn counts_real_descriptors_but_not_the_scanner_and_rejects_over_budget() {
        let mut count = Census::default();
        for name in [b".".as_slice(), b"..", b"0", b"72", b"2147483647"] {
            count.record(name, 72, 2).unwrap();
        }
        let exceeded = count.record(b"2147483646", 72, 2).unwrap_err();
        assert_eq!(exceeded.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            exceeded.get_ref().and_then(|e| e.downcast_ref::<ProcessFdBudgetExceeded>()),
            Some(&ProcessFdBudgetExceeded { max_descriptors: 2 }),
        );
        let malformed = count.record(b"invalid", 72, 2).unwrap_err();
        assert_eq!(malformed.kind(), io::ErrorKind::InvalidData);
        assert!(malformed.get_ref().unwrap().downcast_ref::<ProcessFdBudgetExceeded>().is_none());
        assert_eq!(count.finish().unwrap().open, 2);
    }

    #[test]
    fn rejects_empty_invalid_overflowing_or_missing_scanner_entries() {
        let mut count = Census::default();
        for name in [b"".as_slice(), b"-1", b"99a", b"2147483648"] {
            assert_eq!(count.record(name, 3, 5).unwrap_err().kind(), io::ErrorKind::InvalidData);
        }
        assert_eq!(count.finish().unwrap_err().kind(), io::ErrorKind::InvalidData);
        let mut count = Census::default();
        count.record(b"3", 3, 1).unwrap();
        assert_eq!(count.record(b"3", 3, 1).unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn real_nofile_limits_match_own_procfs() {
        let contents = std::fs::read_to_string("/proc/self/limits").unwrap();
        let counts = contents.lines().find_map(|line| line.strip_prefix("Max open files")).unwrap();
        let mut counts = counts.split_whitespace();
        let decode = |code: &str| if code == "unlimited" {
            ProcessFdLimit::Unlimited
        } else {
            ProcessFdLimit::Finite(code.parse().unwrap())
        };
        let expected = ProcessFdLimits {
            soft: decode(counts.next().unwrap()),
            hard: decode(counts.next().unwrap()),
        };
        assert_eq!(ProcessFdLimits::snapshot().unwrap(), expected);
        let sampled = ProcessFdPressure::snapshot(65_536).unwrap();
        assert_eq!(sampled.limits, expected);
        match (expected.soft, sampled.open_below_soft_limit) {
            (ProcessFdLimit::Unlimited, None) => {}
            (ProcessFdLimit::Finite(limit), Some(open)) => {
                assert!(open <= sampled.open_descriptors && open as u64 <= limit);
            }
            _ => panic!("inconsistent descriptor threshold"),
        }
    }

    #[test]
    fn counts_host_descriptors_and_rejects_zero_budget() {
        assert!(ProcessFdSnapshot::snapshot(65_536).unwrap().open_descriptors >= 1);
        assert_eq!(ProcessFdSnapshot::snapshot(0).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }
}
