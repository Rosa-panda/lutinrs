//! Android/Linux local IPC only. No caller-provided address, path or descriptor.
use super::MAX_PENDING;
use std::{
    ffi::c_void,
    io::{self, ErrorKind, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    ptr,
    time::Instant,
};

#[cfg(target_os = "android")]
type Nfds = u32;
#[cfg(target_os = "linux")]
type Nfds = core::ffi::c_ulong;

#[repr(C)]
struct Address {
    family: u16,
    path: [u8; 108],
}

#[repr(C)]
struct Credentials {
    pid: i32,
    uid: u32,
    gid: u32,
}

#[repr(C)]
pub(super) struct Watch {
    fd: i32,
    events: i16,
    revents: i16,
}

unsafe extern "C" {
    fn geteuid() -> u32;
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn bind(fd: i32, address: *const c_void, length: u32) -> i32;
    #[link_name = "listen"]
    fn sys_listen(fd: i32, backlog: i32) -> i32;
    #[link_name = "connect"]
    fn sys_connect(fd: i32, address: *const c_void, length: u32) -> i32;
    fn getsockopt(fd: i32, level: i32, name: i32, value: *mut c_void, length: *mut u32) -> i32;
    fn poll(fds: *mut Watch, count: Nfds, ms: i32) -> i32;
}

pub(super) fn uid() -> u32 {
    // SAFETY: reads the current process's effective UID without arguments.
    unsafe { geteuid() }
}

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

fn endpoint(number: u32, server: bool) -> io::Result<OwnedFd> {
    const AF_UNIX: u16 = 1;
    const STREAM_NONBLOCK_CLOEXEC: i32 = 1 | 0x800 | 0x80000;
    let name = format!("\0dev.lutinrs.body-review.v1.{number:08x}");
    let mut addr = Address { family: AF_UNIX, path: [0; 108] };
    addr.path[..name.len()].copy_from_slice(name.as_bytes());
    let len = (size_of::<u16>() + name.len()) as u32;
    // SAFETY: a fresh AF_UNIX stream, nonblocking even during connect (a full
    // local backlog must not hold a client past its deadline).
    let raw = unsafe { socket(AF_UNIX.into(), STREAM_NONBLOCK_CLOEXEC, 0) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the fresh descriptor has no other owner.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let address = ptr::from_ref(&addr).cast();
    // SAFETY: addr is a live sockaddr_un. len includes the leading abstract
    // namespace byte but no terminator or trailing padding.
    let rc = unsafe {
        if server { bind(raw, address, len) } else { sys_connect(raw, address, len) }
    };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(fd)
}

pub(super) fn listen(number: u32) -> io::Result<UnixListener> {
    let fd = endpoint(number, true)?;
    // SAFETY: fd remains owned and bound throughout listen.
    if unsafe { sys_listen(fd.as_raw_fd(), MAX_PENDING as i32) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(UnixListener::from(fd))
}

pub(super) fn connect(number: u32) -> io::Result<UnixStream> {
    endpoint(number, false).map(UnixStream::from)
}

impl Watch {
    pub(super) fn new(fd: &impl AsRawFd, writing: bool) -> Self {
        Self { fd: fd.as_raw_fd(), events: if writing { 4 } else { 1 }, revents: 0 }
    }

    pub(super) fn ready(&self) -> bool {
        self.revents != 0
    }
}

pub(super) fn wait(watches: &mut [Watch], until: Instant) -> io::Result<()> {
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let ms = left.as_nanos().div_ceil(1_000_000) as i32; // at most 15 minutes
        // SAFETY: watches is a writable pollfd array; callers retain every fd.
        if unsafe { poll(watches.as_mut_ptr(), watches.len() as Nfds, ms) } >= 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(super) enum Transfer<'a> {
    Receive(&'a mut [u8]),
    Send(&'a [u8]),
}

impl Transfer<'_> {
    /// One nonblocking operation, so a slow peer cannot stall the other slots.
    pub(super) fn step(&mut self, s: &mut UnixStream, pos: &mut usize) -> io::Result<bool> {
        let len = match self {
            Self::Receive(buf) => buf.len(),
            Self::Send(buf) => buf.len(),
        };
        if *pos == len {
            return Ok(true);
        }
        let result = match self {
            Self::Receive(buf) => s.read(&mut buf[*pos..]),
            Self::Send(buf) => s.write(&buf[*pos..]),
        };
        match result {
            Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                *pos += n;
                Ok(*pos == len)
            }
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Blocking client side only. Partial transfers never reset the budget.
    pub(super) fn finish(mut self, s: &mut UnixStream, until: Instant) -> io::Result<()> {
        let mut pos = 0;
        while Instant::now() < until {
            if self.step(s, &mut pos)? {
                return Ok(());
            }
            wait(&mut [Watch::new(s, matches!(self, Self::Send(_)))], until)?;
        }
        Err(ErrorKind::TimedOut.into())
    }
}
