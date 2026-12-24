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

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkWeakApplication(
    raw: *mut c_void, _class: *mut c_void, context: *mut c_void, expected: *mut c_void,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(context), Some(expected)) = (NonNull::new(context), NonNull::new(expected))
        else { return 2 };
    let Ok(vm) = env.java_vm() else { return 3 };
    let Ok(Some(original)) = (unsafe { env.app_process_application(context) }) else { return 4 };
    let Ok(weak) = vm.keep_weak_instance(&original) else { return 5 };
    drop(original);
    // Java still owns the expected Application. Acquire a separate local,
    // then release the weak handle before using that local reference.
    let Ok(Some(promoted)) = weak.local(&env) else { return 6 };
    if weak.close() != Ok(()) { return 7; }
    let Some(promoted_raw) = NonNull::new(promoted.as_raw()) else { return 8 };
    if unsafe { env.is_same_object(promoted_raw, expected) } == Ok(true) { 0 } else { 9 }
}
