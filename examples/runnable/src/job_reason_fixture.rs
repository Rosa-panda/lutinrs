//! API 35 reports one job's result from the exact scheduler namespace.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, Error};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkJobReason(
    raw: *mut c_void, _class: *mut c_void, scheduler: *mut c_void, id: i32, expected: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Some(scheduler) = NonNull::new(scheduler) else { return 2 };
    match unsafe { env.app_job_pending_reason(scheduler, id) } {
        Ok(Some(value)) if value.raw() == expected => 0,
        Err(Error::UnexpectedJavaType("JobScheduler")) if expected == i32::MIN => 0,
        _ => 3,
    }
}
