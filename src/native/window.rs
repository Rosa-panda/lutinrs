//! Thread-confined ownership of an app's native producer window.
//! CPU lock guard and raw surface seam for native renderers, not UI design
//! or screen capture.
use super::{BufferLayout, FrameRateHint, FrameRateSwitch, LayoutError, PixelFormat, PixelRect};
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    mem::MaybeUninit,
    ptr::{self, NonNull},
};
use std::{rc::Rc, sync::OnceLock};
#[repr(C)]
struct Window {
    _opaque: [u8; 0],
}
#[repr(C)]
struct NativeBuffer {
    width: i32,
    height: i32,
    stride: i32,
    format: i32,
    bits: *mut c_void,
    reserved: [u32; 6],
}
const _: () = {
    assert!(core::mem::offset_of!(NativeBuffer, bits) == 16);
    assert!(
        core::mem::offset_of!(NativeBuffer, reserved) == 16 + core::mem::size_of::<*mut c_void>()
    );
    assert!(core::mem::size_of::<NativeBuffer>() == 40 + core::mem::size_of::<*mut c_void>());
};
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_acquire(window: *mut Window);
    fn ANativeWindow_release(window: *mut Window);
    fn ANativeWindow_getWidth(window: *mut Window) -> i32;
    fn ANativeWindow_getHeight(window: *mut Window) -> i32;
    fn ANativeWindow_getFormat(window: *mut Window) -> i32;
    fn ANativeWindow_setBuffersGeometry(
        window: *mut Window,
        width: i32,
        height: i32,
        format: i32,
    ) -> i32;
    fn ANativeWindow_lock(
        window: *mut Window,
        buffer: *mut NativeBuffer,
        dirty: *mut PixelRect,
    ) -> i32;
    fn ANativeWindow_unlockAndPost(window: *mut Window) -> i32;
    fn ANativeWindow_fromSurface(env: *mut c_void, surface: *mut c_void) -> *mut Window;
    fn ANativeWindow_toSurface(env: *mut c_void, window: *mut Window) -> *mut c_void;
}
// Unlike the legacy producer APIs re-exported by libandroid, this API
// is defined only by the public API 26 libnativewindow provider.
#[link(name = "nativewindow")]
unsafe extern "C" {
    fn ANativeWindow_setBuffersTransform(window: *mut Window, transform: i32) -> i32;
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
type PreallocationHint = unsafe extern "C" fn(*mut Window);
fn preallocation_hint_api() -> Option<PreallocationHint> {
    static API: OnceLock<Option<PreallocationHint>> = OnceLock::new();
    *API.get_or_init(|| {
        let symbol = super::image_reader::lookup_optional(c"libnativewindow.so", c"ANativeWindow_tryAllocateBuffers")?;
        // SAFETY: fixed public API 30 symbol with the exact NDK void signature.
        Some(unsafe { core::mem::transmute::<*mut c_void, PreallocationHint>(symbol.as_ptr()) })
    })
}

type SetRate = unsafe extern "C" fn(*mut Window, f32, i8) -> i32;
type SetRateWithStrategy = unsafe extern "C" fn(*mut Window, f32, i8, i8) -> i32;
struct RateApi {
    set: Option<SetRate>,
    set_with_strategy: Option<SetRateWithStrategy>,
}
fn rate_api() -> Option<&'static RateApi> {
    static API: OnceLock<Option<RateApi>> = OnceLock::new();
    API.get_or_init(|| {
        // Only fixed public symbols from libandroid. Keep the one successful
        // loader reference for process lifetime while function pointers live.
        let lib = NonNull::new(unsafe { dlopen(c"libandroid.so".as_ptr(), 2) })?;
        let set = unsafe { dlsym(lib.as_ptr(), c"ANativeWindow_setFrameRate".as_ptr()) };
        let set_with_strategy = unsafe {
            dlsym(
                lib.as_ptr(),
                c"ANativeWindow_setFrameRateWithChangeStrategy".as_ptr(),
            )
        };
        if set.is_null() && set_with_strategy.is_null() {
            unsafe {
                dlclose(lib.as_ptr());
            }
            return None;
        }
        Some(RateApi {
            set: NonNull::new(set)
                .map(|p| unsafe { core::mem::transmute::<*mut c_void, SetRate>(p.as_ptr()) }),
            set_with_strategy: NonNull::new(set_with_strategy).map(|p| unsafe {
                core::mem::transmute::<*mut c_void, SetRateWithStrategy>(p.as_ptr())
            }),
        })
    })
    .as_ref()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowError {
    NullWindow,
    Poisoned,
    InvalidGeometry,
    InvalidRow,
    InvalidDamage,
    DeviceUnsupported { requires: &'static str },
    NullBuffer,
    Layout(LayoutError),
    Native { operation: &'static str, code: i32 },
    Jni(crate::raw::Error),
}
impl core::fmt::Display for WindowError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NullWindow => f.write_str("Android returned a null ANativeWindow; wait for the next surface-created callback"),
            Self::Poisoned => f.write_str("A previous lock or post on this window failed and left it unusable; wait for the next surface-created callback"),
            Self::InvalidGeometry => f.write_str("Pass a buffer width and height greater than zero"),
            Self::InvalidRow => f.write_str("Pass a row index below the locked buffer height"),
            Self::InvalidDamage => f.write_str("Pass damage rectangles inside the window with positive width and height"),
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::NullBuffer => f.write_str("Android locked the window without a buffer; skip this frame"),
            Self::Layout(error) => core::fmt::Display::fmt(error, f),
            Self::Native { operation, code } => write!(f, "{operation} failed with status {code}; the surface was probably destroyed, so wait for the next surface-created callback"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for WindowError {}
impl From<LayoutError> for WindowError {
    fn from(e: LayoutError) -> Self {
        Self::Layout(e)
    }
}
impl From<crate::raw::Error> for WindowError {
    fn from(e: crate::raw::Error) -> Self {
        Self::Jni(e)
    }
}
fn status(op: &'static str, code: i32) -> Result<(), WindowError> {
    if code == 0 {
        Ok(())
    } else {
        Err(WindowError::Native {
            operation: op,
            code,
        })
    }
}
/// Result of an optional native producer preallocation request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeWindowPreallocation {
    Unavailable,
    OverPixelBudget { pixels: u64 },
    /// Android received the hint. No allocation count or outcome is returned.
    HintIssued { width: u32, height: u32 },
}

/// Owned reference to the **producer** endpoint of the app's own Surface.
/// Keep at most one CPU/rendering producer, serialize GPU/CPU access, and
/// discard on app Surface destruction. This does not capture a display.
pub struct NativeWindow {
    ptr: NonNull<Window>,
    poisoned: bool,
    _owner: PhantomData<Rc<()>>,
}
impl NativeWindow {
    /// Acquire an extra reference from a live app-owned ANativeWindow.
    /// # Safety
    /// raw must denote a valid native window producer of this app, caller
    /// owns an existing live reference and guarantees exclusive layout/
    /// rendering control while this guard is used (no competing producers).
    pub unsafe fn retain_raw(raw: NonNull<c_void>) -> Self {
        let ptr = raw.cast::<Window>();
        unsafe { ANativeWindow_acquire(ptr.as_ptr()) };
        Self {
            ptr,
            poisoned: false,
            _owner: PhantomData,
        }
    }
    /// Convert the app's own live Java Surface to a native reference.
    /// Internal helper: the JNI wrapper checks pending exception before/after.
    pub(crate) unsafe fn from_surface_raw(
        env: *mut c_void,
        surface: NonNull<c_void>,
    ) -> Option<Self> {
        let ptr = NonNull::new(unsafe { ANativeWindow_fromSurface(env, surface.as_ptr()) })?;
        Some(Self {
            ptr,
            poisoned: false,
            _owner: PhantomData,
        })
    }
    /// # Safety
    /// env is live in this frame. The window is a real app-owned Android
    /// Surface-backed producer; simultaneous producer use is prohibited.
    pub(crate) unsafe fn to_surface_raw(&self, env: *mut c_void) -> *mut c_void {
        if self.poisoned {
            return ptr::null_mut();
        }
        // SAFETY: this guard holds a strong reference through the conversion.
        unsafe { ANativeWindow_toSurface(env, self.ptr.as_ptr()) }
    }

    /// Adopt exactly one acquired app-owned native producer reference.
    /// SAFETY: caller explicitly transfers the live reference and ownership.
    pub(crate) unsafe fn adopt_owned(raw: NonNull<c_void>) -> Self {
        Self { ptr: raw.cast(), poisoned: false, _owner: PhantomData }
    }
    #[cfg(feature = "media-codec")]
    pub(super) fn is_poisoned(&self) -> bool {
        self.poisoned
    }
    /// Borrow raw ANativeWindow for a native renderer (EGL/Vulkan, etc.).
    /// The reference remains owned here; caller must not release or retain
    /// without performing the platform's corresponding acquire operation.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.ptr.cast()
    }
    pub fn dimensions(&self) -> Result<(i32, i32, PixelFormat), WindowError> {
        let w = unsafe { ANativeWindow_getWidth(self.ptr.as_ptr()) };
        let h = unsafe { ANativeWindow_getHeight(self.ptr.as_ptr()) };
        let format = unsafe { ANativeWindow_getFormat(self.ptr.as_ptr()) };
        if w <= 0 || h <= 0 || format < 0 {
            return Err(WindowError::InvalidGeometry);
        }
        Ok((w, h, format.into()))
    }
    /// Ahead of first render and after choosing geometry, optionally send
    /// Android's preallocation hint for this exclusive producer.
    /// The caller bounds visible pixels per buffer, not stride, queue
    /// length or total native memory. The platform may do nothing. This
    /// call may block; it neither dequeues nor posts a user frame.
    pub fn hint_preallocate_buffers(
        &mut self, max_pixels: u64,
    ) -> Result<NativeWindowPreallocation, WindowError> {
        if self.poisoned { return Err(WindowError::Poisoned); }
        let Some(hint) = preallocation_hint_api() else { return Ok(NativeWindowPreallocation::Unavailable); };
        let (width, height, _) = self.dimensions()?;
        let pixels = width as u64 * height as u64;
        if pixels > max_pixels { return Ok(NativeWindowPreallocation::OverPixelBudget { pixels }); }
        // SAFETY: owned live producer, observed geometry and no buffer guard.
        unsafe { hint(self.ptr.as_ptr()) };
        Ok(NativeWindowPreallocation::HintIssued { width: width as u32, height: height as u32 })
    }

    /// Set buffer geometry for own window only, serialized against locked
    /// buffers. Zero size restores default native geometry; supplied concrete
    /// format is independently checked rather than an arbitrary integer.
    pub fn set_buffers_geometry(
        &mut self,
        width: i32,
        height: i32,
        format: Option<PixelFormat>,
    ) -> Result<(), WindowError> {
        if self.poisoned {
            return Err(WindowError::Poisoned);
        }
        if width < 0 || height < 0 || (width == 0) != (height == 0) {
            return Err(WindowError::InvalidGeometry);
        }
        let format = match format {
            Some(format) => format.raw().ok_or(LayoutError::UnsupportedFormat)?,
            None => 0,
        };
        status("ANativeWindow_setBuffersGeometry", unsafe {
            ANativeWindow_setBuffersGeometry(self.ptr.as_ptr(), width, height, format)
        })
    }
    /// Tag subsequently queued window buffers with a clockwise rotation.
    /// Identity clears it. The native compositor/consumer applies
    /// the transform; this does not rotate CPU memory or the physical display.
    pub fn set_buffer_rotation(&mut self, rotation: super::BufferRotation) -> Result<(), WindowError> {
        if self.poisoned {
            return Err(WindowError::Poisoned);
        }
        // SAFETY: live app-owned producer and typed public NDK transform bits.
        status("ANativeWindow_setBuffersTransform", unsafe {
            ANativeWindow_setBuffersTransform(self.ptr.as_ptr(), rotation.native_bits())
        })
    }

    /// Ask Android to prefer a rate for this app-owned producer window.
    /// A successful request does not mean the display changed modes. The
    /// API 30 fallback is seamless-only; API 31 adds explicit strategies.
    pub fn request_frame_rate(&mut self, hint: FrameRateHint) -> Result<(), WindowError> {
        if self.poisoned {
            return Err(WindowError::Poisoned);
        }
        let api = rate_api().ok_or(WindowError::DeviceUnsupported {
            requires: "ANativeWindow_setFrameRate (Android 11, API 30)",
        })?;
        let window = self.ptr.as_ptr();
        if let Some(set) = api.set_with_strategy {
            return status("ANativeWindow_setFrameRateWithChangeStrategy", unsafe {
                set(
                    window,
                    hint.hz(),
                    hint.compatibility() as i8,
                    hint.switching() as i8,
                )
            });
        }
        let legacy = api
            .set
            .filter(|_| hint.switching() == FrameRateSwitch::SeamlessOnly)
            .ok_or(WindowError::DeviceUnsupported {
                requires: "ANativeWindow_setFrameRateWithChangeStrategy (Android 12, API 31)",
            })?;
        status("ANativeWindow_setFrameRate", unsafe {
            legacy(window, hint.hz(), hint.compatibility() as i8)
        })
    }

    /// Clear the preference, returning this window to the Android default.
    pub fn clear_frame_rate(&mut self) -> Result<(), WindowError> {
        if self.poisoned {
            return Err(WindowError::Poisoned);
        }
        let api = rate_api().ok_or(WindowError::DeviceUnsupported {
            requires: "ANativeWindow_setFrameRate (Android 11, API 30)",
        })?;
        let window = self.ptr.as_ptr();
        // Zero is the public clearing contract, including on platforms
        // whose NDK header provides clearFrameRate only as an inline helper.
        if let Some(set) = api.set_with_strategy {
            return status("ANativeWindow_setFrameRateWithChangeStrategy", unsafe {
                set(window, 0.0, 0, 0)
            });
        }
        let set = api.set.ok_or(WindowError::DeviceUnsupported {
                requires: "ANativeWindow_setFrameRateWithChangeStrategy (Android 12, API 31)",
            })?;
        status("ANativeWindow_setFrameRate", unsafe { set(window, 0.0, 0) })
    }

    /// Lock the full producer buffer for application rendering. The guard
    /// has exclusive access and may expose only checked visible rows.
    /// Android may block until a producer buffer is available.
    pub fn lock(&mut self) -> Result<WindowBuffer<'_>, WindowError> {
        self.lock_inner(None)
    }

    /// Ask Android to preserve pixels outside a requested damage rectangle.
    /// Draw the full returned `WindowBuffer::redraw_rect`: Android may
    /// expand the area, including to the whole buffer. The app must have
    /// initialized a prior frame before relying on preservation.
    pub fn lock_dirty(&mut self, requested: PixelRect) -> Result<WindowBuffer<'_>, WindowError> {
        self.lock_inner(Some(requested))
    }

    fn lock_inner(
        &mut self,
        requested: Option<PixelRect>,
    ) -> Result<WindowBuffer<'_>, WindowError> {
        if self.poisoned {
            return Err(WindowError::Poisoned);
        }
        let mut buffer = MaybeUninit::<NativeBuffer>::uninit();
        let mut redraw = requested;
        let dirty = redraw
            .as_mut()
            .map_or(ptr::null_mut(), |rect| rect as *mut PixelRect);
        status("ANativeWindow_lock", unsafe {
            ANativeWindow_lock(self.ptr.as_ptr(), buffer.as_mut_ptr(), dirty)
        })?;
        // SAFETY: successful NDK lock initialized its buffer descriptor.
        let buffer = unsafe { buffer.assume_init() };
        let layout = BufferLayout::new(
            buffer.width,
            buffer.height,
            buffer.stride,
            buffer.format.into(),
        );
        let bits = NonNull::new(buffer.bits.cast::<u8>());
        match (layout, bits) {
            (Ok(layout), Some(bits)) => {
                let buffer = WindowBuffer {
                    window: self,
                    bits,
                    layout,
                    redraw,
                    locked: true,
                };
                if let (Some(requested), Some(redraw)) = (requested, redraw) {
                    if !redraw.fits_in(layout.width(), layout.height()) || !redraw.covers(requested)
                    {
                        // Guard balances the native lock but can never expose
                        // an invalid platform rectangle to the producer.
                        buffer.window.poisoned = true;
                        return Err(WindowError::InvalidDamage);
                    }
                }
                Ok(buffer)
            }
            (layout, bits) => {
                // Native lock must be balanced even when unsupported format
                // or bad returned geometry prevents exposing the buffer.
                let code = unsafe { ANativeWindow_unlockAndPost(self.ptr.as_ptr()) };
                if code != 0 {
                    self.poisoned = true;
                    return Err(WindowError::Native {
                        operation: "ANativeWindow_unlockAndPost",
                        code,
                    });
                }
                Err(if bits.is_none() {
                    WindowError::NullBuffer
                } else {
                    WindowError::Layout(layout.unwrap_err())
                })
            }
        }
    }
}
impl Drop for NativeWindow {
    fn drop(&mut self) {
        unsafe { ANativeWindow_release(self.ptr.as_ptr()) }
    }
}
/// Exclusive CPU lock. Valid only while Android owns this locked buffer.
/// Explicit post reports failure; on Drop best-effort post balances lock.
pub struct WindowBuffer<'window> {
    window: &'window mut NativeWindow,
    bits: NonNull<u8>,
    layout: BufferLayout,
    redraw: Option<PixelRect>,
    locked: bool,
}
impl WindowBuffer<'_> {
    pub fn layout(&self) -> BufferLayout {
        self.layout
    }
    /// Required redraw area for lock_dirty, or None for a full lock.
    pub fn redraw_rect(&self) -> Option<PixelRect> {
        self.redraw
    }
    /// Writable visible-row memory without exposing stride padding or making
    /// any claim that native buffer contents are initialized Rust values.
    /// A renderer should populate all required visible pixels before post.
    pub fn row_mut(&mut self, row: usize) -> Option<&mut [MaybeUninit<u8>]> {
        let range = self.layout.visible_row(row)?;
        // SAFETY: validated visible-row geometry in a successful native
        // lock. MaybeUninit prevents safe reads of unspecified prior bytes.
        // &mut self prevents overlapping borrows and post during access.
        Some(unsafe {
            core::slice::from_raw_parts_mut(
                self.bits
                    .as_ptr()
                    .add(range.start)
                    .cast::<MaybeUninit<u8>>(),
                range.len(),
            )
        })
    }
    /// Copy a complete visible row from application-owned initialized bytes.
    pub fn write_row(&mut self, row: usize, data: &[u8]) -> Result<(), WindowError> {
        let range = self
            .layout
            .visible_row(row)
            .ok_or(WindowError::InvalidRow)?;
        if data.len() != range.len() {
            return Err(WindowError::InvalidRow);
        }
        let output = self.row_mut(row).ok_or(WindowError::InvalidRow)?;
        // SAFETY: checked exact row length, source cannot alias mutable
        // buffer through safe borrowing, writes initialize visible bytes.
        unsafe {
            ptr::copy_nonoverlapping(data.as_ptr(), output.as_mut_ptr().cast::<u8>(), data.len())
        };
        Ok(())
    }
    /// Copy a fully initialized tightly packed image into the native
    /// producer. Contiguous rows use one copy, padded layouts leave padding.
    pub fn write_packed(&mut self, data: &[u8]) -> Result<(), WindowError> {
        // SAFETY: the native buffer is locked and exclusively borrowed.
        unsafe { super::surface_layout::copy_packed_visible(self.layout, self.bits, data) }?;
        Ok(())
    }
    /// Copy only the platform-required redraw bounds from a full frame with
    /// a byte stride. The source coordinates start at the frame origin
    /// and use this buffer's visible dimensions and pixel format. For a
    /// full lock, copy the whole frame. A dirty lock may also expand to
    /// the whole frame. Invalid source size/stride writes no pixels.
    pub fn write_redraw_from_frame(
        &mut self,
        data: &[u8],
        byte_stride: usize,
    ) -> Result<(), WindowError> {
        // SAFETY: native buffer is locked and exclusively borrowed; the
        // source cannot alias its mutable storage through safe Rust.
        unsafe {
            super::surface_layout::copy_visible_redraw(
                self.layout, self.bits, self.redraw, data, byte_stride,
            )
        }?;
        Ok(())
    }

    /// Copy only a source tile that exactly matches Android's returned
    /// redraw rectangle. Its row zero starts at the tile's upper left.
    /// A full lock requires the full visible rectangle. Only visible
    /// tile bytes are copied; both source and native padding are ignored.
    /// Wrong bounds or an undersized stride/slice write no pixels.
    pub fn write_redraw_from_tile(
        &mut self,
        tile: PixelRect,
        data: &[u8],
        byte_stride: usize,
    ) -> Result<(), WindowError> {
        let matches = self.redraw.map_or_else(
            || tile.x() == (0..self.layout.width()) && tile.y() == (0..self.layout.height()),
            |required| required == tile,
        );
        if !matches {
            return Err(WindowError::InvalidDamage);
        }
        // SAFETY: the guard exclusively owns the locked native producer
        // buffer and safe callers cannot alias it with an initialized source.
        unsafe { super::surface_layout::copy_redraw_tile(self.layout, self.bits, tile, data, byte_stride) }?;
        Ok(())
    }

    /// Fill the platform-required redraw rectangle with a single RGBA8888
    /// color, or the whole visible buffer for a full lock. This never
    /// changes row padding or posts the buffer. With a dirty lock, Android's
    /// returned redraw rectangle can exceed the caller's original request.
    pub fn fill_rgba8888_redraw(&mut self, rgba: [u8; 4]) -> Result<(), WindowError> {
        // SAFETY: the successful lock validated the layout and gives this
        // guard exclusive access to the destination until post.
        unsafe { super::surface_layout::fill_rgba8888_redraw(self.layout, self.bits, self.redraw, rgba) }?;
        Ok(())
    }

    /// Fill a RGBA8888 rectangle within the locked window's redraw area.
    /// Refuses coordinates outside the actual dirty bounds; callers must
    /// still initialize the rest of the required redraw before posting.
    pub fn fill_rgba8888_region(&mut self, rect: PixelRect, rgba: [u8; 4]) -> Result<(), WindowError> {
        if !rect.fits_in(self.layout.width(), self.layout.height())
            || self.redraw.is_some_and(|required| !required.covers(rect))
        {
            return Err(WindowError::InvalidDamage);
        }
        // SAFETY: the guard holds exclusive access to the successfully
        // locked producer buffer, and the rectangle was just bounded.
        unsafe { super::surface_layout::fill_rgba8888_redraw(self.layout, self.bits, Some(rect), rgba) }?;
        Ok(())
    }

    /// Fill visible row bytes. Does not access stride padding.
    pub fn fill_row(&mut self, row: usize, value: u8) -> Result<(), WindowError> {
        let output = self.row_mut(row).ok_or(WindowError::InvalidRow)?;
        output.fill(MaybeUninit::new(value));
        Ok(())
    }
    pub fn post(mut self) -> Result<(), WindowError> {
        self.post_inner()
    }
    fn post_inner(&mut self) -> Result<(), WindowError> {
        if !self.locked {
            return Ok(());
        }
        self.locked = false;
        let code = unsafe { ANativeWindow_unlockAndPost(self.window.ptr.as_ptr()) };
        if code != 0 {
            self.window.poisoned = true;
        }
        status("ANativeWindow_unlockAndPost", code)
    }
}
impl Drop for WindowBuffer<'_> {
    fn drop(&mut self) {
        let _ = self.post_inner();
    }
}


#[path = "window_color.rs"]
mod window_color;
