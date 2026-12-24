//! Read the disposable app process only; no arbitrary procfs path.
use core::ffi::c_void;
use lutin_android_bridge::native::{NativePageSize, ProcessResidentEstimate};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkOwnResidentEstimate(
    _raw: *mut c_void, _class: *mut c_void,
) -> i32 {
    let Ok(estimate) = ProcessResidentEstimate::snapshot() else { return 1 };
    let Ok(page) = NativePageSize::current() else { return 2 };
    let size = page.bytes() as u64;
    if estimate.resident_bytes > 0 && estimate.virtual_bytes >= estimate.resident_bytes
        && estimate.resident_bytes.is_multiple_of(size) && estimate.virtual_bytes.is_multiple_of(size)
    { 0 } else { 3 }
}
