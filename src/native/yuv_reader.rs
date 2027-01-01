//! Own a CPU-readable YUV ImageReader and its separate producer endpoint.
//! Does not create a camera, capture session, or route from another app.
use super::{
    acquire_fence_status::failed_fence_duplicate,
    image_reader::{
        get_data_space_api, AImageReader_acquireLatestImage, AImageReader_acquireNextImage,
        AImageReader_acquireNextImageAsync,
        AImageReader_delete, AImageReader_getWindow, AImageReader_newWithUsage, AImage_delete,
        AImage_deleteAsync, AImage_getHardwareBuffer, AImage_getTimestamp, Image, Reader,
    },
    positive_fd, AndroidDataSpace, CancellableSyncFenceWait, NativeEventCounter, NativeSyncFence, NativeWindow, SyncFenceStatus, Yuv420View, YuvPlaneError,
};
use core::{ffi::c_void, marker::PhantomData, mem::ManuallyDrop, ptr::NonNull};
use std::{
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd},
    rc::Rc,
    time::Duration,
};

const CPU_READ_OFTEN: u64 = 3;
const YUV_420_888: i32 = 0x23;
pub(super) const YUV_P010: u32 = 0x36;
type NewWithDataSpace = unsafe extern "C" fn(i32, i32, u64, i32, u32, i32, *mut *mut Reader) -> i32;

fn new_with_data_space_api() -> Option<NewWithDataSpace> {
    use std::sync::OnceLock;
    static SYMBOL: OnceLock<Option<NewWithDataSpace>> = OnceLock::new();
    *SYMBOL.get_or_init(|| {
        super::image_reader::lookup_optional(c"libmediandk.so", c"AImageReader_newWithDataSpace")
            // SAFETY: fixed public API 34 NDK symbol, checked on all four ABIs.
            .map(|symbol| unsafe {
                core::mem::transmute::<*mut c_void, NewWithDataSpace>(symbol.as_ptr())
            })
    })
}
const NO_BUFFER_AVAILABLE: i32 = -30001;
const PUBLIC_SLOT_LIMIT: i32 = 4;

// Public bionic <errno.h> TLS accessor. On AOSP the optional acquire fence
// is duplicated into the output; a failed native dup also produces -1.
// Detect descriptor/resource errors before trusting the public -1 sentinel.
#[link(name = "c")]
unsafe extern "C" {
    fn __errno() -> *mut core::ffi::c_int;
}


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum YuvReaderError {
    InvalidConfiguration,
    DeviceUnsupported { requires: &'static str },
    NotificationUnavailable,
    NotificationIo(Option<i32>),
    RemovalListenerAlreadyAttached,
    AcquireFenceIo(Option<i32>),
    AcquireFenceContract,
    Poisoned,
    MissingOutput,
    Platform { function: &'static str, status: i32 },
    Planes(YuvPlaneError),
    P010Planes(super::P010ImageError),
}

impl core::fmt::Display for YuvReaderError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidConfiguration => f.write_str("Pass a width and height greater than zero and from 2 to 4 image slots, with width times height within the buffer limit"),
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::NotificationUnavailable => f.write_str("The buffer-removal registry is unusable (a thread panicked while holding it, or IDs ran out); restart the process"),
            Self::NotificationIo(Some(code)) => write!(f, "Creating the notification fd failed (errno {code}); close unused fds and retry"),
            Self::NotificationIo(None) => f.write_str("Creating the notification fd failed; close unused fds and retry"),
            Self::RemovalListenerAlreadyAttached => f.write_str("This reader already has a buffer-removal listener; keep using the first one"),
            Self::AcquireFenceIo(Some(code)) => write!(f, "Duplicating the image acquire fence failed (errno {code}); drop this reader and create a new one"),
            Self::AcquireFenceIo(None) => f.write_str("Duplicating the image acquire fence failed; drop this reader and create a new one"),
            Self::AcquireFenceContract => f.write_str("Android returned an invalid acquire fence fd; drop this reader and create a new one"),
            Self::Poisoned => f.write_str("A previous call on this reader failed and left it unusable; drop it and create a new reader"),
            Self::MissingOutput => f.write_str("Android returned no reader, window or image; retry, and recreate the reader if it keeps happening"),
            Self::Platform { function, status } => write!(f, "{function} failed with media status {status}; recreate the reader"),
            Self::Planes(error) => core::fmt::Display::fmt(error, f),
            Self::P010Planes(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for YuvReaderError {}

fn check(function: &'static str, status: i32) -> Result<(), YuvReaderError> {
    if status == 0 {
        Ok(())
    } else {
        Err(YuvReaderError::Platform { function, status })
    }
}

struct ReaderOwner {
    raw: NonNull<Reader>,
    removals: Option<super::buffer_removals::RemovalBinding>,
    reserve: Option<OwnedFd>,
    poisoned: bool,
}
impl Drop for ReaderOwner {
    fn drop(&mut self) {
        if let Some(binding) = self.removals.take() {
            let _ = binding.stop(self.raw);
        }
        // SAFETY: matching destruction of our original ImageReader.
        unsafe { AImageReader_delete(self.raw.as_ptr()) };
    }
}

/// Single-thread controller. Owns two distinct references: its additional
/// producer-window reference is dropped before the ImageReader owner.
pub struct AppYuvReader {
    window: NativeWindow,
    owner: ReaderOwner,
    _thread: PhantomData<Rc<()>>,
}

impl AppYuvReader {
    /// Request a small app-owned reader. The actual producer's pixel
    /// dimensions, crop and layout are checked per image. Native acquire
    /// methods can synchronize with native fences, never spin in Rust.
    pub fn new(width: i32, height: i32, slots: i32) -> Result<Self, YuvReaderError> {
        Self::open(width, height, slots, None)
    }

    /// Own a CPU-readable P010 ImageReader using Android's API 34 native
    /// descriptor constructor. The caller supplies the producer; requesting
    /// this reader format does not negotiate a decoder or open a camera.
    pub fn new_p010(
        width: i32, height: i32, slots: i32, data_space: AndroidDataSpace,
    ) -> Result<Self, YuvReaderError> {
        Self::open(width, height, slots, Some(data_space))
    }

    fn open(
        width: i32, height: i32, slots: i32, p010: Option<AndroidDataSpace>,
    ) -> Result<Self, YuvReaderError> {
        if width <= 0
            || height <= 0
            || width % 2 != 0
            || height % 2 != 0
            || !(2..=PUBLIC_SLOT_LIMIT).contains(&slots)
            || i64::from(width) * i64::from(height) > i64::from(i32::MAX) / if p010.is_some() { 4 } else { 2 }
        {
            return Err(YuvReaderError::InvalidConfiguration);
        }
        let mut reader = core::ptr::null_mut();
        if let Some(space) = p010 {
            let open = new_with_data_space_api().ok_or(YuvReaderError::DeviceUnsupported { requires: "AImageReader_newWithDataSpace (Android 14, API 34)" })?;
            // SAFETY: checked dimensions, public P010 hardware format, CPU
            // usage and initialized call arguments with a writable output.
            check("AImageReader_newWithDataSpace", unsafe {
                open(width, height, CPU_READ_OFTEN, slots, YUV_P010, space.raw(), &mut reader)
            })?;
        } else {
            // SAFETY: checked dimensions, CPU-readable YUV and output.
            check("AImageReader_newWithUsage", unsafe {
                AImageReader_newWithUsage(width, height, YUV_420_888, CPU_READ_OFTEN, slots, &mut reader)
            })?;
        }
        let owner = ReaderOwner {
            raw: NonNull::new(reader).ok_or(YuvReaderError::MissingOutput)?,
            removals: None,
            reserve: None,
            poisoned: false,
        };
        let mut window = core::ptr::null_mut();
        // SAFETY: use the owned live reader; returned window remains reader-owned.
        check("AImageReader_getWindow", unsafe {
            AImageReader_getWindow(owner.raw.as_ptr(), &mut window)
        })?;
        let window = NonNull::new(window).ok_or(YuvReaderError::MissingOutput)?;
        // SAFETY: retain only our own separate window reference; do not
        // release the borrowed original returned by AImageReader.
        let window = unsafe { NativeWindow::retain_raw(window) };
        Ok(Self {
            window,
            owner,
            _thread: PhantomData,
        })
    }

    /// Borrow independent producer and consumer controls without cloning
    /// either. An app-owned decoder can borrow the window while the
    /// consumer acquires its completed image. Keep producers stopped before
    /// ending their borrow; no two clients can control the producer at once.
    pub fn split(&mut self) -> (&mut NativeWindow, YuvConsumer<'_>) {
        (
            &mut self.window,
            YuvConsumer {
                owner: &mut self.owner,
                _thread: PhantomData,
            },
        )
    }
}

pub struct YuvConsumer<'reader> {
    owner: &'reader mut ReaderOwner,
    _thread: PhantomData<Rc<()>>,
}
impl YuvConsumer<'_> {
    /// Receive eviction notices for this reader's app-owned buffer pool.
    /// Install before starting the producer to observe the full generation.
    pub fn attach_buffer_removals(&mut self) -> Result<super::ImageBufferRemovals, YuvReaderError> {
        if self.owner.removals.is_some() {
            return Err(YuvReaderError::RemovalListenerAlreadyAttached);
        }
        let (binding, receive) = super::buffer_removals::RemovalBinding::attach(self.owner.raw)?;
        self.owner.removals = Some(binding);
        Ok(receive)
    }

    pub fn stop_buffer_removals(&mut self) -> Result<(), YuvReaderError> {
        if let Some(binding) = self.owner.removals.take() {
            binding.stop(self.owner.raw)
        } else {
            Ok(())
        }
    }

    /// Obtain the next slot without waiting for the producer fence (API 26+).
    /// A pending slot exposes synchronization only, not raw image access.
    /// This method does not drain older frames or implicitly access pixels.
    pub fn try_next_async(&mut self) -> Result<Option<PendingYuvFrame<'_>>, YuvReaderError> {
        if self.owner.poisoned {
            return Err(YuvReaderError::Poisoned);
        }
        if self.owner.reserve.is_none() {
            self.owner.reserve = Some(positive_fd::reserve_positive()
                .map_err(|error| YuvReaderError::AcquireFenceIo(error.raw_os_error()))?);
        }
        let mut image = core::ptr::null_mut();
        let mut raw_fence = -1;
        // SAFETY: only this consumer uses acquisition and both outputs are writable.
        let (status, errno) = unsafe {
            let errno = __errno();
            let saved = errno.read();
            errno.write(0);
            let status = AImageReader_acquireNextImageAsync(
                self.owner.raw.as_ptr(), &mut image, &mut raw_fence,
            );
            let reported = errno.read();
            errno.write(saved);
            (status, reported)
        };
        // The public NDK transfers a fence only when publishing an image.
        if status == NO_BUFFER_AVAILABLE {
            return Ok(None);
        }
        check("AImageReader_acquireNextImageAsync", status)?;
        // Wrap the transferred fd before validating the image, so an unexpected
        // NULL output cannot leak the platform descriptor.
        let fd = match raw_fence {
            -1 if failed_fence_duplicate(errno) => {
                self.owner.poisoned = true;
                return Err(YuvReaderError::AcquireFenceIo(Some(errno)));
            }
            -1 => None,
            fd if fd >= 0 => Some(unsafe { OwnedFd::from_raw_fd(fd) }),
            _ => {
                self.owner.poisoned = true;
                return Err(YuvReaderError::AcquireFenceContract);
            }
        };
        let image = NonNull::new(image).ok_or(YuvReaderError::MissingOutput)?;
        let fence = match fd {
            Some(fd) => match positive_fd::normalize(fd, &mut self.owner.reserve) {
                Ok(fd) => Some(NativeSyncFence::from_native_owned(fd)),
                Err(error) => {
                    // Fail closed: do not return a slot whose acquire fence
                    // cannot be attached. Android tracks the outstanding slot
                    // and reclaims it when the now-poisoned reader is destroyed.
                    self.owner.poisoned = true;
                    return Err(YuvReaderError::AcquireFenceIo(error.raw_os_error()));
                }
            },
            None => None,
        };
        Ok(Some(PendingYuvFrame {
            frame: Some(AppYuvFrame { image, _reader: PhantomData, _thread: PhantomData }),
            fence,
        }))
    }

    pub fn try_next(&mut self) -> Result<Option<AppYuvFrame<'_>>, YuvReaderError> {
        self.acquire(false)
    }
    /// May drop older frames. Slots are always at least two to permit the
    /// NDK's acquire-latest drain with no loaded client image.
    pub fn try_latest(&mut self) -> Result<Option<AppYuvFrame<'_>>, YuvReaderError> {
        self.acquire(true)
    }
    fn acquire(&mut self, latest: bool) -> Result<Option<AppYuvFrame<'_>>, YuvReaderError> {
        if self.owner.poisoned {
            return Err(YuvReaderError::Poisoned);
        }

        let mut image = core::ptr::null_mut();
        let (name, function): (_, unsafe extern "C" fn(*mut Reader, *mut *mut Image) -> i32) =
            if latest {
                (
                    "AImageReader_acquireLatestImage",
                    AImageReader_acquireLatestImage,
                )
            } else {
                (
                    "AImageReader_acquireNextImage",
                    AImageReader_acquireNextImage,
                )
            };
        // SAFETY: this is the only consumer reference and the borrow
        // disallows a second live app-held frame. Synchronous NDK acquire
        // resolves the producer fence before returning the decoded image.
        let status = unsafe { function(self.owner.raw.as_ptr(), &mut image) };
        if status == NO_BUFFER_AVAILABLE {
            return Ok(None);
        }
        check(name, status)?;
        let image = NonNull::new(image).ok_or(YuvReaderError::MissingOutput)?;
        Ok(Some(AppYuvFrame {
            image,
            _reader: PhantomData,
            _thread: PhantomData,
        }))
    }
}

/// An asynchronous YUV slot awaiting its producer, not a readable image.
/// Dropping it gives back the untouched slot with its own acquire fence.
pub struct PendingYuvFrame<'reader> {
    frame: Option<AppYuvFrame<'reader>>,
    fence: Option<NativeSyncFence>,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[non_exhaustive]
pub enum YuvFrameWaitError {
    Pending,
    Cancelled,
    Fence(SyncFenceStatus),
    Io(Option<i32>),
}
impl core::fmt::Display for YuvFrameWaitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Pending => f.write_str("The frame's fence has not signaled yet; poll again later"),
            Self::Cancelled => f.write_str("The wait was cancelled because the reader or frame was dropped"),
            Self::Fence(status) => write!(f, "The frame's fence reported {status:?}; drop this frame"),
            Self::Io(Some(code)) => write!(f, "Polling the frame's fence failed (errno {code}); drop this frame"),
            Self::Io(None) => f.write_str("Polling the frame's fence failed; drop this frame"),
        }
    }
}
impl std::error::Error for YuvFrameWaitError {}
impl<'reader> PendingYuvFrame<'reader> {
    /// Give this untouched slot back to Android with its producer dependency.
    /// Does not wait on the CPU or imply successful producer completion.
    pub fn discard(self) {
        drop(self);
    }

    /// Borrow the real sync-file for an app Looper. None means no fence was
    /// required; it does not create a descriptor or consume the frame.
    pub fn acquire_fence_fd(&self) -> Option<BorrowedFd<'_>> {
        self.fence.as_ref().map(AsFd::as_fd)
    }

    /// Promote only after the exact producer fence reports success. Pending
    /// or failed synchronization returns the original owner for retry/drop.
    pub fn try_into_ready(mut self) -> Result<AppYuvFrame<'reader>, (Self, YuvFrameWaitError)> {
        if let Some(fence) = &self.fence {
            match fence.wait_for_signal(Duration::ZERO) {
                Ok(SyncFenceStatus::Signaled) => {}
                Ok(SyncFenceStatus::Pending) => return Err((self, YuvFrameWaitError::Pending)),
                Ok(status) => return Err((self, YuvFrameWaitError::Fence(status))),
                Err(error) => return Err((self, YuvFrameWaitError::Io(error.raw_os_error()))),
            }
        }
        Ok(self.take_ready())
    }

    /// Wait on a worker for the producer fence or an app cancellation
    /// counter. A fence-less frame is already ready, so it does not wait.
    /// With a fence, cancellation wins if both are ready in one poll.
    /// Any non-success returns the original slot with the same dependency;
    /// no pixels become readable, and cancellation does not drain the eventfd.
    pub fn wait_into_ready_cancellable(
        mut self,
        timeout: Duration,
        cancellation: &NativeEventCounter,
    ) -> Result<AppYuvFrame<'reader>, (Self, YuvFrameWaitError)> {
        if let Some(fence) = &self.fence {
            let outcome = match fence.wait_cancellable(timeout, cancellation) {
                Ok(CancellableSyncFenceWait::Observed(SyncFenceStatus::Signaled)) => None,
                Ok(CancellableSyncFenceWait::Cancelled) => Some(YuvFrameWaitError::Cancelled),
                Ok(CancellableSyncFenceWait::TimedOut
                    | CancellableSyncFenceWait::Observed(SyncFenceStatus::Pending)) => Some(YuvFrameWaitError::Pending),
                Ok(CancellableSyncFenceWait::Observed(status)) => Some(YuvFrameWaitError::Fence(status)),
                Err(error) => Some(YuvFrameWaitError::Io(error.raw_os_error())),
            };
            if let Some(error) = outcome {
                return Err((self, error));
            }
        }
        Ok(self.take_ready())
    }

    fn take_ready(&mut self) -> AppYuvFrame<'reader> {
        // Private construction keeps an owned frame until this first promotion.
        self.frame.take().expect("pending frame owns its image")
    }

}

impl Drop for PendingYuvFrame<'_> {
    fn drop(&mut self) {
        if let (Some(frame), Some(fence)) = (self.frame.take(), self.fence.take()) {
            // SAFETY: the exact producer fence is still owned, its fd was
            // normalized if needed, and this unpromoted guard allowed no use.
            if let Err((frame, _fence)) = unsafe { frame.release_after(fence) } {
                // Cannot occur with an owned positive fd; don't permit a
                // synchronous fallback to return the slot without its fence.
                core::mem::forget(frame);
            }
        }
    }
}

/// A released image cannot be reused while any borrowed plane remains live.
pub struct AppYuvFrame<'reader> {
    image: NonNull<Image>,
    _reader: PhantomData<&'reader mut ReaderOwner>,
    _thread: PhantomData<Rc<()>>,
}
/// Borrowed hardware handle from an acquired image. No reference is
/// acquired or transferred; this handle does not own the reader or slot.
pub struct BorrowedYuvHardwareBuffer<'frame> {
    buffer: NonNull<c_void>,
    _frame: PhantomData<&'frame ()>,
}

impl BorrowedYuvHardwareBuffer<'_> {
    /// Correlate this allocation without extending the frame lease or
    /// mapping the image. An allocation ID does not identify a frame.
    pub fn allocation_id(&self) -> Result<Option<super::HardwareBufferId>, super::HardwareBufferError> {
        // SAFETY: the enclosing AppYuvFrame borrow keeps the buffer live.
        unsafe { super::hardware_buffer::allocation_id(self.buffer) }
    }

    /// Borrow the raw Android handle without transferring a reference.
    ///
    /// # Safety
    /// Use only while the originating frame remains live. The caller must
    /// provide correct native device synchronization, and must not retain
    /// this returned buffer beyond the lease or release the borrowed handle.
    pub unsafe fn as_raw(&self) -> NonNull<c_void> {
        self.buffer
    }
}

impl AppYuvFrame<'_> {
    /// This is an app-reader timestamp in the producer's domain. It is not
    /// converted to wall clock, audio timestamp or display presentation time.
    pub fn timestamp_nanos(&self) -> Result<i64, YuvReaderError> {
        let mut nanos = 0;
        // SAFETY: the image is owned, acquired, live and thread-local.
        check("AImage_getTimestamp", unsafe {
            AImage_getTimestamp(self.image.as_ptr(), &mut nanos)
        })?;
        Ok(nanos)
    }

    /// Read per-image reported color metadata when the native API is
    /// available (API 34+). None means the symbol is unavailable, not that
    /// Android returned an unknown dataspace. Does not map image planes.
    pub fn data_space(&self) -> Result<Option<AndroidDataSpace>, YuvReaderError> {
        let Some(get) = get_data_space_api() else {
            return Ok(None);
        };
        let mut raw = 0;
        // SAFETY: a live acquired image, with a stack output of the NDK ABI.
        check("AImage_getDataSpace", unsafe {
            get(self.image.as_ptr(), &mut raw)
        })?;
        Ok(Some(AndroidDataSpace::from_raw(raw)))
    }

    pub fn view(&mut self) -> Result<Yuv420View<'_>, YuvReaderError> {
        // SAFETY: image is CPU-readable with synchronous producer-fence
        // handling. The exclusive borrow prevents release/reuse until views
        // end, and the holder borrows the reader so it cannot be closed.
        unsafe { Yuv420View::from_ndk_image(self.image.cast()) }.map_err(YuvReaderError::Planes)
    }

    /// Borrow a CPU-readable P010 frame only when the acquired image
    /// reports the expected format and all three sample footprints fit.
    pub fn view_p010(&mut self) -> Result<super::P010ImageView<'_>, YuvReaderError> {
        // SAFETY: only ready frames have this type; the exclusive frame
        // borrow owns the image and prevents its release during projection.
        unsafe { super::p010_image::from_image(&mut self.image) }
            .map_err(YuvReaderError::P010Planes)
    }

    /// Get a borrowed hardware handle without creating a GPU import,
    /// acquiring another reference, or mapping the CPU planes.
    pub fn hardware_buffer(&self) -> Result<BorrowedYuvHardwareBuffer<'_>, YuvReaderError> {
        let mut raw = core::ptr::null_mut();
        // SAFETY: owned live AImage and an aligned output. The native
        // handle is kept alive by this frame, not returned as an owner.
        check("AImage_getHardwareBuffer", unsafe {
            AImage_getHardwareBuffer(self.image.as_ptr(), &mut raw)
        })?;
        Ok(BorrowedYuvHardwareBuffer {
            buffer: NonNull::new(raw).ok_or(YuvReaderError::MissingOutput)?,
            _frame: PhantomData,
        })
    }

    /// Transfer the slot and one release fence back to Android (API 26+).
    /// The underlying queue controls when a producer can reuse the buffer.
    /// Descriptor zero is rejected without dispatch because platform queue
    /// implementations may treat it as no fence. In that case both owners
    /// are returned unchanged; clone the fence while fd zero remains open
    /// or otherwise establish successful completion before returning the slot.
    ///
    /// # Safety
    /// The fence must represent completion of every in-flight operation
    /// on this exact image allocation. No subsequent use may reference
    /// this image or its borrowed hardware handle. This function cannot
    /// validate that the fence is paired with the resource.
    pub unsafe fn release_after(
        self,
        fence: NativeSyncFence,
    ) -> Result<(), (Self, NativeSyncFence)> {
        if fence.as_fd().as_raw_fd() == 0 {
            return Err((self, fence));
        }
        let frame = ManuallyDrop::new(self);
        // SAFETY: uniquely acquired live image, and the caller supplies
        // the matching fence. Android takes both resources. Do not run
        // AppYuvFrame::drop or independently close the transferred fd.
        unsafe {
            AImage_deleteAsync(frame.image.as_ptr(), fence.into_fd().into_raw_fd());
        }
        Ok(())
    }

    /// Borrow the native image identifier for integration. Do not release
    /// it, mutate its storage, or let the pointer outlive the Rust owner.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.image.cast()
    }
}
impl Drop for AppYuvFrame<'_> {
    fn drop(&mut self) {
        // SAFETY: the uniquely acquired slot is returned once. All derived
        // views have ended before this method is reachable in safe Rust.
        unsafe { AImage_delete(self.image.as_ptr()) };
    }
}
