//! Linux/Android ABI boundary. Each registration belongs to a single owned fd;
//! tokens are generations, not fd numbers (epoll may deliver stale events).
use super::RelayHost;
use std::{
    io,
    net::SocketAddr,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd},
        raw::{c_int, c_void},
    },
};

pub const IN: u32 = 1;
pub const OUT: u32 = 4;
pub const ERROR: u32 = 8 | 16;
/// EPOLLET alone: errors and hangups only, once per change.
pub const EDGE: u32 = 1 << 31;
const NONBLOCK: i32 = 0o4000;
const CLOEXEC: i32 = 0o2000000;
#[repr(C)]
#[cfg_attr(target_arch = "x86_64", repr(packed))]
#[derive(Default, Clone, Copy)]
pub struct Event {
    pub mask: u32,
    pub token: u64,
}

unsafe extern "C" {
    fn epoll_create1(flags: c_int) -> c_int;
    fn epoll_ctl(ep: c_int, op: c_int, fd: c_int, event: *mut Event) -> c_int;
    fn epoll_wait(ep: c_int, events: *mut Event, n: c_int, timeout: c_int) -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    fn socket(family: c_int, kind: c_int, proto: c_int) -> c_int;
    fn connect(fd: c_int, addr: *const c_void, len: u32) -> c_int;
}
fn check(rc: i32) -> io::Result<i32> {
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(rc)
    }
}
fn own(fd: RawFd) -> io::Result<OwnedFd> {
    // SAFETY: callers pass only fresh descriptors returned by socket/epoll_create1.
    Ok(unsafe { OwnedFd::from_raw_fd(check(fd)?) })
}
pub fn nonblocking(fd: BorrowedFd<'_>) -> io::Result<()> {
    // SAFETY: F_GETFL has no argument and F_SETFL takes an integer.
    unsafe {
        let flags = check(fcntl(fd.as_raw_fd(), 3))?;
        check(fcntl(fd.as_raw_fd(), 4, flags | NONBLOCK))?;
    }
    Ok(())
}
pub struct Poll(OwnedFd);
impl Poll {
    pub fn new() -> io::Result<Self> {
        Ok(Self(own(unsafe { epoll_create1(CLOEXEC) })?))
    }
    pub fn interest(&self, fd: BorrowedFd<'_>, token: u64, old: u32, mask: u32) -> io::Result<()> {
        if old == mask {
            return Ok(());
        }
        let op = if mask == 0 {
            2
        } else if old == 0 {
            1
        } else {
            3
        };
        let mut event = Event { mask, token };
        // SAFETY: epoll copies the supplied event synchronously.
        check(unsafe { epoll_ctl(self.0.as_raw_fd(), op, fd.as_raw_fd(), &mut event) })?;
        Ok(())
    }
    pub fn wait(&self, events: &mut [Event], timeout: i32) -> io::Result<usize> {
        // SAFETY: events is writable for exactly the count passed to the kernel.
        check(unsafe {
            epoll_wait(
                self.0.as_raw_fd(),
                events.as_mut_ptr(),
                events.len() as i32,
                timeout,
            )
        })
        .map(|n| n as usize)
    }
}

/// AF_INET and AF_INET6 use the same port offset. All padding and scope bytes
/// are zeroed: link-local/scoped destinations are not routable from the TUN.
pub fn open(
    host: &dyn RelayHost,
    remote: SocketAddr,
    protocol: u8,
    until: std::time::Instant,
    stop: &super::StopSignal,
) -> io::Result<OwnedFd> {
    let family: i32 = if remote.is_ipv4() { 2 } else { 10 };
    let tcp = protocol == 6;
    let kind = if tcp { 1 } else { 2 };
    let fd = own(unsafe { socket(family, kind | CLOEXEC | NONBLOCK, protocol as i32) })?;
    // A panic counts as a failed protection: the socket is never used.
    if !super::guarded("protect", || host.protect(fd.as_fd()))? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "VPN socket protection failed",
        ));
    }
    if std::time::Instant::now() >= until || stop.stopped() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    let mut addr = [0u32; 7];
    addr[0] = u32::from_ne_bytes({
        let [a, b] = (family as u16).to_ne_bytes();
        let [c, d] = remote.port().to_be_bytes();
        [a, b, c, d]
    });
    let size = match remote {
        SocketAddr::V4(v) => {
            addr[1] = u32::from_ne_bytes(v.ip().octets());
            16
        }
        SocketAddr::V6(v) => {
            for (i, s) in v.ip().segments().as_chunks::<2>().0.iter().enumerate() {
                addr[2 + i] = (u32::from(s[0]) << 16 | u32::from(s[1])).to_be();
            }
            28
        }
    };
    // SAFETY: addr is aligned, initialized, and contains at least size bytes.
    if let Err(e) = check(unsafe { connect(fd.as_raw_fd(), addr.as_ptr().cast(), size) }) {
        if !tcp || e.raw_os_error() != Some(115) {
            return Err(e);
        } // EINPROGRESS
    }
    Ok(fd)
}
