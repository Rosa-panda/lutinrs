//! Check the Application boundary independently of the NativeActivity worker.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, Error};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkProcessApplication(
    raw: *mut c_void, _class: *mut c_void, context: *mut c_void, expected: *mut c_void, case: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    match (case, unsafe { env.app_process_application(context) }) {
        (0, Ok(Some(actual))) => {
            let (Some(borrowed), Some(expected)) = (NonNull::new(actual.as_raw()), NonNull::new(expected))
                else { return 3 };
            if unsafe { env.is_same_object(borrowed, expected) } == Ok(true) { 0 } else { 4 }
        }
        (1, Ok(None)) => 0,
        (2, Err(Error::UnexpectedJavaType("Application"))) => 0,
        (3, Err(Error::UnexpectedJavaType("Context"))) => 0,
        (4, Err(Error::PendingException)) if env.exception_pending() == Ok(true) => 0,
        _ => 5,
    }
}
