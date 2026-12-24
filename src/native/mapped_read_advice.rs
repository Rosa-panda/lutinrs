//! Read-only mapping advice from Linux UAPI mman-common.h (v6.6).
use core::{ffi::c_void, ptr::NonNull};
use std::io;

#[link(name = "c")]
unsafe extern "C" {
    fn madvise(addr: *mut c_void, len: usize, advice: i32) -> i32;
}

pub(crate) enum ReadMappingAdvice {
    DropResident,
    PopulateReadable,
}

/// # Safety
/// The nonempty range must be a live private read-only mapping, starting
/// at its exact page-aligned mmap origin. The mapping must remain live
/// for the entire call. This does not authorize access to backing bytes.
pub(crate) unsafe fn advise_read_mapping(
    origin: NonNull<u8>,
    length: usize,
    advice: ReadMappingAdvice,
) -> io::Result<()> {
    let code = match advice {
        ReadMappingAdvice::DropResident => 4, // MADV_DONTNEED
        ReadMappingAdvice::PopulateReadable => 22, // MADV_POPULATE_READ
    };
    // SAFETY: caller keeps the exact existing mapped range live, and both
    // fixed Linux advice modes preserve contents, access and ownership.
    if unsafe { madvise(origin.as_ptr().cast(), length, code) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
