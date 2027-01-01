//! Owned sync-file descriptors emitted by this app's native graphics APIs.
use super::{
    event_counter::NativeEventCounter,
    fence_wait::{
        first_ready_in_mask, read_many_or_cancel_once, read_or_cancel_once, read_or_terminal_once,
        wait_until_ready,
        CancellableGroupReadiness, CancellableReadiness, MAX_POLL_READ_GROUP,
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
const _: () = {
    assert!(core::mem::size_of::<SyncFileInfo>() == 56);
    assert!(core::mem::offset_of!(SyncFileInfo, status) == 32);
    assert!(core::mem::offset_of!(SyncFileInfo, num_fences) == 40);
    assert!(core::mem::offset_of!(SyncFileInfo, fence_infos) == 48);
};
// _IOWR('>', 4, struct sync_file_info), Android ARM/ARM64/x86/x86_64 UAPI.
const SYNC_IOC_FILE_INFO: i32 =
    ((3_u32 << 30) | ((core::mem::size_of::<SyncFileInfo>() as u32) << 16) | ((b'>' as u32) << 8) | 4) as i32;
const ENOTTY: i32 = 25;
const F_GETFD: i32 = 1;
const FD_CLOEXEC: i32 = 1;
#[link(name = "c")]
unsafe extern "C" {
    fn ioctl(fd: i32, request: i32, ...) -> i32;
    fn fcntl(fd: i32, command: i32, ...) -> i32;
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

pub const MAX_NATIVE_SYNC_FENCE_GROUP: usize = MAX_POLL_READ_GROUP;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyncFenceGroupWait {
    AllSignaled,
    TimedOut,
    Cancelled,
    Failed { index: usize, status: SyncFenceStatus },
}

/// One terminal fence observed by a bounded, cancellable native poll.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SyncFenceAnyWait {
    TimedOut,
    Cancelled,
    Observed { index: usize, status: SyncFenceStatus },
}

/// Aggregate sync-file status and native fence count. No driver names
/// or per-fence records are acquired.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeSyncFenceSummary {
    pub status: SyncFenceStatus,
    pub fence_count: u32,
}

/// A failed sync-file import still owns the original descriptor. Recover it
/// with `into_parts`; dropping the error closes the descriptor normally.
#[derive(Debug)]
pub struct SyncFenceAdoptionError {
    descriptor: OwnedFd,
    error: io::Error,
}

impl SyncFenceAdoptionError {
    pub fn into_parts(self) -> (OwnedFd, io::Error) {
        (self.descriptor, self.error)
    }
}

impl core::fmt::Display for SyncFenceAdoptionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "cannot adopt native sync file: {}", self.error)
    }
}

impl std::error::Error for SyncFenceAdoptionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// Old name of [`SyncFence`].
#[deprecated(note = "renamed to SyncFence")]
pub type NativeSyncFence = SyncFence;

/// One independently owned descriptor for an app GPU, CPU-unlock or
/// compositor fence. It is not proof that any particular resource is ready.
#[doc(alias = "android.hardware.SyncFence")]
#[doc(alias = "NativeSyncFence")]
pub struct SyncFence(OwnedFd);
impl SyncFence {
    pub(super) fn from_native_owned(fd: OwnedFd) -> Self {
        Self(fd)
    }

    /// Adopt a close-on-exec descriptor from the caller's own native producer.
    /// This checks the sync-file status contract without waiting, duplicating,
    /// changing flags, or making the descriptor eligible for a different
    /// buffer. The returned snapshot may be pending or errored.
    ///
    /// Recover the original descriptor with `SyncFenceAdoptionError::into_parts`
    /// if it is not a usable input to this adapter.
    pub fn adopt(fd: OwnedFd) -> Result<(Self, SyncFenceStatus), SyncFenceAdoptionError> {
        // SAFETY: F_GETFD takes no variadic argument and the caller explicitly
        // transferred this live descriptor. Do not retrofit FD_CLOEXEC.
        let flags = unsafe { fcntl(fd.as_raw_fd(), F_GETFD) };
        if flags < 0 {
            return Err(SyncFenceAdoptionError { descriptor: fd, error: io::Error::last_os_error() });
        }
        if flags & FD_CLOEXEC == 0 {
            return Err(SyncFenceAdoptionError {
                descriptor: fd,
                error: io::Error::new(io::ErrorKind::InvalidInput, "native sync file requires FD_CLOEXEC"),
            });
        }
        let fence = Self(fd);
        match fence.status() {
            Ok(status) => Ok((fence, status)),
            Err(error) => Err(SyncFenceAdoptionError { descriptor: fence.0, error }),
        }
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

    /// Observe one of up to eight app-owned fences without cloning or merging.
    /// If several are ready in the same poll, use the lowest slice index;
    /// this ordering does not identify which fence became ready first.
    /// Check only that fence's native terminal status, which may be an error.
    ///
    /// Cancellation wins when reported by the same poll. No descriptor is
    /// drained or consumed. A zero timeout still polls once.
    pub fn wait_any_cancellable(
        fences: &[&Self],
        timeout: Duration,
        cancellation: &NativeEventCounter,
    ) -> io::Result<SyncFenceAnyWait> {
        let descriptors = borrowed_fence_group(fences)?;
        let mut outcome = SyncFenceAnyWait::TimedOut;
        wait_until_ready(timeout, Instant::now, |millis| {
            let index = match read_many_or_cancel_once(
                &descriptors[..fences.len()], cancellation.borrowed_poll_fd(), millis,
            )? {
                CancellableGroupReadiness::Cancelled => {
                    outcome = SyncFenceAnyWait::Cancelled;
                    return Ok(true);
                }
                CancellableGroupReadiness::Ready(mask) => first_ready_in_mask(mask),
            };
            let Some(index) = index else { return Ok(false) };
            let status = fences[index].status()?;
            if status == SyncFenceStatus::Pending {
                return Err(io::Error::other("polled sync file is still pending"));
            }
            outcome = SyncFenceAnyWait::Observed { index, status };
            Ok(true)
        })?;
        Ok(outcome)
    }

    /// Wait on one to eight borrowed app-owned fences, without merging
    /// files or losing which dependency failed. AllSignaled is returned
    /// only after checking each native terminal status. Completed fences
    /// are excluded from subsequent polls within the same deadline.
    /// Cancellation wins in an observation containing both signals; it
    /// does not consume the cancellation counter or modify GPU work.
    pub fn wait_all_cancellable(
        fences: &[&Self],
        timeout: Duration,
        cancellation: &NativeEventCounter,
    ) -> io::Result<SyncFenceGroupWait> {
        let mut pending = borrowed_fence_group(fences)?;
        let mut count = fences.len();
        let mut outcome = SyncFenceGroupWait::TimedOut;
        wait_until_ready(timeout, Instant::now, |millis| {
            let ready = match read_many_or_cancel_once(
                &pending[..fences.len()], cancellation.borrowed_poll_fd(), millis,
            )? {
                CancellableGroupReadiness::Cancelled => {
                    outcome = SyncFenceGroupWait::Cancelled;
                    return Ok(true);
                }
                CancellableGroupReadiness::Ready(mask) => mask,
            };
            for (index, fence) in fences.iter().enumerate() {
                if ready & (1 << index) == 0 {
                    continue;
                }
                match fence.status()? {
                    SyncFenceStatus::Signaled => {
                        pending[index] = None;
                        count -= 1;
                    }
                    SyncFenceStatus::Pending => {
                        return Err(io::Error::other("polled sync file is still pending"));
                    }
                    status => {
                        outcome = SyncFenceGroupWait::Failed { index, status };
                        return Ok(true);
                    }
                }
            }
            if count == 0 {
                outcome = SyncFenceGroupWait::AllSignaled;
                Ok(true)
            } else {
                Ok(false)
            }
        })?;
        Ok(outcome)
    }

    /// Query the modern Linux sync-file header without requesting per-fence
    /// information. A kernel missing this ioctl returns its native error.
    pub fn kernel_summary(&self) -> io::Result<NativeSyncFenceSummary> {
        Self::kernel_summary_of(self.as_fd())
    }

    fn kernel_summary_of(fd: BorrowedFd<'_>) -> io::Result<NativeSyncFenceSummary> {
        // The zero count and null UAPI pointer request only the header.
        let mut info = SyncFileInfo {
            name: [0; 32], status: 0, flags: 0, num_fences: 0, pad: 0, fence_infos: 0,
        };
        // SAFETY: exact Android UAPI layout and live writable header. A
        // zero count tells the kernel not to write any pointed-to array.
        let status = unsafe { ioctl(fd.as_raw_fd(), SYNC_IOC_FILE_INFO, &mut info as *mut SyncFileInfo) };
        if status != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(NativeSyncFenceSummary {
            status: SyncFenceStatus::from_native(info.status),
            fence_count: info.num_fences,
        })
    }

    /// Query aggregate status without blocking for signal. Use one header
    /// ioctl on modern kernels; fall back to libsync only for legacy ENOTTY.
    pub fn status(&self) -> io::Result<SyncFenceStatus> {
        Self::status_of(self.as_fd())
    }

    /// Read status from a borrowed app-owned sync file, for example from
    /// a native Looper registration. This does not wait, duplicate or
    /// take ownership of the descriptor, or read per-fence driver data on
    /// a kernel that supports the header-only query.
    pub fn status_of(fd: BorrowedFd<'_>) -> io::Result<SyncFenceStatus> {
        match Self::kernel_summary_of(fd) {
            Ok(info) => return Ok(info.status),
            Err(error) if error.raw_os_error() == Some(ENOTTY) => {}
            Err(error) => return Err(error),
        }
        let info = NonNull::new(unsafe { sync_file_info(fd.as_raw_fd()) })
            .ok_or_else(io::Error::last_os_error)?;
        // SAFETY: live libsync result, copy only the initialized field.
        let status = unsafe { ptr::addr_of!((*info.as_ptr()).status).read() };
        unsafe {
            sync_file_info_free(info.as_ptr());
        }
        Ok(SyncFenceStatus::from_native(status))
    }
}
fn borrowed_fence_group<'a>(
    fences: &[&'a SyncFence],
) -> io::Result<[Option<BorrowedFd<'a>>; MAX_NATIVE_SYNC_FENCE_GROUP]> {
    if !(1..=MAX_NATIVE_SYNC_FENCE_GROUP).contains(&fences.len()) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "native sync group needs one to eight fences"));
    }
    let mut descriptors = [None; MAX_NATIVE_SYNC_FENCE_GROUP];
    for (slot, fence) in descriptors.iter_mut().zip(fences.iter().copied()) {
        *slot = Some(fence.as_fd());
    }
    Ok(descriptors)
}

impl AsFd for SyncFence {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
