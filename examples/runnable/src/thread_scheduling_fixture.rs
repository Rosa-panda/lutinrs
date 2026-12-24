//! Compare the same actual app thread's libc nice and Android SDK priority.
use core::ffi::c_void;
use lutin_android_bridge::native::NativeThreadScheduling;

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkThreadScheduling(
    _raw: *mut c_void, _class: *mut c_void, sdk_nice: i32,
) -> i32 {
    let Ok(snapshot) = NativeThreadScheduling::snapshot() else { return 1 };
    if i32::from(snapshot.nice) == sdk_nice { 0 } else { 2 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkNativeThreadLabel(
    _: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
) -> i32 {
    use core::ffi::{c_char, c_long, CStr};
    use lutin_android_bridge::native::{with_native_thread_label, NativeThreadLabel};
    unsafe extern "C" {
        fn pthread_self() -> c_long;
        fn pthread_getname_np(thread: c_long, output: *mut c_char, len: usize) -> i32;
    }

    fn run() -> Result<(), i32> {
        let old = NativeThreadLabel::current().map_err(|_| 2)?;
        let (observed, restored) = with_native_thread_label(c"lutinrs-probe", || {
            let mut out = [0_u8; 16];
            // SAFETY: the current disposable worker and a 16-byte Linux comm buffer.
            let status = unsafe { pthread_getname_np(pthread_self(), out.as_mut_ptr().cast(), out.len()) };
            status == 0 && CStr::from_bytes_until_nul(&out) == Ok(c"lutinrs-probe")
        }).map_err(|_| 3)?;
        if !observed || restored.is_err() || NativeThreadLabel::current().map_err(|_| 4)? != old {
            return Err(4);
        }
        if !matches!(with_native_thread_label(c"1234567890123456", || ()),
            Err(error) if error.kind() == std::io::ErrorKind::InvalidInput)
        {
            return Err(5);
        }
        Ok(())
    }

    let Ok(before) = NativeThreadLabel::current() else { return 6 };
    let result = std::thread::Builder::new().name("lutinrs-label".into()).spawn(run)
        .ok().and_then(|worker| worker.join().ok())
        .map_or(1, |result| result.err().unwrap_or_default());
    if NativeThreadLabel::current().ok() != Some(before) { 7 } else { result }
}
