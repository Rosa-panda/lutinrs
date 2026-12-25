//! ABI comparison on a fixed sparse file from the test app's private cache.
use core::ffi::c_void;
use lutin_android_bridge::native::AppFileAllocation;
use std::{fs::File, os::fd::BorrowedFd};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyAppFileAllocation(
    _: *mut c_void, _: *mut c_void, fd: i32, size: i64, blocks: i64, io_size: i64,
) -> i32 {
    if fd < 0 || size < 0 || blocks < 0 || io_size < 0 { return 1; }
    // SAFETY: this private JNI test call accepts only the synchronous Java
    // fixture's open ParcelFileDescriptor. Its owner stays live through
    // return; this independent copy is the only descriptor Rust closes.
    let Ok(owned) = (unsafe { BorrowedFd::borrow_raw(fd) }).try_clone_to_owned() else { return 2; };
    let file = File::from(owned);
    let Ok(actual) = AppFileAllocation::for_file(&file) else { return 3; };
    let Some(allocated) = (blocks as u64).checked_mul(512) else { return 4; };
    if actual.logical_bytes != size as u64 || actual.preferred_io_bytes != io_size as u64
        || actual.allocated_bytes != allocated
    {
        return 5;
    }
    if actual.allocated_bytes == 0 || actual.allocated_bytes >= actual.logical_bytes { return 6; }
    0
}
