//! Independent byte-count observations on Android's own allocator only.
use core::ffi::c_void;
use lutin_android_bridge::native::NativeHeapSnapshot;

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_nativeHeapCounter(
    _raw: *mut c_void, _class: *mut c_void, field: i32,
) -> i64 {
    let snapshot = NativeHeapSnapshot::snapshot();
    let bytes = match field {
        0 => snapshot.reported_size_bytes,
        1 => snapshot.allocated_bytes,
        2 => snapshot.free_bytes,
        _ => return -1,
    };
    i64::try_from(bytes).unwrap_or(-1)
}
