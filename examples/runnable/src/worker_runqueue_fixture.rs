//! Observe the API 35 instrumentation thread's own kernel counters, if exposed.
use core::ffi::c_void;
use lutin_android_bridge::native::WorkerRunQueueUsage;
use std::io::ErrorKind;

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkOwnRunQueue(
    _raw: *mut c_void, _class: *mut c_void,
) -> i32 {
    let prior = WorkerRunQueueUsage::snapshot();
    std::thread::yield_now();
    let later = WorkerRunQueueUsage::snapshot();
    match (prior, later) {
        (Ok(Some(a)), Ok(Some(b))) if b.since(&a).is_ok() => 0,
        (Ok(None), Ok(_)) | (Ok(_), Ok(None)) => 1,
        (Err(a), Err(b)) if a.kind() == b.kind()
            && matches!(a.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied) => 2,
        _ => 3,
    }
}
