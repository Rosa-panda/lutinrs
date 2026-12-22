//! Synchronous app-local sections through the public Android NDK.
use core::ffi::CStr;

#[cfg(target_os = "android")]
#[link(name = "android")]
unsafe extern "C" {
    fn ATrace_isEnabled() -> bool;
    fn ATrace_beginSection(name: *const core::ffi::c_char);
    fn ATrace_endSection();
}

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
