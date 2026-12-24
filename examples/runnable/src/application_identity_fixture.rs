//! Check the Application boundary independently of the NativeActivity worker.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, Error};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkProcessApplication(
    raw: *mut c_void, _class: *mut c_void, context: *mut c_void, expected: *mut c_void, case: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    let resolved = unsafe { env.app_process_application(context) };
    match resolved {
        Ok(Some(actual)) if case == 0 => {
            let (Some(borrowed), Some(expected)) = (NonNull::new(actual.as_raw()), NonNull::new(expected))
                else { return 3 };
            if unsafe { env.is_same_object(borrowed, expected) } == Ok(true) { 0 } else { 4 }
        }
        Ok(None) if case == 1 => 0,
        Err(Error::UnexpectedJavaType("Application")) if case == 2 => 0,
        Err(Error::UnexpectedJavaType("Context")) if case == 3 => 0,
        Err(Error::PendingException) if case == 4 && env.exception_pending() == Ok(true) => 0,
        _ => 5,
    }
}
