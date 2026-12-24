//! Borrow visible rows from an app-supplied software bitmap using libjnigraphics.
use super::calls::method_id;
use super::super::{Env, Error, RawEnv};
use crate::native::JavaHardwareBuffer;
use core::{ffi::c_void, marker::PhantomData, ptr::NonNull, slice};
use std::{rc::Rc, sync::OnceLock};

const RGBA_8888: i32 = 1;
const IS_HARDWARE: u32 = 1 << 31;

#[derive(Default)]
#[repr(C)]
struct BitmapInfo {
    width: u32,
    height: u32,
    stride: u32,
    format: i32,
    flags: u32,
}
const _: () = {
    assert!(core::mem::size_of::<BitmapInfo>() == 20);
    assert!(core::mem::offset_of!(BitmapInfo, format) == 12);
    assert!(core::mem::offset_of!(BitmapInfo, flags) == 16);
};

#[link(name = "jnigraphics")]
unsafe extern "C" {
    fn AndroidBitmap_getInfo(env: *mut RawEnv, bitmap: *mut c_void, info: *mut BitmapInfo) -> i32;
    fn AndroidBitmap_lockPixels(env: *mut RawEnv, bitmap: *mut c_void, out: *mut *mut c_void) -> i32;
    fn AndroidBitmap_unlockPixels(env: *mut RawEnv, bitmap: *mut c_void) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AppBitmapError {
    Bridge(Error),
    NotSoftwareRgba8888,
    NotHardware,
    Immutable,
    InvalidLayout,
    ByteLimit,
    Native { function: &'static str, code: i32 },
}
impl From<Error> for AppBitmapError {
    fn from(error: Error) -> Self { Self::Bridge(error) }
}
impl core::fmt::Display for AppBitmapError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => error.fmt(f),
            Self::NotSoftwareRgba8888 => f.write_str("requires a software RGBA8888 bitmap"),
            Self::NotHardware => f.write_str("requires a hardware-backed bitmap"),
            Self::Immutable => f.write_str("Bitmap does not permit writes"),
            Self::InvalidLayout => f.write_str("invalid native bitmap layout"),
            Self::ByteLimit => f.write_str("bitmap extent is larger than the caller's byte limit"),
            Self::Native { function, code } => write!(f, "{function} failed: {code}"),
        }
    }
}
impl std::error::Error for AppBitmapError {}

/// A thread-local read-only view. Only visible bytes are available; row
/// padding never forms a Rust slice. Color space and alpha representation
/// are unchanged; Android can store premultiplied channels.
pub struct AppBitmapRgbaRows<'view> {
    pixels: NonNull<u8>,
    width: u32,
    height: u32,
    stride: usize,
    row_bytes: usize,
    _view: PhantomData<&'view [u8]>,
    _thread: PhantomData<Rc<()>>,
}
impl AppBitmapRgbaRows<'_> {
    pub const fn width(&self) -> u32 { self.width }
    pub const fn height(&self) -> u32 { self.height }

    /// Exactly four stored bytes per pixel, with no row padding.
    pub fn row(&self, index: u32) -> Option<&[u8]> {
        if index >= self.height {
            return None;
        }
        let offset = index as usize * self.stride;
        // SAFETY: the NDK pixel lock remains held; the view constructor
        // validates the whole reachable extent and the caller excludes
        // mutation of initialized visible bytes.
        Some(unsafe { slice::from_raw_parts(self.pixels.as_ptr().add(offset), self.row_bytes) })
    }
}

/// Exclusive view of initialized visible RGBA rows. Writes take effect
/// immediately; returning an error or unwinding does not roll them back.
pub struct AppBitmapRgbaRowsMut<'view> {
    view: AppBitmapRgbaRows<'view>,
    _exclusive: PhantomData<&'view mut [u8]>,
}
impl AppBitmapRgbaRowsMut<'_> {
    pub const fn width(&self) -> u32 { self.view.width() }
    pub const fn height(&self) -> u32 { self.view.height() }

    pub fn row(&self, index: u32) -> Option<&[u8]> { self.view.row(index) }

    /// Only the visible part of one row. Preserve the Bitmap's original
    /// alpha convention (including premultiplication if configured).
    pub fn row_mut(&mut self, index: u32) -> Option<&mut [u8]> {
        if index >= self.view.height {
            return None;
        }
        let offset = index as usize * self.view.stride;
        // SAFETY: validated native layout, active lock and exclusive
        // storage guaranteed by the unsafe entry point; no other safe row
        // access can overlap this mutable borrow.
        Some(unsafe {
            slice::from_raw_parts_mut(self.view.pixels.as_ptr().add(offset), self.view.row_bytes)
        })
    }
}

fn byte_extent(info: &BitmapInfo, limit: usize) -> Result<(usize, usize), AppBitmapError> {
    let row = (info.width as usize).checked_mul(4).ok_or(AppBitmapError::InvalidLayout)?;
    let stride = info.stride as usize;
    if row == 0 || info.height == 0 || stride < row {
        return Err(AppBitmapError::InvalidLayout);
    }
    let extent = (info.height as usize - 1).checked_mul(stride)
        .and_then(|offset| offset.checked_add(row))
        .filter(|&size| size <= isize::MAX as usize)
        .ok_or(AppBitmapError::InvalidLayout)?;
    if extent > limit {
        return Err(AppBitmapError::ByteLimit);
    }
    Ok((row, stride))
}

struct PixelLock<'env, 'thread> {
    env: &'env Env<'thread>,
    bitmap: NonNull<c_void>,
    active: bool,
}
impl PixelLock<'_, '_> {
    fn unlock(mut self) -> Result<(), AppBitmapError> {
        self.active = false;
        // SAFETY: this guard owns exactly one NDK lock in this JNI frame.
        let status = unsafe { AndroidBitmap_unlockPixels(self.env.ptr.as_ptr(), self.bitmap.as_ptr()) };
        if self.env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        if status != 0 {
            return Err(AppBitmapError::Native { function: "AndroidBitmap_unlockPixels", code: status });
        }
        Ok(())
    }
}
impl Drop for PixelLock<'_, '_> {
    fn drop(&mut self) {
        if self.active {
            let _ = self.env.with_preserved_drop_exception(|| {
                // SAFETY: this guard still owns the lock, and any original
                // pending Java exception has been set aside by the helper.
                let _ = unsafe { AndroidBitmap_unlockPixels(self.env.ptr.as_ptr(), self.bitmap.as_ptr()) };
            });
        }
    }
}

impl Env<'_> {
    /// Borrow readable visible software RGBA8888 rows in place for one
    /// Rust callback. The extent budget includes inter-row padding but
    /// the view never exposes it. Nothing is copied, converted or kept
    /// after unlocking. Hardware bitmaps are not mapped implicitly.
    /// Android's unlock may notify graphics caches even for a reader.
    ///
    /// # Safety
    /// `bitmap` must be a valid, strong reference to an app-owned bitmap
    /// in this JNI frame. The caller ensures initialized visible pixels
    /// and excludes all mutation, reconfiguration, drawing into or
    /// recycling of its storage until the callback returns. Use the
    /// callback for Rust work only; do not call JNI or retain row pointers.
    pub unsafe fn with_app_rgba_bitmap_rows<R>(
        &self,
        bitmap: NonNull<c_void>,
        max_extent_bytes: usize,
        inspect: impl for<'view> FnOnce(AppBitmapRgbaRows<'view>) -> R,
    ) -> Result<R, AppBitmapError> {
        // SAFETY: caller keeps this live Bitmap stable throughout the closure.
        unsafe { self.with_app_rgba_rows(bitmap, max_extent_bytes, false, inspect) }
    }

    /// Write visible software RGBA8888 rows in place. The object must be
    /// marked mutable by the Android SDK. Byte limits and row bounds are
    /// identical to the read-only view, and no padding is exposed.
    ///
    /// # Safety
    /// Pass a live JNI strong reference for an app-owned Bitmap with
    /// initialized visible pixels. The caller excludes all other reads
    /// and writes of the backing storage (including rendering, aliases,
    /// recycling, and reconfiguration) for the callback's duration.
    /// Do not call JNI or retain row pointers in the callback.
    pub unsafe fn with_app_rgba_bitmap_rows_mut<R>(
        &self,
        bitmap: NonNull<c_void>,
        max_extent_bytes: usize,
        edit: impl for<'view> FnOnce(AppBitmapRgbaRowsMut<'view>) -> R,
    ) -> Result<R, AppBitmapError> {
        // SAFETY: caller guarantees exclusive initialized app storage;
        // the helper rejects an immutable Bitmap before its NDK lock.
        unsafe {
            self.with_app_rgba_rows(bitmap, max_extent_bytes, true, |view| {
                edit(AppBitmapRgbaRowsMut { view, _exclusive: PhantomData })
            })
        }
    }

    /// Internal: the caller satisfies the selected read/mutate contract.
    unsafe fn with_app_rgba_rows<R>(
        &self,
        bitmap: NonNull<c_void>,
        max_extent_bytes: usize,
        require_mutable: bool,
        inspect: impl for<'view> FnOnce(AppBitmapRgbaRows<'view>) -> R,
    ) -> Result<R, AppBitmapError> {
        // SAFETY: the caller supplies a live app Bitmap with stable layout.
        let info = unsafe { self.checked_app_bitmap_info(bitmap, require_mutable)? };
        if info.format != RGBA_8888 || info.flags & IS_HARDWARE != 0 {
            return Err(AppBitmapError::NotSoftwareRgba8888);
        }
        let (row_bytes, stride) = byte_extent(&info, max_extent_bytes)?;
        let mut pointer = core::ptr::null_mut();
        // SAFETY: checked software Bitmap with storage kept live by caller.
        let status = unsafe { AndroidBitmap_lockPixels(self.ptr.as_ptr(), bitmap.as_ptr(), &mut pointer) };
        let guard = (status == 0).then(|| PixelLock { env: self, bitmap, active: true });
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        let guard = guard.ok_or(AppBitmapError::Native { function: "AndroidBitmap_lockPixels", code: status })?;
        let pixels = NonNull::new(pointer.cast()).ok_or(AppBitmapError::InvalidLayout)?;
        let value = inspect(AppBitmapRgbaRows {
            pixels,
            width: info.width,
            height: info.height,
            stride,
            row_bytes,
            _view: PhantomData,
            _thread: PhantomData,
        });
        guard.unlock()?;
        Ok(value)
    }

    /// Retain an independent metadata-only reference to the allocation
    /// behind an app-supplied hardware Bitmap (API 30+). Does not lock
    /// pixels, import to GPU, or retain the Java Bitmap or its ColorSpace.
    ///
    /// # Safety
    /// `bitmap` must be a live app-owned strong reference in the current
    /// JNI frame. Exclude recycling or reconfiguration during acquisition.
    pub unsafe fn retain_app_bitmap_hardware_buffer(
        &self,
        bitmap: NonNull<c_void>,
    ) -> Result<JavaHardwareBuffer, AppBitmapError> {
        type Get = unsafe extern "C" fn(*mut RawEnv, *mut c_void, *mut *mut c_void) -> i32;
        static API: OnceLock<Option<Get>> = OnceLock::new();
        self.ready_table()?;
        let get = API.get_or_init(|| {
            let symbol = crate::native::lookup_native_symbol(c"libjnigraphics.so", c"AndroidBitmap_getHardwareBuffer")?;
            // SAFETY: ABI matches the public declaration and the library is retained.
            Some(unsafe { core::mem::transmute::<*mut c_void, Get>(symbol.as_ptr()) })
        }).ok_or(Error::MissingFunction("AndroidBitmap_getHardwareBuffer"))?;
        // SAFETY: caller supplies a live app Bitmap with stable layout.
        let info = unsafe { self.checked_app_bitmap_info(bitmap, false)? };
        if info.flags & IS_HARDWARE == 0 {
            return Err(AppBitmapError::NotHardware);
        }
        let mut raw = core::ptr::null_mut();
        // SAFETY: a live hardware Bitmap and storage for the transferred pointer.
        let status = unsafe { get(self.ptr.as_ptr(), bitmap.as_ptr(), &mut raw) };
        let owner = if status == 0 {
            NonNull::new(raw).map(|raw| {
                // SAFETY: the successful NDK call transferred one acquired reference.
                unsafe { JavaHardwareBuffer::from_acquired(raw) }
            })
        } else {
            None
        };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        if status != 0 {
            return Err(AppBitmapError::Native { function: "AndroidBitmap_getHardwareBuffer", code: status });
        }
        owner.ok_or(Error::NullResult("AndroidBitmap_getHardwareBuffer").into())
    }

    // Caller supplies a live JNI strong reference valid in this frame.
    unsafe fn checked_app_bitmap_info(
        &self,
        bitmap: NonNull<c_void>,
        require_mutable: bool,
    ) -> Result<BitmapInfo, AppBitmapError> {
        let class = self.find_class(c"android/graphics/Bitmap")?;
        // SAFETY: caller supplies a live strong reference in this JNI frame.
        if !unsafe { class.is_instance(bitmap)? } {
            return Err(Error::UnexpectedJavaType("Bitmap").into());
        }
        let mut info = BitmapInfo::default();
        // SAFETY: type, stable bitmap layout and output ABI are checked.
        let status = unsafe { AndroidBitmap_getInfo(self.ptr.as_ptr(), bitmap.as_ptr(), &mut info) };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        if status != 0 {
            return Err(AppBitmapError::Native { function: "AndroidBitmap_getInfo", code: status });
        }
        if require_mutable {
            if info.format != RGBA_8888 || info.flags & IS_HARDWARE != 0 {
                return Err(AppBitmapError::NotSoftwareRgba8888);
            }
            let table = self.ready_table()?;
            let method = method_id(self, &class, c"isMutable", c"()Z", "Bitmap.isMutable")?;
            // SAFETY: exact CallBooleanMethodA JNI slot and zero-argument SDK method.
            let call = unsafe { core::ptr::addr_of!((*table).call_boolean_method_a).read() }
                .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
            let allowed = unsafe { call(self.ptr.as_ptr(), bitmap.as_ptr(), method.as_ptr(), core::ptr::null()) };
            if self.exception_pending()? {
                return Err(Error::PendingException.into());
            }
            if allowed == 0 {
                return Err(AppBitmapError::Immutable);
            }
        }
        Ok(info)
    }
}
