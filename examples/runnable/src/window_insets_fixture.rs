//! Disposable Android fixture for exact event-object inset decoding.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, Error, android::Insets};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_decodeWindowInsets(
    raw: *mut c_void,
    _class: *mut c_void,
    view_event: *mut c_void,
) -> i64 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return -1 };
    let Ok(Some(main)) = env.android_main_thread() else { return -1 };
    let Some(event) = NonNull::new(view_event) else { return -1 };
    // SAFETY: this is the strong JNI reference passed by the disposable
    // main-thread view callback or its deliberate wrong-class test.
    let result = match unsafe { main.app_window_insets_from_event(event) } {
        Ok(Some(value)) => value,
        Err(Error::UnexpectedJavaType("WindowInsets")) => return -2,
        _ => return -1,
    };

    // Test-only compact representation. The public adapter returns the
    // complete independent i32 fields and does not impose these limits.
    let fields = |Insets { left, top, right, bottom }| [left, top, right, bottom];
    let mut value = if result.keyboard_visible { 1_i64 } else { 0 };
    for field in fields(result.system_bars)
        .into_iter()
        .chain(fields(result.display_cutout))
        .chain(fields(result.keyboard))
    {
        if !(0..32).contains(&field) {
            return -3;
        }
        value = (value << 5) | i64::from(field);
    }
    value
}
