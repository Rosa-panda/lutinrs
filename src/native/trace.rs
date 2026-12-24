//! App-local sections through the public Android NDK.
use core::ffi::CStr;

#[cfg(target_os = "android")]
#[link(name = "android")]
unsafe extern "C" {
    fn ATrace_isEnabled() -> bool;
    fn ATrace_beginSection(name: *const core::ffi::c_char);
    fn ATrace_endSection();
}

#[cfg(any(target_os = "android", test))]
fn next_async_cookie(counter: &core::sync::atomic::AtomicU32) -> Option<i32> {
    use core::sync::atomic::Ordering::Relaxed;
    // Never reuse a cookie, even if a trace guard is forgotten or a recording
    // starts/stops mid-operation. Stops allocating after i32::MAX.
    let mut next = counter.load(Relaxed);
    while next <= i32::MAX as u32 {
        match counter.compare_exchange_weak(next, next + 1, Relaxed, Relaxed) {
            Ok(cookie) => return Some(cookie as i32),
            Err(actual) => next = actual,
        }
    }
    None
}

#[cfg(target_os = "android")]
mod asynchronous {
    use super::{CStr, native_trace_enabled, next_async_cookie, valid_label};
    use core::ffi::{c_char, c_void};
    use core::ptr::NonNull;
    use core::sync::atomic::AtomicU32;
    use std::sync::OnceLock;

    type Section = unsafe extern "C" fn(*const c_char, i32);
    type Counter = unsafe extern "C" fn(*const c_char, i64);

    struct Api {
        begin: Section,
        end: Section,
        set_counter: Counter,
    }
    static API: OnceLock<Option<Api>> = OnceLock::new();
    static COOKIE: AtomicU32 = AtomicU32::new(1);

    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> i32;
    }

    fn api() -> Option<&'static Api> {
        API.get_or_init(|| {
            const RTLD_NOW: i32 = 2;
            let library = NonNull::new(unsafe { dlopen(c"libandroid.so".as_ptr(), RTLD_NOW) })?;
            let lookup =
                |name: &CStr| NonNull::new(unsafe { dlsym(library.as_ptr(), name.as_ptr()) });
            let loaded = (|| {
                let begin = lookup(c"ATrace_beginAsyncSection")?;
                let end = lookup(c"ATrace_endAsyncSection")?;
                let set_counter = lookup(c"ATrace_setCounter")?;
                // Exact signatures from NDK android/trace.h. Keep the handle
                // loaded for the process lifetime once pointers are published.
                Some(Api {
                    begin: unsafe { core::mem::transmute::<*mut c_void, Section>(begin.as_ptr()) },
                    end: unsafe { core::mem::transmute::<*mut c_void, Section>(end.as_ptr()) },
                    set_counter: unsafe {
                        core::mem::transmute::<*mut c_void, Counter>(set_counter.as_ptr())
                    },
                })
            })();
            if loaded.is_none() {
                unsafe { dlclose(library.as_ptr()) };
            }
            loaded
        })
        .as_ref()
    }

    /// One in-flight app trace section. May move to another thread; ending
    /// uses the exact original label and process-local cookie on any thread.
    #[must_use = "keep the span until the asynchronous operation finishes"]
    pub struct NativeAsyncTrace {
        name: &'static CStr,
        cookie: i32,
        end: Section,
    }

    impl Drop for NativeAsyncTrace {
        fn drop(&mut self) {
            unsafe { (self.end)(self.name.as_ptr(), self.cookie) }
        }
    }

    /// Start an app trace span on API 29+, if enabled. Use fixed labels owned
    /// by your application, not names shared with unrelated trace producers.
    /// None leaves the operation untraced. Does not start recording. Dropping
    /// the guard attempts to end once, but recording may stop in the interim.
    pub fn begin_native_async_trace(name: &'static CStr) -> Option<NativeAsyncTrace> {
        if !native_trace_enabled() || !valid_label(name) {
            return None;
        }
        let api = api()?;
        let cookie = next_async_cookie(&COOKIE)?;
        unsafe { (api.begin)(name.as_ptr(), cookie) };
        Some(NativeAsyncTrace {
            name,
            cookie,
            end: api.end,
        })
    }

    /// Emit an app-local signed 64-bit counter on API 29+. True means the
    /// native function was called, not that a recorder received the sample.
    pub fn native_trace_counter(name: &'static CStr, value: i64) -> bool {
        if !native_trace_enabled() || !valid_label(name) {
            return false;
        }
        let Some(api) = api() else { return false };
        unsafe { (api.set_counter)(name.as_ptr(), value) };
        true
    }
}

#[cfg(target_os = "android")]
pub use asynchronous::{NativeAsyncTrace, begin_native_async_trace, native_trace_counter};

/// Whether Android currently enables trace events for the calling app.
/// This is a snapshot, not a guarantee that the event reaches a recorder.
#[cfg(target_os = "android")]
pub fn native_trace_enabled() -> bool {
    // SAFETY: no arguments or Rust memory crosses the ABI.
    unsafe { ATrace_isEnabled() }
}

/// Execute a synchronous operation, optionally recording its scope in Android
/// system traces. Takes a static label, performs no allocation, and does not
/// start a recording or request permissions. Use fixed labels without secrets.
///
/// The operation always runs, including when tracing is disabled or the label
/// is empty, longer than 127 bytes, or contains a reserved delimiter/control
/// byte. Nested calls are closed in order on the calling OS thread. Returning
/// a future only traces its creation, not its execution.
#[cfg(target_os = "android")]
#[inline]
pub fn with_native_trace<T>(name: &'static CStr, operation: impl FnOnce() -> T) -> T {
    scoped(
        native_trace_enabled(),
        name,
        |label| {
            // SAFETY: static, NUL-terminated label consumed during this call.
            unsafe { ATrace_beginSection(label.as_ptr()) }
        },
        || {
            // SAFETY: guard is created only after a begin on this thread and
            // never escapes the synchronous scoped function.
            unsafe { ATrace_endSection() }
        },
        operation,
    )
}

#[inline]
fn scoped<T>(
    enabled: bool,
    name: &'static CStr,
    begin: impl FnOnce(&CStr),
    end: impl FnOnce(),
    operation: impl FnOnce() -> T,
) -> T {
    struct End<F: FnOnce()>(Option<F>);
    impl<F: FnOnce()> Drop for End<F> {
        fn drop(&mut self) {
            if let Some(end) = self.0.take() {
                end();
            }
        }
    }
    let _scope = if enabled && valid_label(name) {
        begin(name);
        End(Some(end))
    } else {
        End(None)
    };
    operation()
}

fn valid_label(name: &CStr) -> bool {
    let bytes = name.to_bytes();
    !bytes.is_empty()
        && bytes.len() <= 127
        && !bytes
            .iter()
            .any(|&byte| byte == b'|' || byte.is_ascii_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn nested_trace_closes_lifo_on_unwind_and_preserves_return_value() {
        let events = RefCell::new(Vec::new());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scoped(
                true,
                c"outer",
                |_| events.borrow_mut().push(1),
                || events.borrow_mut().push(5),
                || {
                    scoped(
                        true,
                        c"inner",
                        |_| events.borrow_mut().push(2),
                        || events.borrow_mut().push(4),
                        || {
                            events.borrow_mut().push(3);
                            panic!("fixture unwind");
                        },
                    );
                },
            );
        }));
        assert!(result.is_err());
        assert_eq!(events.into_inner(), [1, 2, 3, 4, 5]);
        assert_eq!(scoped(true, c"fixture", |_| (), || (), || 42), 42);
    }

    #[test]
    fn async_trace_cookie_never_wraps_or_reuses() {
        let counter = core::sync::atomic::AtomicU32::new(i32::MAX as u32 - 1);
        assert_eq!(next_async_cookie(&counter), Some(i32::MAX - 1));
        assert_eq!(next_async_cookie(&counter), Some(i32::MAX));
        assert_eq!(next_async_cookie(&counter), None);
        assert_eq!(next_async_cookie(&counter), None);
    }

    #[test]
    fn async_trace_cookies_are_unique_across_threads() {
        let counter = core::sync::atomic::AtomicU32::new(1);
        let mut all = std::thread::scope(|scope| {
            let jobs: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        (0..256)
                            .map(|_| next_async_cookie(&counter).unwrap())
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            jobs.into_iter()
                .flat_map(|job| job.join().unwrap())
                .collect::<Vec<_>>()
        });
        all.sort_unstable();
        assert!(all.into_iter().eq(1..=1024));
    }

    #[test]
    fn disabled_or_invalid_label_never_calls_trace_backend() {
        for (enabled, label) in [
            (false, c"valid"),
            (true, c""),
            (true, c"forbidden|separator"),
            (true, c"line\nbreak"),
            (true, c"carriage\rreturn"),
        ] {
            assert_eq!(scoped(enabled, label, |_| panic!(), || panic!(), || 9), 9);
        }
        let max = std::ffi::CString::new(vec![b'x'; 127]).unwrap();
        let over = std::ffi::CString::new(vec![b'x'; 128]).unwrap();
        assert!(valid_label(&max));
        assert!(!valid_label(&over));
    }
}
