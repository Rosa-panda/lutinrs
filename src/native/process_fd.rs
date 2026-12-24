//! Count descriptors in the current process without reading symlink targets.
use core::{
    ffi::{c_char, c_int, c_void, CStr},
    mem::offset_of,
    ptr::NonNull,
};
use std::io;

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

struct Directory(NonNull<c_void>);
impl Drop for Directory {
    fn drop(&mut self) {
        // SAFETY: this guard exclusively owns the successful opendir result.
        unsafe { closedir(self.0.as_ptr()) };
    }
}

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
    /// budget or InvalidData when the count exceeds the budget; never returns
    /// a partial count. Procfs and I/O errors otherwise propagate. Use this
    /// off the UI or real-time audio thread, especially with a large budget.
    pub fn snapshot(max_descriptors: usize) -> io::Result<Self> {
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
        let mut count = Census::default();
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
}

#[derive(Default)]
struct Census {
    open: usize,
    scanner_seen: bool,
}

impl Census {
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
            return Err(io::Error::new(io::ErrorKind::InvalidData, "descriptor count exceeds budget"));
        } else {
            self.open += 1;
        }
        Ok(())
    }

    fn finish(self) -> io::Result<ProcessFdSnapshot> {
        if !self.scanner_seen {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "scanner descriptor absent from proc fd table"));
        }
        Ok(ProcessFdSnapshot { open_descriptors: self.open })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_real_descriptors_but_not_the_scanner_and_rejects_over_budget() {
        let mut count = Census::default();
        for name in [b".".as_slice(), b"..", b"0", b"72", b"2147483647"] {
            count.record(name, 72, 2).unwrap();
        }
        assert_eq!(count.record(b"2147483646", 72, 2).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(count.finish().unwrap().open_descriptors, 2);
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
    fn counts_host_descriptors_and_rejects_zero_budget() {
        assert!(ProcessFdSnapshot::snapshot(65_536).unwrap().open_descriptors >= 1);
        assert_eq!(ProcessFdSnapshot::snapshot(0).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }
}
