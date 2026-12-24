//! Isolated ART comparison of the caller's own public scheduling hints.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, Error, android::AppStandbyBucket};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkBackgroundPolicy(
    raw: *mut c_void, _class: *mut c_void, context: *mut c_void, wrong: *mut c_void,
    restricted: u8, bucket: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(context), Some(wrong)) = (NonNull::new(context), NonNull::new(wrong)) else { return 2 };
    if !matches!(unsafe { env.app_background_policy(wrong) }, Err(Error::UnexpectedJavaType("Context"))) {
        return 3;
    }
    let Ok(Some(value)) = (unsafe { env.app_background_policy(context) }) else { return 4 };
    use AppStandbyBucket::*;
    let observed = match value.standby_bucket {
        None => i32::MIN,
        Some(Active) => 10,
        Some(WorkingSet) => 20,
        Some(Frequent) => 30,
        Some(Rare) => 40,
        Some(Restricted) => 45,
        Some(Unrecognized(raw)) => raw,
    };
    if observed == bucket && value.background_restricted == (restricted != 0) { 0 } else { 5 }
}
