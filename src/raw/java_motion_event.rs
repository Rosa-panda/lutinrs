//! App-supplied MotionEvent copy through the public Android NDK JNI boundary.
use super::super::{Env, Error, RawEnv};
use crate::native::AppMotionSnapshot;
use core::{ffi::c_void, ptr::NonNull};
use std::sync::OnceLock;

type Copy = unsafe extern "C" fn(*mut RawEnv, *mut c_void) -> *const c_void;
type Release = unsafe extern "C" fn(*const c_void);
fn api() -> Option<(Copy, Release)> {
    static API: OnceLock<Option<(Copy, Release)>> = OnceLock::new();
    *API.get_or_init(|| {
        let copy = crate::native::lookup_native_symbol(c"libandroid.so", c"AMotionEvent_fromJava")?;
        let release =
            crate::native::lookup_native_symbol(c"libandroid.so", c"AInputEvent_release")?;
        // SAFETY: fixed public API31 declarations; successful lookups
        // retain the library for the process lifetime.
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
        let (copy, release) =
            api().ok_or(Error::MissingFunction("NDK MotionEvent copy/release"))?;
        self.ready_table()?;
        let class = self.find_class(c"android/view/MotionEvent")?;
        if !unsafe { class.is_instance(event)? } {
            return Err(Error::UnexpectedJavaType("MotionEvent"));
        }
        // SAFETY: JNI frame/type/lifetime and event is still held by caller.
        let raw = unsafe { copy(self.ptr.as_ptr(), event.as_ptr()) };
        let owned = NonNull::new(raw.cast_mut())
            .map(|raw| unsafe { AppMotionSnapshot::from_copy(raw, release) });
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        owned.ok_or(Error::NullResult("AMotionEvent_fromJava"))
    }
}
