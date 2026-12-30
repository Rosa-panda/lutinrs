//! Shared by Android descriptor channels and the Linux/Android relay.
use std::{
    io,
    os::fd::{FromRawFd, OwnedFd},
};

#[link(name = "c")]
unsafe extern "C" {
    fn socketpair(domain: i32, kind: i32, protocol: i32, pair: *mut i32) -> i32;
}

pub(super) fn owned_packet_pair() -> io::Result<(OwnedFd, OwnedFd)> {
    const AF_UNIX: i32 = 1;
    const SOCK_SEQPACKET: i32 = 5;
    const SOCK_CLOEXEC: i32 = 0x80000;
    const SOCK_NONBLOCK: i32 = 0x800;
    let mut fds = [-1_i32; 2];
    // SAFETY: two writable descriptor slots; success transfers both owners.
    if unsafe {
        socketpair(
            AF_UNIX,
            SOCK_SEQPACKET | SOCK_NONBLOCK | SOCK_CLOEXEC,
            0,
            fds.as_mut_ptr(),
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}
