//! Direct app-local native RGBA image queue, from our own initialized CPU
//! producer to an AImageReader consumer. Never obtains external surfaces,
//! display content, camera frames or other apps' images.
use super::image_readiness::{self, ImageReadyPublisher};
use super::{
    BufferLayout, ImageReadiness, NativeWindow, PixelFormat, PixelRect, ProducerDataSpace, RgbaRows, WindowBuffer,
    WindowError,
};
use core::{
    ffi::{c_char, c_void, CStr},
    marker::PhantomData,
    mem::MaybeUninit,
    ptr::{self, NonNull},
    sync::atomic::{AtomicUsize, Ordering},
};
use std::{
    collections::HashMap,
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    rc::Rc,
    sync::{Arc, Mutex, OnceLock, Weak},
};

#[repr(C)]
pub(super) struct Reader {
    _opaque: [u8; 0],
}
#[repr(C)]
pub(super) struct Image {
    _opaque: [u8; 0],
}
type ImageCallback = unsafe extern "C" fn(*mut c_void, *mut Reader);
#[repr(C)]
struct ImageListener {
    context: *mut c_void,
    available: Option<ImageCallback>,
}
#[derive(Default)]
#[repr(C)]
pub(super) struct Crop {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}
const RGBA: i32 = 1;
const CPU_READ_OFTEN: u64 = 3;
const NO_BUFFER: i32 = -30001;

#[link(name = "mediandk")]
unsafe extern "C" {
    pub(super) fn AImageReader_newWithUsage(
        width: i32,
        height: i32,
        format: i32,
        usage: u64,
        max_images: i32,
        out: *mut *mut Reader,
    ) -> i32;
    pub(super) fn AImageReader_delete(reader: *mut Reader);
    fn AImageReader_setImageListener(reader: *mut Reader, listener: *mut ImageListener) -> i32;
    pub(super) fn AImageReader_getWindow(reader: *mut Reader, out: *mut *mut c_void) -> i32;
    pub(super) fn AImageReader_acquireNextImage(reader: *mut Reader, out: *mut *mut Image) -> i32;
    pub(super) fn AImageReader_acquireNextImageAsync(
        reader: *mut Reader, out: *mut *mut Image, acquire_fence: *mut i32
    ) -> i32;
    pub(super) fn AImageReader_acquireLatestImage(reader: *mut Reader, out: *mut *mut Image) -> i32;
    pub(super) fn AImage_delete(image: *mut Image);
    pub(super) fn AImage_deleteAsync(image: *mut Image, release_fence_fd: i32);
    pub(super) fn AImage_getHardwareBuffer(image: *const Image, buffer: *mut *mut c_void) -> i32;

    pub(super) fn AImage_getWidth(image: *const Image, out: *mut i32) -> i32;
    pub(super) fn AImage_getHeight(image: *const Image, out: *mut i32) -> i32;
    pub(super) fn AImage_getFormat(image: *const Image, out: *mut i32) -> i32;
    pub(super) fn AImage_getNumberOfPlanes(image: *const Image, out: *mut i32) -> i32;
    pub(super) fn AImage_getCropRect(image: *const Image, out: *mut Crop) -> i32;
    pub(super) fn AImage_getTimestamp(image: *const Image, out: *mut i64) -> i32;
    pub(super) fn AImage_getPlaneData(
        image: *const Image,
        index: i32,
        data: *mut *mut u8,
        length: *mut i32,
    ) -> i32;
    pub(super) fn AImage_getPlaneRowStride(image: *const Image, index: i32, stride: *mut i32) -> i32;
    pub(super) fn AImage_getPlanePixelStride(image: *const Image, index: i32, stride: *mut i32) -> i32;
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}

pub(crate) fn lookup_optional(lib: &CStr, name: &CStr) -> Option<NonNull<c_void>> {
    let now = if cfg!(target_pointer_width = "64") {
        2
    } else {
        0
    };
    // Only the fixed public NDK symbols below use this resolver.
    let library = NonNull::new(unsafe { dlopen(lib.as_ptr(), now) })?;
    let result = NonNull::new(unsafe { dlsym(library.as_ptr(), name.as_ptr()) });
    if result.is_none() {
        unsafe { dlclose(library.as_ptr()) };
    }
    // Keep a successful library reference for its cached function pointer.
    result
}
pub(super) type GetDataSpace = unsafe extern "C" fn(*const Image, *mut i32) -> i32;
pub(super) fn get_data_space_api() -> Option<GetDataSpace> {
    static API: OnceLock<Option<GetDataSpace>> = OnceLock::new();
    *API.get_or_init(|| {
        lookup_optional(c"libmediandk.so", c"AImage_getDataSpace")
            .map(|ptr| unsafe { core::mem::transmute::<*mut c_void, GetDataSpace>(ptr.as_ptr()) })
    })
}

/// Color interpretation attached to an app-owned RGBA buffer. A tag is
/// metadata, not a request to convert or modify pixel bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RgbaColorTag {
    Unspecified,
    Srgb,
    LinearSrgb,
    DisplayP3,
    /// An observed platform value outside the supported producer tags.
    Other(i32),
}
impl RgbaColorTag {
    fn producer_tag(self) -> Result<ProducerDataSpace, ImageQueueError> {
        match self {
            Self::Unspecified => Ok(ProducerDataSpace::Unspecified),
            Self::Srgb => Ok(ProducerDataSpace::Srgb),
            Self::LinearSrgb => Ok(ProducerDataSpace::LinearSrgb),
            Self::DisplayP3 => Ok(ProducerDataSpace::DisplayP3),
            Self::Other(_) => Err(ImageQueueError::InvalidColorTag),
        }
    }
    fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::Unspecified,
            142_671_872 => Self::Srgb,
            138_477_568 => Self::LinearSrgb,
            143_261_696 => Self::DisplayP3,
            value => Self::Other(value),
        }
    }
}

fn image_color_tag(slot: &ImageSlot<'_>) -> Result<RgbaColorTag, ImageQueueError> {
    let get = get_data_space_api().ok_or(ImageQueueError::DeviceUnsupported {
        requires: "AImage_getDataSpace (Android 14, API 34)",
    })?;
    let mut raw = 0;
    // SAFETY: the slot keeps this exact owned image live.
    status("AImage_getDataSpace", unsafe {
        get(slot.image.as_ptr(), &mut raw)
    })?;
    Ok(RgbaColorTag::from_raw(raw))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageQueueError {
    InvalidConfig,
    InvalidFrame,
    MissingInitialFrame,
    DamageRequiresLosslessQueue,
    InvalidColorTag,
    DeviceUnsupported { requires: &'static str },
    QueueFull,
    OutstandingImage,
    ReadinessAlreadyAttached,
    ReadinessUnavailable,
    ReadinessIo(Option<i32>),
    Poisoned,
    Native { operation: &'static str, code: i32 },
    Window(WindowError),
}
impl From<WindowError> for ImageQueueError {
    fn from(value: WindowError) -> Self {
        Self::Window(value)
    }
}
impl core::fmt::Display for ImageQueueError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidConfig => f.write_str("Pass a width and height greater than zero and a max image count from 1 to 64"),
            Self::InvalidFrame => f.write_str("Write a frame that matches the queue's width, height and format"),
            Self::MissingInitialFrame => f.write_str("Submit a full first frame before submitting damage-only frames"),
            Self::DamageRequiresLosslessQueue => f.write_str("Damage-only frames need a lossless queue; create the queue in lossless mode or submit full frames"),
            Self::InvalidColorTag => f.write_str("Pass a color tag this queue's format supports"),
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::QueueFull => f.write_str("All images are in use; release an image before acquiring another"),
            Self::OutstandingImage => f.write_str("Drop the current image guard before acquiring the next image"),
            Self::ReadinessAlreadyAttached => f.write_str("This queue already has a readiness listener; drop it before attaching another"),
            Self::ReadinessUnavailable => f.write_str("The readiness registry is unusable (a thread panicked while holding it, or IDs ran out); restart the process"),
            Self::ReadinessIo(Some(code)) => write!(f, "The readiness event fd failed (errno {code}); recreate the queue"),
            Self::ReadinessIo(None) => f.write_str("The readiness event fd failed; recreate the queue"),
            Self::Poisoned => f.write_str("A previous call on this queue failed and left it unusable; drop it and create a new queue"),
            Self::Native { operation, code } => write!(f, "{operation} failed with media status {code}; recreate the queue"),
            Self::Window(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for ImageQueueError {}
fn color_window_error(error: WindowError) -> ImageQueueError {
    match error {
        WindowError::DeviceUnsupported { requires } => ImageQueueError::DeviceUnsupported { requires },
        WindowError::Poisoned => ImageQueueError::Poisoned,
        WindowError::Native { operation, code } => ImageQueueError::Native { operation, code },
        other => ImageQueueError::Window(other),
    }
}
fn status(operation: &'static str, code: i32) -> Result<(), ImageQueueError> {
    if code == 0 {
        Ok(())
    } else {
        Err(ImageQueueError::Native { operation, code })
    }
}

static NEXT_READY: AtomicUsize = AtomicUsize::new(1);
static READY: OnceLock<Mutex<HashMap<usize, Weak<ImageReadyPublisher>>>> = OnceLock::new();
fn readiness_publishers() -> &'static Mutex<HashMap<usize, Weak<ImageReadyPublisher>>> {
    READY.get_or_init(|| Mutex::new(HashMap::new()))
}
unsafe extern "C" fn image_available(context: *mut c_void, _reader: *mut Reader) {
    // Native advisory callback may arrive late. The opaque ID never
    // dereferences a queue or image; a local Arc protects the sender only.
    let sender = readiness_publishers()
        .lock()
        .ok()
        .and_then(|map| map.get(&context.addr()).and_then(Weak::upgrade));
    if let Some(sender) = sender {
        sender.notify();
    }
}
struct ReadinessBinding {
    token: usize,
    sender: Arc<ImageReadyPublisher>,
}
impl Drop for ReadinessBinding {
    fn drop(&mut self) {
        if let Ok(mut map) = readiness_publishers().lock() {
            map.remove(&self.token);
        }
        self.sender.close();
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum QueuePolicy {
    Lossless,
    Latest,
}
impl QueuePolicy {
    fn max_pending(self) -> usize {
        match self {
            Self::Lossless => 1,
            Self::Latest => 2,
        }
    }
}

/// Private native RGBA producer/consumer. The default is lossless and holds
/// one pending submission; the opt-in preview policy can discard stale
/// frames. No external surface or producer injection. Every published
/// visible RGBA byte has been initialized by the app.
pub struct AppRgbaQueue {
    reader: NonNull<Reader>,
    producer: Option<NativeWindow>,
    readiness: Option<ReadinessBinding>,
    layout: BufferLayout,
    queued: usize,
    submitted_color_tag: Option<RgbaColorTag>,
    policy: QueuePolicy,
    has_baseline: bool,
    outstanding: bool,
    poisoned: bool,
    _thread: PhantomData<Rc<()>>,
}
impl AppRgbaQueue {
    pub fn new(width: i32, height: i32, max_images: i32) -> Result<Self, ImageQueueError> {
        Self::open(width, height, max_images, QueuePolicy::Lossless)
    }

    /// Build a bounded newest-frame preview queue. At most two submissions
    /// can be pending, and acquisition releases any older image without mapping
    /// it in Rust. Every submit must initialize the full visible frame; damage
    /// updates are limited to the default lossless queue. Android may wait on
    /// native producer/consumer fences.
    pub fn new_latest(width: i32, height: i32, max_images: i32) -> Result<Self, ImageQueueError> {
        Self::open(width, height, max_images, QueuePolicy::Latest)
    }

    fn open(
        width: i32,
        height: i32,
        max_images: i32,
        policy: QueuePolicy,
    ) -> Result<Self, ImageQueueError> {
        let layout = BufferLayout::new(width, height, width, PixelFormat::Rgba8888)
            .map_err(|_| ImageQueueError::InvalidConfig)?;
        if !(2..=4).contains(&max_images) || layout.total_bytes() > i32::MAX as usize {
            return Err(ImageQueueError::InvalidConfig);
        }
        let mut reader = ptr::null_mut();
        status("AImageReader_newWithUsage", unsafe {
            AImageReader_newWithUsage(width, height, RGBA, CPU_READ_OFTEN, max_images, &mut reader)
        })?;
        let reader = NonNull::new(reader).ok_or(ImageQueueError::InvalidConfig)?;
        let mut queue = Self {
            reader,
            producer: None,
            readiness: None,
            layout,
            queued: 0,
            submitted_color_tag: None,
            policy,
            has_baseline: false,
            outstanding: false,
            poisoned: false,
            _thread: PhantomData,
        };
        let mut window = ptr::null_mut();
        status("AImageReader_getWindow", unsafe {
            AImageReader_getWindow(reader.as_ptr(), &mut window)
        })?;
        let window = NonNull::new(window).ok_or(ImageQueueError::InvalidConfig)?;
        // SAFETY: reader owns the original producer reference. Acquire our
        // own extra reference, release it before dropping the reader.
        queue.producer = Some(unsafe { NativeWindow::retain_raw(window) });
        Ok(queue)
    }
    /// Attach one nonblocking readiness channel before posting frames.
    /// The native callback does not read pixels or invoke application code.
    pub fn attach_readiness(&mut self) -> Result<ImageReadiness, ImageQueueError> {
        self.ready()?;
        if self.readiness.is_some() {
            return Err(ImageQueueError::ReadinessAlreadyAttached);
        }
        if self.queued != 0 {
            return Err(ImageQueueError::QueueFull);
        }
        let token = NEXT_READY
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| ImageQueueError::ReadinessUnavailable)?;
        let (publisher, readiness) = image_readiness::channel()
            .map_err(|error| ImageQueueError::ReadinessIo(error.raw_os_error()))?;
        let binding = ReadinessBinding {
            token,
            sender: Arc::new(publisher),
        };
        readiness_publishers()
            .lock()
            .map_err(|_| ImageQueueError::ReadinessUnavailable)?
            .insert(token, Arc::downgrade(&binding.sender));
        let mut listener = ImageListener {
            context: ptr::without_provenance_mut(token),
            available: Some(image_available),
        };
        // SAFETY: the public ABI copies listener fields from this live
        // structure. The callback only sees a never-reused Rust token.
        status("AImageReader_setImageListener", unsafe {
            AImageReader_setImageListener(self.reader.as_ptr(), &mut listener)
        })?;
        self.readiness = Some(binding);
        Ok(readiness)
    }

    /// Disarm the local channel before clearing Android's native listener.
    /// Previously queued wake bytes may still be observed before EOF.
    pub fn stop_readiness(&mut self) -> Result<(), ImageQueueError> {
        let Some(binding) = self.readiness.take() else {
            return Ok(());
        };
        drop(binding);
        status("AImageReader_setImageListener", unsafe {
            AImageReader_setImageListener(self.reader.as_ptr(), ptr::null_mut())
        })
    }
    pub fn dimensions(&self) -> (usize, usize) {
        (self.layout.width(), self.layout.height())
    }
    /// Submissions pending in Rust accounting, not an exact native count
    /// in preview mode (Android may coalesce earlier buffers).
    pub fn queued(&self) -> usize {
        self.queued
    }
    fn ready(&self) -> Result<(), ImageQueueError> {
        if self.poisoned {
            Err(ImageQueueError::Poisoned)
        } else if self.outstanding {
            Err(ImageQueueError::OutstandingImage)
        } else {
            Ok(())
        }
    }
    /// Attach color interpretation to future buffers.
    /// The queue must be drained. Bytes are not converted: initialize a
    /// full frame in the matching color space before requesting damage.
    pub fn set_color_tag(&mut self, tag: RgbaColorTag) -> Result<(), ImageQueueError> {
        self.ready()?;
        if self.queued != 0 {
            return Err(ImageQueueError::QueueFull);
        }
        let native_tag = tag.producer_tag()?;
        self.producer.as_mut().ok_or(ImageQueueError::Poisoned)?
            .set_producer_data_space(native_tag).map_err(color_window_error)?;
        self.submitted_color_tag = Some(tag);
        self.has_baseline = false;
        Ok(())
    }

    /// Query the native producer's current setting. This is not
    /// the value reported by the separate AImageReader consumer API.
    pub fn producer_color_tag(&self) -> Result<RgbaColorTag, ImageQueueError> {
        let tag = self.producer.as_ref().ok_or(ImageQueueError::Poisoned)?
            .producer_data_space().map_err(color_window_error)?;
        Ok(RgbaColorTag::from_raw(tag.raw()))
    }

    /// Read this queue's native consumer default dataspace.
    ///
    /// The result is not the producer override or a particular image's tag.
    /// A reported unspecified or unrecognized tag is preserved. This call
    /// does not request conversion or alter producer, consumer or image state.
    pub fn consumer_default_color_tag(&self) -> Result<RgbaColorTag, ImageQueueError> {
        let tag = self.producer.as_ref().ok_or(ImageQueueError::Poisoned)?
            .consumer_default_data_space().map_err(color_window_error)?;
        Ok(RgbaColorTag::from_raw(tag.raw()))
    }

    /// Post a fully initialized tightly packed app-owned RGBA image.
    /// The lossless queue rejects a second pending post. The preview queue
    /// accepts at most two pending posts and may discard the older image.
    /// Native producer lock can wait, so post on an appropriate app worker.
    pub fn post_rgba(&mut self, bytes: &[u8]) -> Result<(), ImageQueueError> {
        self.ready()?;
        if bytes.len() != self.layout.total_bytes() {
            return Err(ImageQueueError::InvalidFrame);
        }
        if self.queued == self.policy.max_pending() {
            return Err(ImageQueueError::QueueFull);
        }
        self.post_visible(None, |frame| frame.write_packed(bytes))
            .map(|_| ())
    }

    /// Generate visible RGBA pixels directly in Android's locked native
    /// buffer, in row-major order, without a packed Rust staging image.
    /// The callback is not invoked when the queue has reached its pending cap.
    /// On unwind the private frame is cleared before native unlock, and the
    /// queue does not make it available to the caller.
    pub fn post_rgba_generated(
        &mut self,
        pixel_at: impl FnMut(usize, usize) -> [u8; 4],
    ) -> Result<(), ImageQueueError> {
        self.ready()?;
        if self.queued == self.policy.max_pending() {
            return Err(ImageQueueError::QueueFull);
        }
        self.post_visible(None, |frame| generate_frame_pixels(frame, pixel_at))
            .map(|_| ())
    }

    /// Request a partial update over a fully initialized prior frame.
    /// The generator supplies the whole area Android actually returns,
    /// which can be larger than the request. Outside the returned area,
    /// Android preserves the prior image without a Rust-side frame copy.
    /// Returns the actual rectangle so callers can measure redraw counts.
    pub fn post_rgba_damage(
        &mut self,
        requested: PixelRect,
        pixel_at: impl FnMut(usize, usize) -> [u8; 4],
    ) -> Result<PixelRect, ImageQueueError> {
        self.ready()?;
        if self.policy != QueuePolicy::Lossless {
            return Err(ImageQueueError::DamageRequiresLosslessQueue);
        }
        if self.queued != 0 {
            return Err(ImageQueueError::QueueFull);
        }
        if !self.has_baseline {
            return Err(ImageQueueError::MissingInitialFrame);
        }
        if !requested.fits_in(self.layout.width(), self.layout.height()) {
            return Err(WindowError::InvalidDamage.into());
        }
        self.post_visible(Some(requested), |frame| {
            generate_frame_pixels(frame, pixel_at)
        })?
        .ok_or_else(|| WindowError::InvalidDamage.into())
    }

    /// Callers validate queue ownership and input before reaching here.
    fn post_visible(
        &mut self,
        requested: Option<PixelRect>,
        write: impl FnOnce(&mut WindowBuffer<'_>) -> Result<(), WindowError>,
    ) -> Result<Option<PixelRect>, ImageQueueError> {
        // A failed write or unwind can still unlock/post on guard drop.
        // Only a successful complete frame returns the queue to ready.
        self.poisoned = true;
        let producer = self.producer.as_mut().ok_or(ImageQueueError::Poisoned)?;
        let mut frame = match requested {
            Some(rect) => producer.lock_dirty(rect)?,
            None => producer.lock()?,
        };
        let actual = frame.layout();
        if actual.width() != self.layout.width()
            || actual.height() != self.layout.height()
            || actual.format() != PixelFormat::Rgba8888
            || actual.row_bytes() != self.layout.row_bytes()
        {
            return Err(ImageQueueError::InvalidFrame);
        }
        let redraw = frame.redraw_rect();
        write(&mut frame)?;
        frame.post()?;
        self.queued += 1;
        self.has_baseline = true;
        self.poisoned = false;
        Ok(redraw)
    }
    /// Acquire and map the next lossless frame or newest preview frame.
    /// Android may wait on the producer fence.
    pub fn try_acquire(&mut self) -> Result<Option<AppRgbaImage<'_>>, ImageQueueError> {
        self.try_acquire_frame()?.map(AppRgbaFrame::map).transpose()
    }

    /// Acquire according to queue policy and read metadata without mapping pixels.
    /// Drop the frame to release it, or call map to obtain visible rows.
    /// This uses the same native synchronization as try_acquire.
    pub fn try_acquire_frame(&mut self) -> Result<Option<AppRgbaFrame<'_>>, ImageQueueError> {
        self.acquire_slot()?.map(AppRgbaFrame::inspect).transpose()
    }

    /// Discard the next lossless image, or all pending preview submissions,
    /// without projecting metadata or mapping CPU pixels. False means none.
    pub fn try_discard(&mut self) -> Result<bool, ImageQueueError> {
        Ok(self.acquire_slot()?.is_some())
    }

    fn acquire_slot(&mut self) -> Result<Option<ImageSlot<'_>>, ImageQueueError> {
        self.ready()?;
        if self.queued == 0 {
            return Ok(None);
        }
        let mut image = ptr::null_mut();
        let (operation, acquire): (_, unsafe extern "C" fn(*mut Reader, *mut *mut Image) -> i32) =
            match self.policy {
                QueuePolicy::Lossless => (
                    "AImageReader_acquireNextImage",
                    AImageReader_acquireNextImage,
                ),
                QueuePolicy::Latest => (
                    "AImageReader_acquireLatestImage",
                    AImageReader_acquireLatestImage,
                ),
            };
        // SAFETY: one Rust consumer with no live acquired image; max_images
        // reserves at least two slots for the native newest-frame drain.
        let code = unsafe { acquire(self.reader.as_ptr(), &mut image) };
        if code == NO_BUFFER {
            return Ok(None);
        }
        if let Err(error) = status(operation, code) {
            self.poisoned = true;
            return Err(error);
        }
        let Some(image) = NonNull::new(image) else {
            self.poisoned = true;
            return Err(ImageQueueError::InvalidFrame);
        };
        self.queued = 0;
        self.outstanding = true;
        // This single guard owns native release in all access modes.
        Ok(Some(ImageSlot { owner: self, image }))
    }
}
fn generate_frame_pixels(
    frame: &mut WindowBuffer<'_>,
    mut pixel_at: impl FnMut(usize, usize) -> [u8; 4],
) -> Result<(), WindowError> {
    let layout = frame.layout();
    let (x, y) = match frame.redraw_rect() {
        Some(rect) => (rect.x(), rect.y()),
        None => (0..layout.width(), 0..layout.height()),
    };
    let generated = catch_unwind(AssertUnwindSafe(|| {
        for y in y {
            let row = frame.row_mut(y).ok_or(WindowError::InvalidRow)?;
            let (pixels, remainder) = row.as_chunks_mut::<4>();
            if !remainder.is_empty() {
                return Err(WindowError::InvalidRow);
            }
            let active = pixels.get_mut(x.clone()).ok_or(WindowError::InvalidRow)?;
            for (output, ix) in active.iter_mut().zip(x.clone()) {
                *output = pixel_at(ix, y).map(MaybeUninit::new);
            }
        }
        Ok(())
    }));
    match generated {
        Ok(status) => status,
        Err(panic) => {
            // The NDK exposes unlock-and-post but not cancel-lock. Clear
            // the visible frame; the owning queue remains poisoned.
            for y in 0..layout.height() {
                let _ = frame.fill_row(y, 0);
            }
            resume_unwind(panic);
        }
    }
}

impl Drop for AppRgbaQueue {
    fn drop(&mut self) {
        let _ = self.stop_readiness();
        drop(self.producer.take());
        // Reader also releases any image deliberately leaked by the caller.
        unsafe {
            AImageReader_delete(self.reader.as_ptr());
        }
    }
}
struct ImageSlot<'a> {
    owner: &'a mut AppRgbaQueue,
    image: NonNull<Image>,
}
impl Drop for ImageSlot<'_> {
    fn drop(&mut self) {
        unsafe { AImage_delete(self.image.as_ptr()) };
        self.owner.outstanding = false;
    }
}

/// Metadata known without requesting a CPU plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbaFrameInfo {
    pub width: usize,
    pub height: usize,
    /// Native producer timestamp, in nanoseconds; no cross-device time base assumed.
    pub timestamp_ns: i64,
    /// Producer tag explicitly selected for this submission; not a claim
    /// about the consumer's dataspace report. No tag is inferred from pixels.
    pub submitted_color_tag: Option<RgbaColorTag>,
}

/// A native app-owned RGBA frame with metadata but no CPU plane access.
/// This keeps the same exclusive queue slot until dropped or mapped.
pub struct AppRgbaFrame<'queue> {
    slot: ImageSlot<'queue>,
    info: RgbaFrameInfo,
}
impl<'queue> AppRgbaFrame<'queue> {
    fn inspect(slot: ImageSlot<'queue>) -> Result<Self, ImageQueueError> {
        let image = slot.image.as_ptr();
        let (mut width, mut height, mut format, mut count) = (0, 0, 0, 0);
        let mut timestamp_ns = 0;
        let mut crop = Crop {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        status("AImage_getWidth", unsafe {
            AImage_getWidth(image, &mut width)
        })?;
        status("AImage_getHeight", unsafe {
            AImage_getHeight(image, &mut height)
        })?;
        status("AImage_getFormat", unsafe {
            AImage_getFormat(image, &mut format)
        })?;
        status("AImage_getNumberOfPlanes", unsafe {
            AImage_getNumberOfPlanes(image, &mut count)
        })?;
        status("AImage_getCropRect", unsafe {
            AImage_getCropRect(image, &mut crop)
        })?;
        let layout = slot.owner.layout;
        if format != RGBA
            || count != 1
            || width != layout.width() as i32
            || height != layout.height() as i32
            || crop.left != 0
            || crop.top != 0
            || crop.right != width
            || crop.bottom != height
        {
            return Err(ImageQueueError::InvalidFrame);
        }
        status("AImage_getTimestamp", unsafe {
            AImage_getTimestamp(image, &mut timestamp_ns)
        })?;
        let submitted_color_tag = slot.owner.submitted_color_tag;
        Ok(Self {
            slot,
            info: RgbaFrameInfo {
                width: layout.width(),
                height: layout.height(),
                timestamp_ns,
                submitted_color_tag,
            },
        })
    }

    pub fn info(&self) -> RgbaFrameInfo {
        self.info
    }

    /// Query Android's AImage dataspace report, without mapping
    /// CPU pixels. Some implementations derive it from the reader format,
    /// independently of the producer tag. An absent API is not `Unspecified`.
    pub fn reported_color_tag(&self) -> Result<RgbaColorTag, ImageQueueError> {
        image_color_tag(&self.slot)
    }

    /// Request the CPU plane and move the exact native slot into a row view.
    /// On failure the slot is released rather than exposing invalid bytes.
    pub fn map(self) -> Result<AppRgbaImage<'queue>, ImageQueueError> {
        let image = self.slot.image.as_ptr();
        let (mut stride, mut pixel, mut len) = (0, 0, 0);
        let mut data = ptr::null_mut();
        status("AImage_getPlanePixelStride", unsafe {
            AImage_getPlanePixelStride(image, 0, &mut pixel)
        })?;
        status("AImage_getPlaneRowStride", unsafe {
            AImage_getPlaneRowStride(image, 0, &mut stride)
        })?;
        status("AImage_getPlaneData", unsafe {
            AImage_getPlaneData(image, 0, &mut data, &mut len)
        })?;
        let rows = RgbaRows::new(
            self.info.width as i32,
            self.info.height as i32,
            stride,
            pixel,
            len,
        )
        .ok_or(ImageQueueError::InvalidFrame)?;
        let data = NonNull::new(data).ok_or(ImageQueueError::InvalidFrame)?;
        Ok(AppRgbaImage {
            _slot: self.slot,
            rows,
            data,
            info: self.info,
        })
    }
}

/// An acquired image and direct borrowed view of initialized visible rows.
/// Padding is never read. Dropping it releases the specific queue slot.
pub struct AppRgbaImage<'a> {
    _slot: ImageSlot<'a>,
    rows: RgbaRows,
    data: NonNull<u8>,
    info: RgbaFrameInfo,
}
impl AppRgbaImage<'_> {
    pub fn info(&self) -> RgbaFrameInfo {
        self.info
    }
    /// Query the AImage dataspace report, not the tracked producer tag.
    pub fn reported_color_tag(&self) -> Result<RgbaColorTag, ImageQueueError> {
        image_color_tag(&self._slot)
    }
    pub fn rows(&self) -> RgbaRows {
        self.rows
    }
    pub fn timestamp_ns(&self) -> i64 {
        self.info.timestamp_ns
    }
    pub fn row(&self, y: usize) -> Option<&[u8]> {
        let range = self.rows.range(y)?;
        // SAFETY: verified full app-owned initialization, exact native
        // plane bounds and row offsets. Reader/image remain exclusively
        // held until the returned row borrow and image guard end.
        Some(unsafe {
            core::slice::from_raw_parts(self.data.as_ptr().add(range.start), range.len())
        })
    }
}
