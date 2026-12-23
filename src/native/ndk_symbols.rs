//! Internal all-or-nothing lookup for one public Android NDK function table.
use core::{
    ffi::{c_char, c_void, CStr},
    ptr::NonNull,
};

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}

pub(crate) fn resolve_ndk_table<T>(
    library: &CStr,
    table: impl FnOnce(&dyn Fn(&CStr) -> Option<NonNull<c_void>>) -> Option<T>,
) -> Option<T> {
    const NOW: i32 = if cfg!(target_pointer_width = "64") {
        2
    } else {
        0
    };
    // SAFETY: the fixed library path is a live CString for this call.
    let handle = NonNull::new(unsafe { dlopen(library.as_ptr(), NOW) })?;
    struct Library(NonNull<c_void>);
    impl Drop for Library {
        fn drop(&mut self) {
            // SAFETY: the local guard exclusively owns this dlopen reference.
            unsafe { dlclose(self.0.as_ptr()) };
        }
    }
    let guard = Library(handle);
    let lookup = |name: &CStr| {
        // SAFETY: lookup occurs strictly while the library guard is alive.
        NonNull::new(unsafe { dlsym(handle.as_ptr(), name.as_ptr()) })
    };
    let value = table(&lookup)?;
    // All symbols were reserved together. Keep exactly one module lifetime
    // reference, so the cached function table remains usable for the process.
    core::mem::forget(guard);
    Some(value)
}
