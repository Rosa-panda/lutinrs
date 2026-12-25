//! Exercise distinct storage Contexts and JNI error behavior on ART.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, Error};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkDirectBoot(
    raw: *mut c_void, _class: *mut c_void, context: *mut c_void,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return -10 };
    let Some(context) = NonNull::new(context) else { return -11 };
    match unsafe { env.app_direct_boot_state(context) } {
        Ok(state) => i32::from(state.device_protected_context) * 4 + match state.user_unlocked {
            None => 0, Some(false) => 1, Some(true) => 2,
        },
        Err(Error::UnexpectedJavaType("Context")) => -1,
        Err(Error::PendingException) => -2,
        Err(_) => -12,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_makeDeviceProtectedContext(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> *mut c_void {
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return core::ptr::null_mut(); };
    match unsafe { env.app_device_protected_context(context) } {
        Ok(Some(protected)) => protected.into_instance().into_raw(),
        _ => core::ptr::null_mut(),
    }
}
