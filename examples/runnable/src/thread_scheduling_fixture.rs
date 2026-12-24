//! Compare the same actual app thread's libc nice and Android SDK priority.
use core::ffi::c_void;
use lutin_android_bridge::native::NativeThreadScheduling;

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkThreadScheduling(
    _raw: *mut c_void, _class: *mut c_void, sdk_nice: i32,
) -> i32 {
    let Ok(snapshot) = NativeThreadScheduling::snapshot() else { return 1 };
    if i32::from(snapshot.nice) == sdk_nice { 0 } else { 2 }
}
