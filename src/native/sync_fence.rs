//! Owned sync-file descriptors emitted by this app's native graphics APIs.
use super::SyncFenceStatus;
use core::ptr::{self, NonNull};
use std::{
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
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
    fn sync_file_info(fd: i32) -> *mut SyncFileInfo;
    fn sync_file_info_free(info: *mut SyncFileInfo);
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
