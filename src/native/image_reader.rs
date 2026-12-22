//! Direct app-local native RGBA image queue, from our own initialized CPU
//! producer to an AImageReader consumer. Never obtains external surfaces,
//! display content, camera frames or other apps' images.
use super::image_readiness::{self, ImageReadyPublisher};
use super::{
    BufferLayout, ImageReadiness, NativeWindow, PixelFormat, PixelRect, RgbaRows, WindowBuffer,
    WindowError,
};
use core::{
    ffi::c_void,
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
struct Reader {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Image {
    _opaque: [u8; 0],
}
type ImageCallback = unsafe extern "C" fn(*mut c_void, *mut Reader);
#[repr(C)]
struct ImageListener {
    context: *mut c_void,
    available: Option<ImageCallback>,
}
#[repr(C)]
struct Crop {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
const RGBA: i32 = 1;
const CPU_READ_OFTEN: u64 = 3;
const NO_BUFFER: i32 = -30001;

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AImageReader_newWithUsage(
        width: i32,
        height: i32,
        format: i32,
        usage: u64,
        max_images: i32,
        out: *mut *mut Reader,
    ) -> i32;
    fn AImageReader_delete(reader: *mut Reader);
    fn AImageReader_setImageListener(reader: *mut Reader, listener: *mut ImageListener) -> i32;
    fn AImageReader_getWindow(reader: *mut Reader, out: *mut *mut c_void) -> i32;
    fn AImageReader_acquireNextImage(reader: *mut Reader, out: *mut *mut Image) -> i32;
    fn AImage_delete(image: *mut Image);
    fn AImage_getWidth(image: *const Image, out: *mut i32) -> i32;
    fn AImage_getHeight(image: *const Image, out: *mut i32) -> i32;
    fn AImage_getFormat(image: *const Image, out: *mut i32) -> i32;
    fn AImage_getNumberOfPlanes(image: *const Image, out: *mut i32) -> i32;
    fn AImage_getCropRect(image: *const Image, out: *mut Crop) -> i32;
    fn AImage_getTimestamp(image: *const Image, out: *mut i64) -> i32;
    fn AImage_getPlaneData(
        image: *const Image,
        index: i32,
        data: *mut *mut u8,
        length: *mut i32,
    ) -> i32;
    fn AImage_getPlaneRowStride(image: *const Image, index: i32, stride: *mut i32) -> i32;
    fn AImage_getPlanePixelStride(image: *const Image, index: i32, stride: *mut i32) -> i32;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageQueueError {
    InvalidConfig,
    InvalidFrame,
    MissingInitialFrame,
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
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ImageQueueError {}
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
/// Private Android producer/consumer queue with one in-flight frame.
/// App-controlled Android BufferQueue may drop earlier posted buffers when
/// multiple frames are pending, so lossless mode reserves exactly one slot. No external Surface or producer injection. The safe producer path
/// writes every visible RGBA byte before handing a buffer to Android.
pub struct AppRgbaQueue {
    reader: NonNull<Reader>,
    producer: Option<NativeWindow>,
    readiness: Option<ReadinessBinding>,
    layout: BufferLayout,
    queued: usize,
    has_baseline: bool,
    outstanding: bool,
    poisoned: bool,
    _thread: PhantomData<Rc<()>>,
}
impl AppRgbaQueue {
    pub fn new(width: i32, height: i32, max_images: i32) -> Result<Self, ImageQueueError> {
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
    /// Post a fully initialized tightly packed app-owned RGBA image.
    /// A second post is rejected until the previous frame is acquired and
    /// released; the native queue may otherwise drop an earlier frame.
    /// A tight buffer uses one copy; padded buffers copy visible rows only. Native producer lock may wait on
    /// the system, hence call only on an appropriate app worker thread.
    pub fn post_rgba(&mut self, bytes: &[u8]) -> Result<(), ImageQueueError> {
        self.ready()?;
        if bytes.len() != self.layout.total_bytes() {
            return Err(ImageQueueError::InvalidFrame);
        }
        if self.queued != 0 {
            return Err(ImageQueueError::QueueFull);
        }
        self.post_visible(None, |frame| frame.write_packed(bytes))
            .map(|_| ())
    }

    /// Generate visible RGBA pixels directly in Android's locked native
    /// buffer, in row-major order, without a packed Rust staging image.
    /// The callback is not invoked if the preceding image is still pending.
    /// On unwind the private frame is cleared before native unlock, and the
    /// queue does not make it available to the caller.
    pub fn post_rgba_generated(
        &mut self,
        pixel_at: impl FnMut(usize, usize) -> [u8; 4],
    ) -> Result<(), ImageQueueError> {
        self.ready()?;
        if self.queued != 0 {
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
        self.queued = 1;
        self.has_baseline = true;
        self.poisoned = false;
        Ok(redraw)
    }
    /// Acquire the next fully posted app frame; no implicit retry loop.
    /// Android may wait on its producer fence before CPU data access.
    pub fn try_acquire(&mut self) -> Result<Option<AppRgbaImage<'_>>, ImageQueueError> {
        self.ready()?;
        if self.queued == 0 {
            return Ok(None);
        }
        let mut image = ptr::null_mut();
        let code = unsafe { AImageReader_acquireNextImage(self.reader.as_ptr(), &mut image) };
        if code == NO_BUFFER {
            return Ok(None);
        }
        if let Err(error) = status("AImageReader_acquireNextImage", code) {
            self.poisoned = true;
            return Err(error);
        }
        let Some(image) = NonNull::new(image) else {
            self.poisoned = true;
            return Err(ImageQueueError::InvalidFrame);
        };
        self.queued -= 1;
        // Construct a guard before reading metadata, so any failed step
        // releases the exact native image rather than exhausting the queue.
        self.outstanding = true;
        let mut guard = AppRgbaImage {
            owner: self,
            image,
            rows: None,
            data: NonNull::dangling(),
            timestamp_ns: 0,
        };
        guard.inspect()?;
        Ok(Some(guard))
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
/// An acquired image and direct borrowed view of initialized visible rows.
/// Padding is never read. Dropping it releases the specific queue slot.
pub struct AppRgbaImage<'a> {
    owner: &'a mut AppRgbaQueue,
    image: NonNull<Image>,
    rows: Option<RgbaRows>,
    data: NonNull<u8>,
    timestamp_ns: i64,
}
impl AppRgbaImage<'_> {
    fn inspect(&mut self) -> Result<(), ImageQueueError> {
        let image = self.image.as_ptr();
        let (mut width, mut height, mut format, mut count, mut stride, mut pixel, mut len) =
            (0, 0, 0, 0, 0, 0, 0);
        let mut crop = Crop {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut data = ptr::null_mut();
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
        if format != RGBA
            || count != 1
            || width != self.owner.layout.width() as i32
            || height != self.owner.layout.height() as i32
            || crop.left != 0
            || crop.top != 0
            || crop.right != width
            || crop.bottom != height
        {
            return Err(ImageQueueError::InvalidFrame);
        }
        status("AImage_getPlanePixelStride", unsafe {
            AImage_getPlanePixelStride(image, 0, &mut pixel)
        })?;
        status("AImage_getPlaneRowStride", unsafe {
            AImage_getPlaneRowStride(image, 0, &mut stride)
        })?;
        status("AImage_getPlaneData", unsafe {
            AImage_getPlaneData(image, 0, &mut data, &mut len)
        })?;
        status("AImage_getTimestamp", unsafe {
            AImage_getTimestamp(image, &mut self.timestamp_ns)
        })?;
        self.rows = Some(
            RgbaRows::new(width, height, stride, pixel, len)
                .ok_or(ImageQueueError::InvalidFrame)?,
        );
        self.data = NonNull::new(data).ok_or(ImageQueueError::InvalidFrame)?;
        Ok(())
    }
    pub fn rows(&self) -> RgbaRows {
        self.rows.expect("inspected before returning")
    }
    pub fn timestamp_ns(&self) -> i64 {
        self.timestamp_ns
    }
    pub fn row(&self, y: usize) -> Option<&[u8]> {
        let range = self.rows?.range(y)?;
        // SAFETY: verified full app-owned initialization, exact native
        // plane bounds and row offsets. Reader/image remain exclusively
        // held until the returned row borrow and image guard end.
        Some(unsafe {
            core::slice::from_raw_parts(self.data.as_ptr().add(range.start), range.len())
        })
    }
}
impl Drop for AppRgbaImage<'_> {
    fn drop(&mut self) {
        unsafe {
            AImage_delete(self.image.as_ptr());
        }
        self.owner.outstanding = false;
    }
}
