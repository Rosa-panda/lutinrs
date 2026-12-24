//! App-supplied input event copy through the public Android NDK JNI boundary.
use super::super::{Env, Error, LocalInstance, RawEnv};
use crate::native::{AppKeySnapshot, AppMotionSnapshot, MotionEvent, OwnedInputCopy};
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

impl<'thread> Env<'thread> {
    /// Make a Java-owned copy of this app's native motion event (API 35+).
    /// The result belongs to this JNI frame and does not borrow the
    /// native event. This does not dispatch, acknowledge, or capture input.
    /// On older Android, the missing public symbol is reported as an error.
    /// Android itself can abort if it cannot construct the Java MotionEvent
    /// (for example, on allocation failure). This is not a fallible allocator.
    pub fn copy_native_motion_to_java(
        &self,
        event: &MotionEvent<'_>,
    ) -> Result<LocalInstance<'_, 'thread>, Error> {
        // Android 15 NDK android/input.h and frameworks/base/native/android/input.cpp.
        type ToJava = unsafe extern "C" fn(*mut RawEnv, *const c_void) -> *mut c_void;
        static API: OnceLock<Option<ToJava>> = OnceLock::new();
        let table = self.ready_table()?;
        // SAFETY: this is the fixed JNI DeleteLocalRef slot, valid during exceptions.
        let delete = unsafe { core::ptr::addr_of!((*table).delete_local_ref).read() }
            .ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let to_java = API.get_or_init(|| {
            let function = crate::native::lookup_native_symbol(c"libandroid.so", c"AInputEvent_toJava")?;
            // SAFETY: the symbol has the public C ABI above; lookup retains the library.
            Some(unsafe { core::mem::transmute::<*mut c_void, ToJava>(function.as_ptr()) })
        }).ok_or(Error::MissingFunction("AInputEvent_toJava"))?;
        // SAFETY: MotionEvent proves a live, correctly typed app event. NDK
        // returns a new JNI local reference and does not take the native event.
        let result = unsafe { to_java(self.ptr.as_ptr(), event.raw_for_java()) };
        self.owned_ref(result, delete, "AInputEvent_toJava").map(LocalInstance)
    }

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
        owner.event().key_snapshot().ok_or(Error::UnexpectedJavaType("native KeyEvent copy"))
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
