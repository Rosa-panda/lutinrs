//! Native EGL 1.4 rendering resources for the application's own surfaces.
//! EGL displays are process-global and therefore are never auto-terminated
//! by this module. Contexts and surfaces have independent Rust ownership.
use super::{EglPartialRedraw, EglRedrawPlan, egl_redraw::RedrawHistory};
use super::egl_swap_interval::EglSwapIntervalBounds;
use super::{NativeWindow, PixelRect, egl_damage::to_egl_rectangles};
use core::{
    cell::OnceCell,
    ffi::{CStr, c_char, c_void},
    ptr,
};
use std::{marker::PhantomData, rc::Rc};

type Handle = *mut c_void;
type EglBoolean = u32;
const NONE: i32 = 0x3038;
const SURFACE_TYPE: i32 = 0x3033;
const PBUFFER_BIT: i32 = 1;
const WINDOW_BIT: i32 = 4;
const RENDERABLE_TYPE: i32 = 0x3040;
const ES2_BIT: i32 = 4;
const ES_API: u32 = 0x30a0;
const CLIENT_VERSION: i32 = 0x3098;
const WIDTH: i32 = 0x3057;
const HEIGHT: i32 = 0x3056;
const RED_SIZE: i32 = 0x3024;
const GREEN_SIZE: i32 = 0x3023;
const BLUE_SIZE: i32 = 0x3022;
const ALPHA_SIZE: i32 = 0x3021;
const NATIVE_VISUAL_ID: i32 = 0x302e;
const EXTENSIONS: i32 = 0x3055;
const BUFFER_AGE: i32 = 0x313d;
const SWAP_BEHAVIOR: i32 = 0x3093;
const BUFFER_DESTROYED: i32 = 0x3095;
const RECORDABLE_ANDROID: i32 = 0x3142;
const MIN_SWAP_INTERVAL: i32 = 0x303b;
const MAX_SWAP_INTERVAL: i32 = 0x303c;
const DRAW: i32 = 0x3059;
type EglProc = unsafe extern "C" fn();
type SwapDamageFn = unsafe extern "C" fn(Handle, Handle, *mut i32, i32) -> EglBoolean;
type PresentationTime = unsafe extern "C" fn(Handle, Handle, i64) -> EglBoolean;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(native_display: Handle) -> Handle;
    fn eglInitialize(display: Handle, major: *mut i32, minor: *mut i32) -> EglBoolean;
    fn eglGetError() -> i32;
    fn eglBindAPI(api: u32) -> EglBoolean;
    fn eglQueryAPI() -> u32;
    fn eglChooseConfig(
        display: Handle,
        attrs: *const i32,
        configs: *mut Handle,
        size: i32,
        count: *mut i32,
    ) -> EglBoolean;
    fn eglGetConfigAttrib(
        display: Handle,
        config: Handle,
        attr: i32,
        value: *mut i32,
    ) -> EglBoolean;
    fn eglCreateContext(
        display: Handle,
        config: Handle,
        share: Handle,
        attrs: *const i32,
    ) -> Handle;
    fn eglDestroyContext(display: Handle, context: Handle) -> EglBoolean;
    fn eglCreatePbufferSurface(display: Handle, config: Handle, attrs: *const i32) -> Handle;
    fn eglCreateWindowSurface(
        display: Handle,
        config: Handle,
        window: Handle,
        attrs: *const i32,
    ) -> Handle;
    fn eglDestroySurface(display: Handle, surface: Handle) -> EglBoolean;
    fn eglGetCurrentContext() -> Handle;
    fn eglGetCurrentDisplay() -> Handle;
    fn eglGetCurrentSurface(which: i32) -> Handle;
    fn eglSwapInterval(display: Handle, interval: i32) -> EglBoolean;
    fn eglMakeCurrent(display: Handle, draw: Handle, read: Handle, ctx: Handle) -> EglBoolean;
    fn eglSwapBuffers(display: Handle, surface: Handle) -> EglBoolean;
    fn eglQuerySurface(display: Handle, surface: Handle, attr: i32, value: *mut i32) -> EglBoolean;
    fn eglTerminate(display: Handle) -> EglBoolean;
    fn eglQueryString(display: Handle, name: i32) -> *const c_char;
    fn eglGetProcAddress(name: *const c_char) -> Option<EglProc>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EglError {
    InvalidSize,
    InvalidDamage,
    InvalidBufferAge,
    RedrawHintAlreadyDeclared,
    InvalidTimestamp,
    WrongTimestampSession,
    TimestampSessionExhausted,
    /// `swap_with_timestamps` before a successful `enable_frame_timestamps`.
    FrameTimestampsDisabled,
    DeviceUnsupported { requires: &'static str },
    NoConfiguration,
    ContextAlreadyCurrent,
    SurfaceMismatch,
    WindowSurfaceRequired,
    CurrentSurfaceChanged,
    MalformedSwapIntervalBounds { minimum: i32, maximum: i32 },
    SwapIntervalOutOfRange { interval: u32, bounds: EglSwapIntervalBounds },
    ContextPoisoned,
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for EglError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidSize => f.write_str("Pass a pbuffer width and height greater than zero"),
            Self::InvalidDamage => f.write_str("Pass damage rectangles that lie inside the surface and have positive width and height"),
            Self::InvalidBufferAge => f.write_str("EGL reported a negative buffer age; redraw the whole surface this frame"),
            Self::RedrawHintAlreadyDeclared => f.write_str("This frame already declared its redraw region; declare it once per frame, before drawing"),
            Self::InvalidTimestamp => f.write_str("Pass a presentation time that fits in i64 nanoseconds"),
            Self::WrongTimestampSession => f.write_str("This frame ticket came from another surface or an older timestamp session; read it from the surface that issued it"),
            Self::TimestampSessionExhausted => f.write_str("The process used up its frame timestamp session IDs; restart the process"),
            Self::FrameTimestampsDisabled => f.write_str("Call enable_frame_timestamps on this surface first and use swap_with_timestamps only when it returned true"),
            Self::DeviceUnsupported { requires } => write!(f, "This device's EGL lacks {requires}; every Android 15 device is expected to have it, so report this device as unsupported"),
            Self::NoConfiguration => f.write_str("EGL found no config for the requested surface kind; use the default RGBA8888 window or pbuffer config"),
            Self::ContextAlreadyCurrent => f.write_str("Another EGL context is current on this thread; release it before making this context current"),
            Self::SurfaceMismatch => f.write_str("Use a surface of the right kind (window or pbuffer) created from this context's display and config"),
            Self::WindowSurfaceRequired => f.write_str("Swap intervals apply only to window surfaces; make a window surface current first"),
            Self::CurrentSurfaceChanged => f.write_str("Something else changed the current EGL draw surface; make this surface current again before the call"),
            Self::MalformedSwapIntervalBounds { minimum, maximum } => write!(f, "EGL reported swap interval bounds {minimum}..={maximum}, which are not valid; use an interval of 1"),
            Self::SwapIntervalOutOfRange { interval, bounds } => write!(f, "Swap interval {interval} is outside this surface's supported range {bounds:?}; pick a value inside it"),
            Self::ContextPoisoned => f.write_str("A previous EGL call on this context failed in a way that left it unusable; drop it and create a new context"),
            Self::Native { operation, code } => write!(f, "{operation} failed with EGL error 0x{code:04x}; check that the display, context and surface are still valid"),
        }
    }
}
impl std::error::Error for EglError {}
fn error(operation: &'static str) -> EglError {
    EglError::Native {
        operation,
        code: unsafe { eglGetError() },
    }
}
fn check(operation: &'static str, ok: EglBoolean) -> Result<(), EglError> {
    if ok != 0 {
        Ok(())
    } else {
        Err(error(operation))
    }
}
fn handle(operation: &'static str, ptr: Handle) -> Result<Handle, EglError> {
    if ptr.is_null() {
        Err(error(operation))
    } else {
        Ok(ptr)
    }
}

fn has_extension(display: Handle, name: &[u8]) -> bool {
    let value = unsafe { eglQueryString(display, EXTENSIONS) };
    if value.is_null() {
        return false;
    }
    // SAFETY: EGL owns the live extension string; only compare it here.
    unsafe { CStr::from_ptr(value) }
        .to_bytes()
        .split(|b| b.is_ascii_whitespace())
        .any(|item| item == name)
}

// Cache a successfully resolved entry point only. A null query or
// unresolved function can be retried on a later call exactly as before.
fn presentation_time_cached<T: Copy, E>(
    cache: &OnceCell<T>,
    resolve: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    if let Some(&value) = cache.get() {
        return Ok(value);
    }
    let value = resolve()?;
    let _ = cache.set(value);
    Ok(value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EglSurfaceKind {
    Pbuffer,
    Window,
}

/// An initialized default display. EGL shares this handle across the process;
/// dropping this token does not invalidate another renderer's resources.
pub struct EglDisplay {
    raw: Handle,
    version: (i32, i32),
    swap_damage: OnceCell<Option<SwapDamageFn>>,
    buffer_age: OnceCell<bool>,
    partial_update: OnceCell<Option<SwapDamageFn>>,
    presentation_time: OnceCell<PresentationTime>,
    compositor_timing_api: OnceCell<Option<egl_compositor_timing::CompositorTimingApi>>,
    _thread: PhantomData<Rc<()>>,
}
impl EglDisplay {
    pub fn initialize_default() -> Result<Self, EglError> {
        let raw = handle("eglGetDisplay", unsafe { eglGetDisplay(ptr::null_mut()) })?;
        let (mut major, mut minor) = (0, 0);
        check("eglInitialize", unsafe {
            eglInitialize(raw, &mut major, &mut minor)
        })?;
        Ok(Self {
            raw,
            version: (major, minor),
            swap_damage: OnceCell::new(),
            buffer_age: OnceCell::new(),
            partial_update: OnceCell::new(),
            presentation_time: OnceCell::new(),
            compositor_timing_api: OnceCell::new(),
            _thread: PhantomData,
        })
    }
    pub fn version(&self) -> (i32, i32) {
        self.version
    }
    fn damage_api(&self) -> Option<SwapDamageFn> {
        *self.swap_damage.get_or_init(|| {
            for (extension, entry) in [
                (
                    &b"EGL_KHR_swap_buffers_with_damage"[..],
                    c"eglSwapBuffersWithDamageKHR",
                ),
                (
                    &b"EGL_EXT_swap_buffers_with_damage"[..],
                    c"eglSwapBuffersWithDamageEXT",
                ),
            ] {
                if has_extension(self.raw, extension) {
                    if let Some(p) = unsafe { eglGetProcAddress(entry.as_ptr()) } {
                        // SAFETY: both extension typedefs use the same fixed ABI.
                        return Some(unsafe { core::mem::transmute::<EglProc, SwapDamageFn>(p) });
                    }
                }
            }
            None
        })
    }

    fn partial_update_api(&self) -> Option<SwapDamageFn> {
        *self.partial_update.get_or_init(|| {
            if !has_extension(self.raw, b"EGL_KHR_partial_update") {
                return None;
            }
            let p = unsafe { eglGetProcAddress(c"eglSetDamageRegionKHR".as_ptr()) }?;
            // SAFETY: public EGL damage-region function uses this exact ABI.
            Some(unsafe { core::mem::transmute::<EglProc, SwapDamageFn>(p) })
        })
    }

    fn presentation_time_api(&self) -> Result<PresentationTime, EglError> {
        presentation_time_cached(&self.presentation_time, || {
            let missing = EglError::DeviceUnsupported { requires: "EGL_ANDROID_presentation_time" };
            if !has_extension(self.raw, b"EGL_ANDROID_presentation_time") {
                return Err(missing);
            }
            let func = unsafe { eglGetProcAddress(c"eglPresentationTimeANDROID".as_ptr()) }
                .ok_or(missing)?;
            // SAFETY: fixed Khronos extension signature on this initialized
            // display; the entry point is retained for this display token.
            Ok(unsafe { core::mem::transmute::<EglProc, PresentationTime>(func) })
        })
    }

    /// Explicitly terminate the process display, invalidating ALL its EGL resources.
    /// # Safety
    /// No other display tokens, contexts, surfaces, threads or external
    /// renderers may be using this display, including Android framework ones.
    pub unsafe fn terminate_exclusive(self) -> Result<(), EglError> {
        check("eglTerminate", unsafe { eglTerminate(self.raw) })
    }
    /// Select an ES2 configuration with at least eight bits per RGBA channel.
    pub fn rgba8_config(&self, kind: EglSurfaceKind) -> Result<EglConfig<'_>, EglError> {
        self.choose_rgba_config(kind, false)
    }

    /// Select a video-encoder compatible ES2 window configuration.
    pub fn recordable_window_config(&self) -> Result<EglConfig<'_>, EglError> {
        if !has_extension(self.raw, b"EGL_ANDROID_recordable") {
            return Err(EglError::DeviceUnsupported { requires: "EGL_ANDROID_recordable" });
        }
        self.choose_rgba_config(EglSurfaceKind::Window, true)
    }

    fn choose_rgba_config(
        &self,
        kind: EglSurfaceKind,
        recordable: bool,
    ) -> Result<EglConfig<'_>, EglError> {
        let bit = match kind {
            EglSurfaceKind::Pbuffer => PBUFFER_BIT,
            EglSurfaceKind::Window => WINDOW_BIT,
        };
        let attrs = [
            SURFACE_TYPE,
            bit,
            RENDERABLE_TYPE,
            ES2_BIT,
            RED_SIZE,
            8,
            GREEN_SIZE,
            8,
            BLUE_SIZE,
            8,
            ALPHA_SIZE,
            if recordable { 0 } else { 8 },
            if recordable { RECORDABLE_ANDROID } else { NONE },
            1,
            NONE,
        ];
        let mut raw = ptr::null_mut();
        let mut count = 0;
        check("eglChooseConfig", unsafe {
            eglChooseConfig(self.raw, attrs.as_ptr(), &mut raw, 1, &mut count)
        })?;
        if count != 1 || raw.is_null() {
            return Err(EglError::NoConfiguration);
        }
        Ok(EglConfig {
            display: self,
            raw,
            kind,
        })
    }
}

pub struct EglConfig<'d> {
    display: &'d EglDisplay,
    raw: Handle,
    kind: EglSurfaceKind,
}
impl<'d> EglConfig<'d> {
    /// Window producer pixel format compatible with this config.
    pub fn native_visual_id(&self) -> Result<i32, EglError> {
        let mut value = 0;
        check("eglGetConfigAttrib", unsafe {
            eglGetConfigAttrib(self.display.raw, self.raw, NATIVE_VISUAL_ID, &mut value)
        })?;
        Ok(value)
    }
    pub fn context(&self) -> Result<EglContext<'d>, EglError> {
        // Binding changes thread-local EGL client API. Do not replace another
        // live context; restore previous API regardless of create outcome.
        if !unsafe { eglGetCurrentContext() }.is_null() {
            return Err(EglError::ContextAlreadyCurrent);
        }
        let previous = unsafe { eglQueryAPI() };
        check("eglBindAPI", unsafe { eglBindAPI(ES_API) })?;
        // eglGetCurrentContext is scoped to the currently bound client API.
        // Repeat after binding ES before making any context changes.
        if !unsafe { eglGetCurrentContext() }.is_null() {
            check("eglBindAPI restore", unsafe { eglBindAPI(previous) })?;
            return Err(EglError::ContextAlreadyCurrent);
        }
        let attrs = [CLIENT_VERSION, 2, NONE];
        let result = handle("eglCreateContext", unsafe {
            eglCreateContext(self.display.raw, self.raw, ptr::null_mut(), attrs.as_ptr())
        });
        let restore = check("eglBindAPI restore", unsafe { eglBindAPI(previous) });
        let raw = result?;
        if let Err(e) = restore {
            unsafe {
                eglDestroyContext(self.display.raw, raw);
            }
            return Err(e);
        }
        Ok(EglContext {
            display: self.display,
            config: self.raw,
            raw,
            poisoned: false,
            hardware_texture: None,
            sync_wait_api: OnceCell::new(),
            image_import_api: OnceCell::new(),
        })
    }
    pub fn pbuffer(&self, width: i32, height: i32) -> Result<EglSurface<'d, 'static>, EglError> {
        if self.kind != EglSurfaceKind::Pbuffer {
            return Err(EglError::SurfaceMismatch);
        }
        if width <= 0 || height <= 0 {
            return Err(EglError::InvalidSize);
        }
        let attrs = [WIDTH, width, HEIGHT, height, NONE];
        let raw = handle("eglCreatePbufferSurface", unsafe {
            eglCreatePbufferSurface(self.display.raw, self.raw, attrs.as_ptr())
        })?;
        Ok(EglSurface {
            display: self.display,
            config: self.raw,
            raw,
            kind: EglSurfaceKind::Pbuffer,
            damage_baseline: None,
            redraw: RedrawHistory::default(),
            redraw_hint_attempted: false,
            timestamps: None,
            swap_interval_bounds: OnceCell::new(),
            _window: PhantomData,
        })
    }
    /// The mutable borrow prevents simultaneous CPU lock or geometry changes
    /// via this NativeWindow until EGL destroys its surface.
    pub fn window<'w>(&self, window: &'w mut NativeWindow) -> Result<EglSurface<'d, 'w>, EglError> {
        if self.kind != EglSurfaceKind::Window {
            return Err(EglError::SurfaceMismatch);
        }
        let raw = handle("eglCreateWindowSurface", unsafe {
            eglCreateWindowSurface(
                self.display.raw,
                self.raw,
                window.as_raw().as_ptr(),
                [NONE].as_ptr(),
            )
        })?;
        Ok(EglSurface {
            display: self.display,
            config: self.raw,
            raw,
            kind: EglSurfaceKind::Window,
            damage_baseline: None,
            redraw: RedrawHistory::default(),
            redraw_hint_attempted: false,
            timestamps: None,
            swap_interval_bounds: OnceCell::new(),
            _window: PhantomData,
        })
    }
}

pub struct EglSurface<'d, 'w> {
    display: &'d EglDisplay,
    config: Handle,
    raw: Handle,
    kind: EglSurfaceKind,
    damage_baseline: Option<(i32, i32)>,
    redraw: RedrawHistory,
    redraw_hint_attempted: bool,
    timestamps: Option<egl_frame_timestamps::TimestampState>,
    swap_interval_bounds: OnceCell<EglSwapIntervalBounds>,
    _window: PhantomData<&'w mut NativeWindow>,
}
impl EglSurface<'_, '_> {
    pub fn size(&self) -> Result<(i32, i32), EglError> {
        let (mut w, mut h) = (0, 0);
        check("eglQuerySurface width", unsafe {
            eglQuerySurface(self.display.raw, self.raw, WIDTH, &mut w)
        })?;
        check("eglQuerySurface height", unsafe {
            eglQuerySurface(self.display.raw, self.raw, HEIGHT, &mut h)
        })?;
        Ok((w, h))
    }
}
impl Drop for EglSurface<'_, '_> {
    fn drop(&mut self) {
        unsafe {
            eglDestroySurface(self.display.raw, self.raw);
        }
    }
}

pub struct EglContext<'d> {
    display: &'d EglDisplay,
    config: Handle,
    raw: Handle,
    poisoned: bool,
    hardware_texture: Option<super::egl_image::TextureOwner>,
    sync_wait_api: OnceCell<super::egl_image::WaitFenceApi>,
    image_import_api: OnceCell<super::egl_image::ImageImportApi>,
}
impl<'d> EglContext<'d> {
    /// Bind an owned context and surface for native GL rendering on this
    /// thread. No existing current context is silently replaced.
    pub fn bind<'a, 'w>(
        &'a mut self,
        surface: &'a mut EglSurface<'d, 'w>,
    ) -> Result<CurrentEgl<'a, 'd, 'w>, EglError> {
        if self.poisoned {
            return Err(EglError::ContextPoisoned);
        }
        if self.display.raw != surface.display.raw || self.config != surface.config {
            return Err(EglError::SurfaceMismatch);
        }
        if !unsafe { eglGetCurrentContext() }.is_null() {
            return Err(EglError::ContextAlreadyCurrent);
        }
        let previous = unsafe { eglQueryAPI() };
        check("eglBindAPI", unsafe { eglBindAPI(ES_API) })?;
        if !unsafe { eglGetCurrentContext() }.is_null() {
            if let Err(e) = check("eglBindAPI restore", unsafe { eglBindAPI(previous) }) {
                self.poisoned = true;
                return Err(e);
            }
            return Err(EglError::ContextAlreadyCurrent);
        }
        if let Err(e) = check("eglMakeCurrent", unsafe {
            eglMakeCurrent(self.display.raw, surface.raw, surface.raw, self.raw)
        }) {
            if unsafe { eglBindAPI(previous) } == 0 {
                self.poisoned = true;
            }
            return Err(e);
        }
        Ok(CurrentEgl {
            context: self,
            surface,
            previous,
            bound: true,
        })
    }
}
impl Drop for EglContext<'_> {
    fn drop(&mut self) {
        drop(self.hardware_texture.take());
        unsafe {
            eglDestroyContext(self.display.raw, self.raw);
        }
    }
}

/// Which API submitted the current frame, not evidence of actual compositor savings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EglSwapDamage {
    Full,
    DamageHint,
}

pub struct CurrentEgl<'a, 'd, 'w> {
    context: &'a mut EglContext<'d>,
    surface: &'a mut EglSurface<'d, 'w>,
    previous: u32,
    bound: bool,
}
impl CurrentEgl<'_, '_, '_> {
    pub(super) fn image_import_api_cache(&self) -> &OnceCell<super::egl_image::ImageImportApi> {
        &self.context.image_import_api
    }

    pub(super) fn sync_wait_api_cache(&self) -> &OnceCell<super::egl_image::WaitFenceApi> {
        &self.context.sync_wait_api
    }

    pub(super) fn hardware_texture_slot(&mut self) -> &mut Option<super::egl_image::TextureOwner> {
        &mut self.context.hardware_texture
    }

    /// Query the selected window config's swap interval limits. No window
    /// policy changes. A pbuffer is not eligible for a window swap interval.
    pub fn window_swap_interval_bounds(&self) -> Result<EglSwapIntervalBounds, EglError> {
        if self.surface.kind != EglSurfaceKind::Window {
            return Err(EglError::WindowSurfaceRequired);
        }
        if let Some(bounds) = self.surface.swap_interval_bounds.get() {
            return Ok(*bounds);
        }
        let display = self.surface.display.raw;
        let config = self.surface.config;
        let (mut minimum, mut maximum) = (0, 0);
        // SAFETY: the bound surface borrows its display and still owns this config.
        check("eglGetConfigAttrib min swap interval", unsafe {
            eglGetConfigAttrib(display, config, MIN_SWAP_INTERVAL, &mut minimum)
        })?;
        check("eglGetConfigAttrib max swap interval", unsafe {
            eglGetConfigAttrib(display, config, MAX_SWAP_INTERVAL, &mut maximum)
        })?;
        let bounds = EglSwapIntervalBounds::from_config(minimum, maximum)
            .ok_or(EglError::MalformedSwapIntervalBounds { minimum, maximum })?;
        let _ = self.surface.swap_interval_bounds.set(bounds);
        Ok(bounds)
    }

    /// Submit a supported interval for this current, app-owned draw window.
    /// Out-of-range values are rejected instead of letting EGL silently clamp
    /// them. A successful request does not measure compositor or display timing.
    pub fn request_window_swap_interval(&mut self, interval: u32) -> Result<(), EglError> {
        let bounds = self.window_swap_interval_bounds()?;
        let native = bounds.exact_value(interval)
            .ok_or(EglError::SwapIntervalOutOfRange { interval, bounds })?;
        // SAFETY: only thread-local EGL handles are inspected here. Reject
        // bindings changed by the caller through external EGL interop.
        let exact_draw_binding = unsafe {
            eglGetCurrentDisplay() == self.context.display.raw
                && eglGetCurrentContext() == self.context.raw
                && eglGetCurrentSurface(DRAW) == self.surface.raw
        };
        if !exact_draw_binding {
            return Err(EglError::CurrentSurfaceChanged);
        }
        // SAFETY: this is the exact current draw surface on the calling thread.
        check("eglSwapInterval", unsafe {
            eglSwapInterval(self.context.display.raw, native)
        })
    }

    pub fn swap(&mut self) -> Result<(), EglError> {
        self.invalidate_redraw_history();
        self.swap_native()
    }

    fn swap_native(&mut self) -> Result<(), EglError> {
        check("eglSwapBuffers", unsafe {
            eglSwapBuffers(self.context.display.raw, self.surface.raw)
        })?;
        self.surface.redraw_hint_attempted = false;
        Ok(())
    }
    /// Forget EGL repair history if the app sees a window/ownership change
    /// that is not observed as a size change, or takes over the native surface.
    pub fn invalidate_redraw_history(&mut self) {
        self.surface.damage_baseline = None;
        self.surface.redraw.reset();
    }

    /// Query the age of the current window back buffer before rendering.
    /// None means neither buffer-age extension is advertised; zero means
    /// the driver's current buffer content is undefined.
    pub fn back_buffer_age(&self) -> Result<Option<u32>, EglError> {
        if self.surface.kind != EglSurfaceKind::Window {
            return Err(EglError::SurfaceMismatch);
        }
        let display = self.context.display;
        if !*display.buffer_age.get_or_init(|| {
            has_extension(display.raw, b"EGL_EXT_buffer_age")
                || has_extension(display.raw, b"EGL_KHR_partial_update")
        }) {
            return Ok(None);
        }
        let mut age = 0;
        check("eglQuerySurface buffer age", unsafe {
            eglQuerySurface(display.raw, self.surface.raw, BUFFER_AGE, &mut age)
        })?;
        u32::try_from(age)
            .map(Some)
            .map_err(|_| EglError::InvalidBufferAge)
    }

    /// Plan back-buffer repairs before drawing. Current damage is in
    /// top-left pixels relative to the last submitted frame, not merely
    /// the current allocation's old content. Unknown storage or a history
    /// gap yields Full. Pass the original changed region, not the repair
    /// plan, to swap_with_damage once the whole image is valid.
    pub fn plan_redraw(&self, damage: &[PixelRect]) -> Result<EglRedrawPlan, EglError> {
        if self.surface.kind != EglSurfaceKind::Window {
            return Err(EglError::SurfaceMismatch);
        }
        let size = self.surface.size()?;
        to_egl_rectangles(size, damage).ok_or(EglError::InvalidDamage)?;
        Ok(self
            .surface
            .redraw
            .plan(size, self.back_buffer_age()?, damage))
    }

    /// Plan and optionally declare the exact repaint region to the KHR
    /// partial-update driver before drawing to this window. On success with
    /// `driver_hint_applied`, all rendering until the swap must stay inside
    /// the returned region. Base the eventual swap damage on content changes
    /// since the previous frame, not the region required to repair this buffer.
    ///
    /// Call before drawing any pixels for this frame, including clears.
    /// Do not call external eglSetDamageRegionKHR for this Rust-owned surface.
    /// If EGL rejects a hint, don't draw for that frame as if it succeeded.
    pub fn begin_partial_redraw(
        &mut self,
        damage: &[PixelRect],
    ) -> Result<EglPartialRedraw, EglError> {
        if self.surface.redraw_hint_attempted {
            return Err(EglError::RedrawHintAlreadyDeclared);
        }
        let plan = self.plan_redraw(damage)?;
        let mut result = EglPartialRedraw {
            plan,
            driver_hint_applied: false,
        };
        let EglRedrawPlan::Partial(region) = result.plan else {
            return Ok(result);
        };
        let display = self.context.display;
        let Some(apply) = display.partial_update_api() else {
            return Ok(result);
        };
        let mut behavior = 0;
        check("eglQuerySurface swap behavior", unsafe {
            eglQuerySurface(display.raw, self.surface.raw, SWAP_BEHAVIOR, &mut behavior)
        })?;
        if behavior != BUFFER_DESTROYED {
            return Ok(result);
        }
        let size = self.surface.size()?;
        let mut rects = [[0_i32; 4]; super::egl_damage::MAX_RECTS];
        let mut count = 0;
        for rect in region.rectangles() {
            rects[count] =
                super::egl_damage::to_egl_rectangle(size, rect).ok_or(EglError::InvalidDamage)?;
            count += 1;
        }
        self.surface.redraw_hint_attempted = true;
        // SAFETY: initialized 4*n ints, matching window bound on this thread,
        // EGL_BUFFER_AGE queried above, and app called before any rendering.
        check("eglSetDamageRegionKHR", unsafe {
            apply(
                display.raw,
                self.surface.raw,
                rects.as_mut_ptr().cast(),
                count as i32,
            )
        })?;
        result.driver_hint_applied = true;
        Ok(result)
    }

    /// Submit fully initialized window pixels with an optional compositor
    /// damage hint. The rectangles use top-left surface coordinates. An empty
    /// list, initial frame, observed resize or missing extension uses
    /// ordinary full swap. No retry is issued after a native swap failure.
    /// This is not partial rendering or a buffer-age guarantee.
    pub fn swap_with_damage(&mut self, damage: &[PixelRect]) -> Result<EglSwapDamage, EglError> {
        if self.surface.kind != EglSurfaceKind::Window {
            return Err(EglError::SurfaceMismatch);
        }
        let size = self.surface.size()?;
        let mut native = to_egl_rectangles(size, damage).ok_or(EglError::InvalidDamage)?;
        let call = self
            .context
            .display
            .damage_api()
            .filter(|_| !damage.is_empty() && self.surface.damage_baseline == Some(size));
        let known_baseline = self.surface.damage_baseline == Some(size);
        self.surface.damage_baseline = None;
        let result = if let Some(call) = call {
            check("eglSwapBuffersWithDamage", unsafe {
                call(
                    self.context.display.raw,
                    self.surface.raw,
                    native.as_mut_ptr().cast(),
                    damage.len() as i32,
                )
            })
            .map(|_| EglSwapDamage::DamageHint)
        } else {
            self.swap_native().map(|_| EglSwapDamage::Full)
        };
        if result.is_ok() {
            self.surface.redraw_hint_attempted = false;
            self.surface.damage_baseline = Some(size);
            self.surface.redraw.record(
                size,
                (known_baseline && !damage.is_empty()).then_some(damage),
            );
        } else {
            self.surface.redraw.reset();
        }
        result
    }

    /// Tag and submit a window frame to EGL with an encoder media
    /// timestamp. On a display surface use CLOCK_MONOTONIC instead; this
    /// does not guarantee physical presentation at that time.
    pub fn swap_at_presentation_time(&mut self, time: std::time::Duration) -> Result<(), EglError> {
        if self.surface.kind != EglSurfaceKind::Window {
            return Err(EglError::SurfaceMismatch);
        }
        let nanos = i64::try_from(time.as_nanos()).map_err(|_| EglError::InvalidTimestamp)?;
        let display = self.context.display.raw;
        let set = self.context.display.presentation_time_api()?;
        // SAFETY: resolved fixed extension signature, live owned window surface.
        check("eglPresentationTimeANDROID", unsafe {
            set(display, self.surface.raw, nanos)
        })?;
        self.swap()
    }

    /// Borrow the native display, context and surface handles for the current
    /// renderer. Caller must not destroy or rebind them through external GL.
    pub fn raw_handles(&self) -> (Handle, Handle, Handle) {
        (self.context.display.raw, self.context.raw, self.surface.raw)
    }
    pub fn unbind(mut self) -> Result<(), EglError> {
        self.release()
    }
    fn release(&mut self) -> Result<(), EglError> {
        if !self.bound {
            return Ok(());
        }
        self.bound = false;
        drop(self.context.hardware_texture.take());
        let release = check("eglMakeCurrent release", unsafe {
            eglMakeCurrent(
                self.context.display.raw,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        });
        let restore = check("eglBindAPI restore", unsafe { eglBindAPI(self.previous) });
        if release.is_err() || restore.is_err() {
            self.context.poisoned = true;
        }
        release.and(restore)
    }
}
impl Drop for CurrentEgl<'_, '_, '_> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}


#[path = "egl_frame_timestamps.rs"]
mod egl_frame_timestamps;
pub use egl_frame_timestamps::{EglFrameTicket, EglFrameTimeReport, EglFrameTimes};


#[path = "egl_compositor_timing.rs"]
mod egl_compositor_timing;
pub use egl_compositor_timing::EglCompositorTiming;

#[cfg(test)]
#[test]
fn presentation_time_lookup_retries_failures_but_reuses_a_live_display_entry() {
    use core::cell::Cell;
    let cache = OnceCell::new();
    let queries = Cell::new(0);
    let resolutions = Cell::new(0);
    let attempt = |advertised: bool, resolved: Option<u32>| {
        presentation_time_cached(&cache, || {
            queries.set(queries.get()+1);
            if !advertised {
                return Err("query/extension");
            }
            resolutions.set(resolutions.get()+1);
            resolved.ok_or("entry")
        })
    };
    assert_eq!(attempt(false, None::<u32>), Err("query/extension"));
    assert_eq!(attempt(true, None), Err("entry"));
    assert_eq!((queries.get(),resolutions.get()), (2,1));
    for _ in 0..1_000 {
        assert_eq!(attempt(true, Some(42)), Ok(42));
    }
    assert_eq!((queries.get(),resolutions.get()), (3,2));
    // A separate initialized display token cannot borrow the first cache.
    let fresh = OnceCell::new();
    assert_eq!(presentation_time_cached(&fresh, || Ok::<_,()>(73)), Ok(73));
    assert_eq!(presentation_time_cached(&cache, || Err::<u32,_>("unused")), Ok(42));
}
