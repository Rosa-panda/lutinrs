//! Direct app-local native RGBA image queue, from our own initialized CPU
//! producer to an AImageReader consumer. Never obtains external surfaces,
//! display content, camera frames or other apps' images.
use super::{BufferLayout, NativeWindow, PixelFormat, RgbaRows, WindowError};
use core::{
    ffi::c_void,
    marker::PhantomData,
    ptr::{self, NonNull},
};
use std::rc::Rc;

#[repr(C)]
struct Reader {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Image {
    _opaque: [u8; 0],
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
    QueueFull,
    OutstandingImage,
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

/// Private Android producer/consumer queue with one in-flight frame.
/// App-controlled Android BufferQueue may drop earlier posted buffers when
/// multiple frames are pending, so lossless mode reserves exactly one slot. No external Surface or producer injection. The safe producer path
/// writes every visible RGBA byte before handing a buffer to Android.
pub struct AppRgbaQueue {
    reader: NonNull<Reader>,
    producer: Option<NativeWindow>,
    layout: BufferLayout,
    queued: usize,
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
            layout,
            queued: 0,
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
    /// Exactly one copy per visible row; native producer lock may wait on
    /// the system, hence call only on an appropriate app worker thread.
    pub fn post_rgba(&mut self, bytes: &[u8]) -> Result<(), ImageQueueError> {
        self.ready()?;
        if bytes.len() != self.layout.total_bytes() {
            return Err(ImageQueueError::InvalidFrame);
        }
        if self.queued != 0 {
            return Err(ImageQueueError::QueueFull);
        }
        let result = (|| {
            let producer = self.producer.as_mut().ok_or(ImageQueueError::Poisoned)?;
            let mut frame = producer.lock()?;
            let actual = frame.layout();
            if actual.width() != self.layout.width()
                || actual.height() != self.layout.height()
                || actual.format() != PixelFormat::Rgba8888
                || actual.row_bytes() != self.layout.row_bytes()
            {
                return Err(ImageQueueError::InvalidFrame);
            }
            for (index, row) in bytes.chunks_exact(self.layout.row_bytes()).enumerate() {
                frame.write_row(index, row)?;
            }
            frame.post()?;
            Ok(())
        })();
        if result.is_err() {
            // A failed producer operation may have posted an incomplete
            // buffer while unwinding the native lock. Never expose it.
            self.poisoned = true;
        } else {
            self.queued += 1;
        }
        result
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
impl Drop for AppRgbaQueue {
    fn drop(&mut self) {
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
