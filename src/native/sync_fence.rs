//! Owned sync-file descriptors emitted by this app's native graphics APIs.
use super::{
    event_counter::NativeEventCounter,
    fence_wait::{
        read_or_cancel_once, read_or_terminal_once, wait_until_ready, CancellableReadiness,
    },
    SyncFenceStatus,
};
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

/// Result of a cancellable wait on an app-owned GPU/native sync file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CancellableSyncFenceWait {
    TimedOut,
    Cancelled,
    Observed(SyncFenceStatus),
}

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
            read_or_terminal_once(self.0.as_fd(), timeout_ms)
        })?;
        if ready {
            self.status()
        } else {
            Ok(SyncFenceStatus::Pending)
        }
    }

    /// Wait for this app's sync file and a dedicated event counter together.
    /// Cancellation wins when both are ready in the same poll. It does not
    /// drain the counter, modify the fence or cancel already queued GPU work.
    /// A subsequent wait may still observe the fence's native status.
    /// A positive timeout is for workers, not UI or real-time callbacks.
    pub fn wait_cancellable(
        &self,
        timeout: Duration,
        cancellation: &NativeEventCounter,
    ) -> io::Result<CancellableSyncFenceWait> {
        let mut observed = None;
        wait_until_ready(timeout, Instant::now, |millis| {
            observed =
                match read_or_cancel_once(self.0.as_fd(), cancellation.borrowed_poll_fd(), millis)?
                {
                    CancellableReadiness::Pending => None,
                    CancellableReadiness::Cancelled => Some(CancellableSyncFenceWait::Cancelled),
                    CancellableReadiness::Ready => {
                        Some(CancellableSyncFenceWait::Observed(self.status()?))
                    }
                };
            Ok(observed.is_some())
        })?;
        Ok(observed.unwrap_or(CancellableSyncFenceWait::TimedOut))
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
