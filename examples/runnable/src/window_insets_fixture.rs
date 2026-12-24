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

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkWindowInsetsAnimation(
    raw: *mut c_void,
    _class: *mut c_void,
    animation: *mut c_void,
    types: i32,
    duration_ms: i64,
    fraction: f32,
    interpolated: f32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return -1 };
    let Ok(Some(main)) = env.android_main_thread() else { return -1 };
    let Some(reference) = NonNull::new(animation) else { return -1 };
    // SAFETY: instrumentation supplies a strong local reference, including
    // the deliberate wrong-class case.
    match unsafe { main.app_window_insets_animation(reference) } {
        Ok(Some(value)) if value.type_mask == types as u32
            && value.duration.map(|d| d.as_millis() as i64).unwrap_or(-1) == duration_ms
            && value.raw_fraction.to_bits() == fraction.to_bits()
            && value.interpolated_fraction.to_bits() == interpolated.to_bits() => 0,
        Err(Error::UnexpectedJavaType("WindowInsetsAnimation")) => -2,
        _ => -3,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_decodeWindowGestureInsets(
    raw: *mut c_void, _class: *mut c_void, view_event: *mut c_void,
) -> i64 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return -1 };
    let Ok(Some(main)) = env.android_main_thread() else { return -1 };
    let Some(event) = NonNull::new(view_event) else { return -1 };
    let value = match unsafe { main.app_window_gesture_insets_from_event(event) } {
        Ok(Some(value)) => value,
        Err(Error::UnexpectedJavaType("WindowInsets")) => return -2,
        _ => return -1,
    };
    let mut packed = 0_i64;
    for item in [value.system_gestures, value.mandatory_system_gestures, value.tappable_elements] {
        for field in [item.left, item.top, item.right, item.bottom] {
            if !(0..32).contains(&field) { return -3; }
            packed = (packed << 5) | i64::from(field);
        }
    }
    packed
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkRustKeepScreenOn(
    raw: *mut c_void, _class: *mut c_void, activity: *mut c_void, mode: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return -1 };
    let Ok(Some(main)) = env.android_main_thread() else { return -1 };
    let Some(activity) = NonNull::new(activity) else { return -1 };
    // SAFETY: fixture calls synchronously on its own foreground Activity.
    let result = unsafe { match mode {
        0 => main.app_window_keep_screen_on(activity),
        1 => main.set_app_window_keep_screen_on(activity, true),
        2 => main.set_app_window_keep_screen_on(activity, false),
        _ => return -2,
    } };
    result.map_or(-3, i32::from)
}
