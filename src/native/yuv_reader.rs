//! Own a CPU-readable YUV ImageReader and its separate producer endpoint.
//! Does not create a camera, capture session, or route from another app.
use super::{
    image_reader::{
        get_data_space_api, AImageReader_acquireLatestImage, AImageReader_acquireNextImage,
        AImageReader_delete, AImageReader_getWindow, AImageReader_newWithUsage, AImage_delete,
        AImage_getTimestamp, Image, Reader,
    },
    AndroidDataSpace, NativeWindow, Yuv420View, YuvPlaneError,
};
use core::{ffi::c_void, marker::PhantomData, ptr::NonNull};
use std::rc::Rc;

const CPU_READ_OFTEN: u64 = 3;
const YUV_420_888: i32 = 0x23;
const NO_BUFFER_AVAILABLE: i32 = -30001;
const PUBLIC_SLOT_LIMIT: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YuvReaderError {
    InvalidConfiguration,
    MissingOutput,
    Platform { function: &'static str, status: i32 },
    Planes(YuvPlaneError),
}
fn check(function: &'static str, status: i32) -> Result<(), YuvReaderError> {
    if status == 0 {
        Ok(())
    } else {
        Err(YuvReaderError::Platform { function, status })
    }
}

struct ReaderOwner(NonNull<Reader>);
impl Drop for ReaderOwner {
    fn drop(&mut self) {
        // SAFETY: matching destruction of our original ImageReader.
        unsafe { AImageReader_delete(self.0.as_ptr()) };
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
        if width <= 0
            || height <= 0
            || width % 2 != 0
            || height % 2 != 0
            || !(2..=PUBLIC_SLOT_LIMIT).contains(&slots)
            || i64::from(width) * i64::from(height) > i64::from(i32::MAX) / 2
        {
            return Err(YuvReaderError::InvalidConfiguration);
        }
        let mut reader = core::ptr::null_mut();
        // SAFETY: checked dimensions, CPU-readable YUV format, and exact output slot.
        check("AImageReader_newWithUsage", unsafe {
            AImageReader_newWithUsage(
                width,
                height,
                YUV_420_888,
                CPU_READ_OFTEN,
                slots,
                &mut reader,
            )
        })?;
        let owner = ReaderOwner(NonNull::new(reader).ok_or(YuvReaderError::MissingOutput)?);
        let mut window = core::ptr::null_mut();
        // SAFETY: use the owned live reader; returned window remains reader-owned.
        check("AImageReader_getWindow", unsafe {
            AImageReader_getWindow(owner.0.as_ptr(), &mut window)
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
    pub fn try_next(&mut self) -> Result<Option<AppYuvFrame<'_>>, YuvReaderError> {
        self.acquire(false)
    }
    /// May drop older frames. Slots are always at least two to permit the
    /// NDK's acquire-latest drain with no loaded client image.
    pub fn try_latest(&mut self) -> Result<Option<AppYuvFrame<'_>>, YuvReaderError> {
        self.acquire(true)
    }
    fn acquire(&mut self, latest: bool) -> Result<Option<AppYuvFrame<'_>>, YuvReaderError> {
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
        let status = unsafe { function(self.owner.0.as_ptr(), &mut image) };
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

/// A released image cannot be reused while any borrowed plane remains live.
pub struct AppYuvFrame<'reader> {
    image: NonNull<Image>,
    _reader: PhantomData<&'reader mut ReaderOwner>,
    _thread: PhantomData<Rc<()>>,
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
