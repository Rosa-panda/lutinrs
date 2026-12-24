//! Bounded app-owned positional scatter I/O shared by native file windows.
use core::{ffi::c_void, mem::size_of, ptr};
use std::{io::{self, IoSliceMut}, os::fd::{AsRawFd, BorrowedFd}};

#[derive(Clone, Copy)]
#[repr(C)]
struct NativeIoVec {
    base: *mut c_void,
    length: usize,
}
const _: () = {
    assert!(size_of::<NativeIoVec>() == 2 * size_of::<usize>());
    assert!(core::mem::offset_of!(NativeIoVec, length) == size_of::<usize>());
};
#[link(name = "c")]
unsafe extern "C" {
    fn preadv64(fd: i32, iov: *const NativeIoVec, count: i32, offset: i64) -> isize;
    fn posix_fadvise64(fd: i32, offset: i64, length: i64, advice: i32) -> i32;
}

pub(super) struct ScatterRead {
    pub bytes: usize,
    pub requested: usize,
}

/// Perform at most one native read with a bounded stack vector. The
/// caller supplies a validated remaining window, not the backing size.
pub(super) fn read_bounded_at(
    file: BorrowedFd<'_>, offset: u64, remaining: u64, output: &mut [IoSliceMut<'_>],
) -> io::Result<ScatterRead> {
    let bound = usize::try_from(remaining).unwrap_or(usize::MAX).min(isize::MAX as usize);
    let mut vectors = [NativeIoVec { base: ptr::null_mut(), length: 0 }; 16];
    let (mut requested, mut entries) = (0, 0);
    for output in output.iter_mut().filter(|slice| !slice.is_empty()) {
        let size = (bound - requested).min(output.len());
        if size == 0 || entries == vectors.len() {
            break;
        }
        vectors[entries] = NativeIoVec { base: output.as_mut_ptr().cast(), length: size };
        entries += 1;
        requested += size;
    }
    if entries == 0 {
        return Ok(ScatterRead { bytes: 0, requested: 0 });
    }
    if offset.checked_add(requested as u64).is_none_or(|end| end > i64::MAX as u64) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "native scatter offset exceeds off64_t"));
    }
    // SAFETY: nonempty caller slices remain disjoint and live, all lengths
    // together are bounded inside the validated file window, and the raw
    // signed offset and vector count are checked above.
    let read = unsafe { preadv64(file.as_raw_fd(), vectors.as_ptr(), entries as i32, offset as i64) };
    if read < 0 {
        return Err(io::Error::last_os_error());
    }
    let bytes = read as usize;
    if bytes > requested {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "native scatter read exceeded extent"));
    }
    Ok(ScatterRead { bytes, requested })
}

/// Request read-ahead for one interval inside the caller's authorized file
/// window. The zero-length kernel convention (to EOF) must never escape.
pub(super) fn hint_read_ahead(
    file: BorrowedFd<'_>, offset: u64, length: u64,
) -> io::Result<()> {
    const POSIX_FADV_WILLNEED: i32 = 3;
    if length == 0 {
        return Ok(());
    }
    if offset.checked_add(length).is_none_or(|end| end > i64::MAX as u64) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "read-ahead exceeds off64_t"));
    }
    // SAFETY: live fd, positive bounded range and fixed Bionic advice.
    // posix_fadvise64 returns the errno itself, not -1 with thread errno.
    let status = unsafe { posix_fadvise64(file.as_raw_fd(), offset as i64, length as i64, POSIX_FADV_WILLNEED) };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status))
    }
}
