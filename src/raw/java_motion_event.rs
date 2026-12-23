//! App-supplied input event copy through the public Android NDK JNI boundary.
use super::super::{Env, Error, RawEnv};
use crate::native::{AppKeySnapshot, AppMotionSnapshot, OwnedInputCopy};
use core::{ffi::{c_void, CStr}, ptr::NonNull};
use std::sync::OnceLock;

type Copy = unsafe extern "C" fn(*mut RawEnv, *mut c_void) -> *const c_void;
type Release = unsafe extern "C" fn(*const c_void);

fn api(symbol: &'static CStr, cache: &OnceLock<Option<(Copy, Release)>>) -> Option<(Copy, Release)> {
    *cache.get_or_init(|| {
        let copy = crate::native::lookup_native_symbol(c"libandroid.so", symbol)?;
        let release =
            crate::native::lookup_native_symbol(c"libandroid.so", c"AInputEvent_release")?;
        // SAFETY: callers pass the fixed NDK Java input copy functions
        // with matching ABI. Successful lookups retain the library.
        Some(unsafe {
            (
                core::mem::transmute::<*mut c_void, Copy>(copy.as_ptr()),
                core::mem::transmute::<*mut c_void, Release>(release.as_ptr()),
            )
        })
    })
}

impl Env<'_> {
    /// Copy a MotionEvent already delivered to this app (API31+), without
    /// handing it to another window, queue, or process. The NativeActivity
    /// input queue's separate ownership and dispatch are unchanged.
    ///
    /// # Safety
    /// `event` must be an app-supplied live JNI strong reference usable in
    /// this frame. The caller must prevent concurrent mutation or recycling
    /// while Android copies the Java event.
    pub unsafe fn copy_app_motion_event(
        &self,
        event: NonNull<c_void>,
    ) -> Result<AppMotionSnapshot, Error> {
        static API: OnceLock<Option<(Copy, Release)>> = OnceLock::new();
        let (copy, release) = api(c"AMotionEvent_fromJava", &API)
            .ok_or(Error::MissingFunction("NDK MotionEvent copy/release"))?;
        // SAFETY: caller supplies a live event; internal helper checks type.
        unsafe { self.copy_app_input(event, c"android/view/MotionEvent", "MotionEvent", "AMotionEvent_fromJava", copy, release) }
            .map(AppMotionSnapshot)
    }

    /// Return an owned Rust value for a KeyEvent already supplied to this
    /// app (API31+). Does not install listeners, record events, or inject
    /// input. The temporary native copy is released before returning.
    ///
    /// # Safety
    /// `event` must be an app-supplied live JNI strong reference usable in
    /// this frame. The caller must prevent concurrent mutation or recycling.
    pub unsafe fn copy_app_key_event(
        &self,
        event: NonNull<c_void>,
    ) -> Result<AppKeySnapshot, Error> {
        static API: OnceLock<Option<(Copy, Release)>> = OnceLock::new();
        let (copy, release) = api(c"AKeyEvent_fromJava", &API)
            .ok_or(Error::MissingFunction("NDK KeyEvent copy/release"))?;
        // SAFETY: caller supplies a live event; internal helper checks type.
        let owner = unsafe {
            self.copy_app_input(event, c"android/view/KeyEvent", "KeyEvent", "AKeyEvent_fromJava", copy, release)
        }?;
        let borrowed = owner.event();
        let key = borrowed.key().ok_or(Error::UnexpectedJavaType("native KeyEvent copy"))?;
        Ok(AppKeySnapshot { source: borrowed.source(), key })
    }

    unsafe fn copy_app_input(
        &self,
        event: NonNull<c_void>,
        classname: &CStr,
        type_name: &'static str,
        native_name: &'static str,
        copy: Copy,
        release: Release,
    ) -> Result<OwnedInputCopy, Error> {
        self.ready_table()?;
        let class = self.find_class(classname)?;
        if !unsafe { class.is_instance(event)? } {
            return Err(Error::UnexpectedJavaType(type_name));
        }
        // SAFETY: JNI frame/type/lifetime and event is still held by caller.
        let raw = unsafe { copy(self.ptr.as_ptr(), event.as_ptr()) };
        let owned = NonNull::new(raw.cast_mut())
            .map(|raw| unsafe { OwnedInputCopy::from_copy(raw, release) });
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        owned.ok_or(Error::NullResult(native_name))
    }
}
