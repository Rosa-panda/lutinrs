//! Owned sync-file descriptors emitted by this app's native graphics APIs.
use super::{fence_wait::wait_until_ready, SyncFenceStatus};
use core::{
    ffi::{c_char, CStr},
    ptr::{self, NonNull},
};
use std::{
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
    time::{Duration, Instant},
};

// Public API26 libsync. Read aggregate status only, not native driver data.
#[repr(C)]
struct SyncFileInfo {
    name: [u8; 32],
    status: i32,
    flags: u32,
    num_fences: u32,
    pad: u32,
    fence_infos: u64,
}
#[link(name = "sync")]
unsafe extern "C" {
    fn sync_merge(name: *const c_char, left: i32, right: i32) -> i32;
    fn sync_file_info(fd: i32) -> *mut SyncFileInfo;
    fn sync_file_info_free(info: *mut SyncFileInfo);
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    returned: i16,
}
#[link(name = "c")]
unsafe extern "C" {
    fn poll(fds: *mut PollFd, count: u32, timeout_ms: i32) -> i32;
}
const POLLIN: i16 = 1;
const POLLERR: i16 = 8;
const POLLHUP: i16 = 16;
const POLLNVAL: i16 = 32;

/// One independently owned descriptor for an app GPU, CPU-unlock or
/// compositor fence. It is not proof that any particular resource is ready.
pub struct NativeSyncFence(OwnedFd);
impl NativeSyncFence {
    pub(super) fn from_native_owned(fd: OwnedFd) -> Self {
        Self(fd)
    }

    /// Independently own another reference to this same synchronization.
    pub fn try_clone(&self) -> io::Result<Self> {
        self.0.try_clone().map(Self)
    }

    /// Transfer the descriptor to an app native event loop or other owner.
    /// Pairing it with a buffer's acquire fence requires that buffer's
    /// synchronization contract; this does not validate such a pairing.
    pub fn into_fd(self) -> OwnedFd {
        self.0
    }

    /// Merge two owned Android sync-file dependencies without consuming either
    /// input or waiting in this thread. Android may deduplicate signaled
    /// points. The new descriptor is owned even if it aliases an input's
    /// sync file. This is not a readiness proof, nor does it validate which
    /// resources the two inputs protect. Check relevant errors on inputs.
    pub fn merge(&self, name: &CStr, other: &Self) -> io::Result<Self> {
        if name.is_empty() || name.to_bytes().len() >= 32 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "sync name must be 1..31 bytes",
            ));
        }
        // SAFETY: the C name and two typed live sync-file descriptors remain
        // valid during the native call. Android transfers only the result.
        let fd = unsafe { sync_merge(name.as_ptr(), self.0.as_raw_fd(), other.0.as_raw_fd()) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: sync_merge returned a distinct owned descriptor.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    /// Wait at most the given monotonic duration, rounded up to poll's
    /// millisecond resolution; scheduling may delay return. A zero
    /// timeout is a nonblocking readiness probe. Keep blocking waits on
    /// a worker, not the Android UI or a real-time audio callback.
    ///
    /// Readiness alone is not success: consult the actual libsync status
    /// after readiness, because an errored dma-fence also wakes poll.
    pub fn wait_for_signal(&self, timeout: Duration) -> io::Result<SyncFenceStatus> {
        let ready = wait_until_ready(timeout, Instant::now, |timeout_ms| {
            let mut fd = PollFd {
                fd: self.0.as_raw_fd(),
                events: POLLIN,
                returned: 0,
            };
            // SAFETY: exactly one writable pollfd; the owned fence remains live.
            let result = unsafe { poll(&mut fd, 1, timeout_ms) };
            if result < 0 {
                return Err(io::Error::last_os_error());
            }
            if result == 0 {
                return Ok(false);
            }
            if fd.returned & POLLNVAL != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "invalid native fence descriptor",
                ));
            }
            if fd.returned & (POLLIN | POLLERR | POLLHUP) == 0 {
                return Err(io::Error::other("unexpected native fence readiness"));
            }
            Ok(true)
        })?;
        if ready {
            self.status()
        } else {
            Ok(SyncFenceStatus::Pending)
        }
    }

    /// Query the aggregate status without blocking for signal. This may
    /// allocate native metadata, so use FD readiness for repeated waiting.
    pub fn status(&self) -> io::Result<SyncFenceStatus> {
        let info = NonNull::new(unsafe { sync_file_info(self.0.as_raw_fd()) })
            .ok_or_else(io::Error::last_os_error)?;
        // SAFETY: live libsync result, copy only the initialized field.
        let status = unsafe { ptr::addr_of!((*info.as_ptr()).status).read() };
        unsafe {
            sync_file_info_free(info.as_ptr());
        }
        Ok(SyncFenceStatus::from_native(status))
    }
}
impl AsFd for NativeSyncFence {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
