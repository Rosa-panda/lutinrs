//! Retained Android application window, supplied by its own lifecycle callback.
//! Reference: https://developer.android.com/ndk/reference/group/a-native-window
use crate::{Extent2d, GpuError};
use std::{cell::Cell, ffi::c_void, ptr::NonNull, rc::Rc};

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_acquire(window: *mut c_void);
    fn ANativeWindow_release(window: *mut c_void);
    fn ANativeWindow_getWidth(window: *mut c_void) -> i32;
    fn ANativeWindow_getHeight(window: *mut c_void) -> i32;
}

struct Inner {
    native: NonNull<c_void>,
    available: Cell<bool>,
    claimed: Cell<bool>,
}
impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: balances this object's sole acquire.
        unsafe { ANativeWindow_release(self.native.as_ptr()) };
    }
}

/// Owns a retained reference to the app's current native window, on its
/// lifecycle/render owner thread. It does not create or discover windows.
pub struct AndroidWindow(Rc<Inner>);
impl AndroidWindow {
    /// Acquire a window provided by the app lifecycle (e.g. onNativeWindowCreated).
    ///
    /// # Safety
    /// The pointer must designate the caller's live ANativeWindow, externally
    /// valid during this call, not already managed by another graphics producer.
    /// Only one such lease may be constructed for it. Before the corresponding
    /// destruction callback returns, stop drawing, invalidate, and drop the
    /// presentation frame/session/device; retain does not keep a consumer alive.
    pub unsafe fn retain_app_window(window: NonNull<c_void>) -> Self {
        // SAFETY: validity and exclusive producer contract required by caller.
        unsafe { ANativeWindow_acquire(window.as_ptr()) };
        Self(Rc::new(Inner { native: window, available: Cell::new(true), claimed: Cell::new(false) }))
    }
    pub fn invalidate(&self) { self.0.available.set(false); }
    pub fn client_extent(&self) -> Result<Option<Extent2d>, GpuError> { extent(&self.0) }
    pub(crate) fn claim_surface(&self) -> Result<AndroidSurfaceLease, GpuError> {
        if !self.0.available.get() || self.0.claimed.replace(true) {
            return Err(GpuError::InvalidDescriptor("Android app window unavailable or already claimed"));
        }
        Ok(AndroidSurfaceLease(Rc::clone(&self.0)))
    }
}
fn extent(inner: &Inner) -> Result<Option<Extent2d>, GpuError> {
    if !inner.available.get() { return Ok(None); }
    // SAFETY: own retained reference, queries only.
    let (width, height) = unsafe { (ANativeWindow_getWidth(inner.native.as_ptr()), ANativeWindow_getHeight(inner.native.as_ptr())) };
    if width <= 0 || height <= 0 { return Ok(None); }
    Extent2d::new(width as u32, height as u32).map(Some)
}
pub(crate) struct AndroidSurfaceLease(Rc<Inner>);
impl AndroidSurfaceLease {
    pub(crate) fn window(&self) -> *mut c_void { self.0.native.as_ptr() }
    pub(crate) fn extent(&self) -> Result<Option<Extent2d>, GpuError> { extent(&self.0) }
}
impl Drop for AndroidSurfaceLease {
    fn drop(&mut self) { self.0.claimed.set(false); }
}
