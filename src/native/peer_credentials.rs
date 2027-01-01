//! Kernel-reported peer UID of a Unix stream socket (`SO_PEERCRED`). Shared by
//! the UI's remote control check and `native::body_review`.
use std::{
    ffi::c_void,
    io::{self, ErrorKind},
    os::{fd::AsRawFd, unix::net::UnixStream},
    ptr,
};

#[repr(C)]
struct Credentials {
    pid: i32,
    uid: u32,
    gid: u32,
}

unsafe extern "C" {
    fn getsockopt(fd: i32, level: i32, name: i32, value: *mut c_void, length: *mut u32) -> i32;
}

#[cfg_attr(not(any(target_os = "android", feature = "body-review")), allow(dead_code))]
pub(crate) fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    let mut peer = Credentials { pid: 0, uid: 0, gid: 0 };
    let mut len = size_of::<Credentials>() as u32;
    // SAFETY: SOL_SOCKET/SO_PEERCRED writes at most len bytes into a native ucred.
    let rc = unsafe {
        getsockopt(stream.as_raw_fd(), 1, 17, ptr::from_mut(&mut peer).cast(), &mut len)
    };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    if len != size_of::<Credentials>() as u32 || peer.pid <= 0 || peer.uid == u32::MAX {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(peer.uid)
}
