//! Linux / Bionic socket ABI. No blocking connect, raw sockets or shared descriptors.
use super::*;
use std::{
    ffi::c_void,
    mem::size_of_val,
    os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
    ptr,
};

#[cfg(target_os = "android")]
type Nfds = u32;
#[cfg(target_os = "linux")]
type Nfds = core::ffi::c_ulong;
#[repr(C)]
pub(super) struct Interest {
    fd: i32,
    events: i16,
    revents: i16,
}
impl Interest {
    pub fn read(s: &UdpSocket) -> Self {
        Self {
            fd: s.as_raw_fd(),
            events: 1,
            revents: 0,
        }
    }
    pub fn stream(s: &TcpStream, write: bool) -> Self {
        Self {
            fd: s.as_raw_fd(),
            events: if write { 4 } else { 1 },
            revents: 0,
        }
    }
    pub fn ready(&self) -> bool {
        self.revents != 0
    }
}
#[repr(C)]
struct Iovec {
    base: *mut c_void,
    len: usize,
}
#[repr(C)]
struct Message {
    name: *mut c_void,
    name_len: u32,
    iov: *mut Iovec,
    iov_len: usize,
    control: *mut c_void,
    control_len: usize,
    flags: i32,
}
unsafe extern "C" {
    fn poll(fds: *mut Interest, count: Nfds, ms: i32) -> i32;
    fn socket(family: i32, kind: i32, proto: i32) -> i32;
    fn connect(fd: i32, addr: *const c_void, len: u32) -> i32;
    fn syscall(number: core::ffi::c_long, ...) -> core::ffi::c_long;
    fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
    fn recvmsg(fd: i32, msg: *mut Message, flags: i32) -> isize;
}
const SYS_CONNECT: core::ffi::c_long = if cfg!(target_arch = "aarch64") {
    203
} else if cfg!(target_arch = "x86_64") {
    42
} else if cfg!(target_arch = "arm") {
    283
} else if cfg!(target_arch = "x86") {
    362
} else {
    0
};
pub(super) fn wait(items: &mut [Interest], wait: Duration) -> io::Result<()> {
    // SAFETY: repr(C) pollfd array, all fds kept alive by the calling operation.
    let rc = unsafe {
        poll(
            items.as_mut_ptr(),
            items.len() as Nfds,
            wait.as_millis() as i32,
        )
    };
    if rc < 0 {
        let e = io::Error::last_os_error();
        if e.kind() != ErrorKind::Interrupted {
            return Err(e);
        }
        for item in items {
            item.revents = 0
        }
    }
    Ok(())
}
fn protect(p: &Probe<'_>, s: &impl AsFd) -> io::Result<()> {
    if !(p.protect)(s.as_fd()) {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "protecting the socket failed; check that the VPN is still running",
        ));
    }
    p.remaining().map(|_| ())
}
pub(super) fn udp(p: &Probe<'_>, local: IpAddr) -> io::Result<UdpSocket> {
    p.remaining()?;
    let s = UdpSocket::bind((local, 0))?;
    protect(p, &s)?;
    s.set_nonblocking(true)?;
    Ok(s)
}
fn opt(s: &impl AsRawFd, level: i32, option: i32, v: i32) -> io::Result<()> {
    // SAFETY: all options below take a single initialized native 32-bit word.
    if unsafe { setsockopt(s.as_raw_fd(), level, option, ptr::from_ref(&v).cast(), 4) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
pub(super) fn multicast(s: &UdpSocket, local: Ipv4Addr) -> io::Result<()> {
    opt(s, 0, 32, i32::from_ne_bytes(local.octets()))?; // IP_MULTICAST_IF
    s.set_multicast_ttl_v4(1)
}
fn open(p: &Probe<'_>, ip: IpAddr, tcp: bool, local: bool) -> io::Result<OwnedFd> {
    p.remaining()?;
    let (kind, protocol) = if tcp {
        (1, 6)
    } else if ip.is_ipv4() {
        (2, 1)
    } else {
        (2, 58)
    };
    // SAFETY: SOCK_NONBLOCK | SOCK_CLOEXEC; successful socket returns a fresh fd.
    let n = unsafe {
        socket(
            if ip.is_ipv4() { 2 } else { 10 },
            kind | 0o4000 | 0o2000000,
            protocol,
        )
    };
    if n < 0 {
        let e = io::Error::last_os_error();
        if !tcp && e.kind() == ErrorKind::PermissionDenied {
            return Err(io::Error::new(
                if local {
                    ErrorKind::Unsupported
                } else {
                    e.kind()
                },
                "the system refuses ICMP datagram sockets; check the INTERNET permission and ping_group_range",
            ));
        }
        return Err(e);
    }
    // SAFETY: n is fresh and nonnegative, with no other owner.
    let fd = unsafe { OwnedFd::from_raw_fd(n) };
    protect(p, &fd)?;
    if local {
        opt(&fd, 1, 5, 1)?;
        opt(&fd, 0, 2, 1)?;
    } // SO_DONTROUTE and IP_TTL
    Ok(fd)
}
pub(super) fn echo(p: &Probe<'_>, ip: IpAddr, local: bool) -> io::Result<UdpSocket> {
    let s = UdpSocket::from(open(p, ip, false, local)?);
    s.connect((ip, 0))?;
    Ok(s)
}
pub(super) fn stream(
    p: &Probe<'_>,
    remote: SocketAddr,
    local: bool,
) -> io::Result<(TcpStream, io::Result<()>)> {
    let s = TcpStream::from(open(p, remote.ip(), true, local)?);
    let mut a = [0u32; 7];
    let [x, y] = remote.port().to_be_bytes();
    let [f, g] = if remote.is_ipv4() { 2u16 } else { 10 }.to_ne_bytes();
    a[0] = u32::from_ne_bytes([f, g, x, y]);
    let len = match remote {
        SocketAddr::V4(v) => {
            a[1] = u32::from_ne_bytes(v.ip().octets());
            16
        }
        SocketAddr::V6(v) => {
            a[1] = v.flowinfo().to_be();
            for (dst, src) in a[2..6].iter_mut().zip(v.ip().octets().as_chunks::<4>().0) {
                *dst = u32::from_ne_bytes(*src)
            }
            a[6] = v.scope_id();
            28
        }
    };
    // SAFETY: a holds a fully initialized, aligned sockaddr_in or sockaddr_in6.
    // Bionic's connect() asks netd for a routing mark each time, about 0.7 ms.
    // Loopback has no route to choose, so go to the kernel directly.
    let rc = unsafe {
        if remote.ip().is_loopback() && SYS_CONNECT != 0 {
            syscall(SYS_CONNECT, s.as_raw_fd(), a.as_ptr(), len) as i32
        } else {
            connect(s.as_raw_fd(), a.as_ptr().cast(), len)
        }
    };
    let result = if rc < 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() == Some(115) {
            Ok(())
        } else {
            Err(e)
        }
    } else {
        Ok(())
    };
    Ok((s, result))
}
pub(super) fn trace_options(s: &UdpSocket, v4: bool, ttl: u8) -> io::Result<()> {
    if v4 {
        opt(s, 0, 11, 1)?;
        s.set_ttl(ttl.into())
    } else {
        opt(s, 41, 25, 1)?;
        opt(s, 41, 16, ttl.into())
    }
}
// udp_error_queue discards SO_EE_OFFENDER. Here the sole enabled control is
// IP[V6]_RECVERR; keep its sockaddr for the hop, not msg_name (the destination).
pub(super) fn offender(s: &UdpSocket, v4: bool) -> io::Result<Option<(IpAddr, u8, u8)>> {
    let mut b = [0usize; 32];
    let mut msg = Message {
        name: ptr::null_mut(),
        name_len: 0,
        iov: ptr::null_mut(),
        iov_len: 0,
        control: b.as_mut_ptr().cast(),
        control_len: size_of_val(&b),
        flags: 0,
    };
    // SAFETY: aligned writable control storage, no payload or address buffers.
    if unsafe { recvmsg(s.as_raw_fd(), &mut msg, 0x2000 | 0x40) } < 0 {
        let e = io::Error::last_os_error();
        return if retry(&e) { Ok(None) } else { Err(e) };
    }
    let word = size_of::<usize>();
    let header = word + 8;
    if msg.flags & 8 != 0
        || msg.control_len > size_of_val(&b)
        || b[0] > msg.control_len
        || b[0] < header + 16
    {
        return Err(invalid("incomplete record in the socket error queue"));
    }
    // SAFETY: b is initialized; the first control's length is checked above.
    let c = unsafe { std::slice::from_raw_parts(b.as_ptr().cast::<u8>(), b[0]) };
    let int = |i| i32::from_ne_bytes(c[i..i + 4].try_into().unwrap());
    let d = &c[header..];
    if (int(word), int(word + 4)) != if v4 { (0, 11) } else { (41, 25) } {
        return Err(invalid("unexpected record type in the socket error queue"));
    }
    if d[4] == 1 {
        return Err(io::Error::from_raw_os_error(int(header)));
    }
    let ip = match (v4, d[4], d.len()) {
        (true, 2, 24..) if d[16..18] == 2u16.to_ne_bytes() => {
            IpAddr::V4(Ipv4Addr::from(<[u8; 4]>::try_from(&d[20..24]).unwrap()))
        }
        (false, 3, 40..) if d[16..18] == 10u16.to_ne_bytes() => {
            IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(&d[24..40]).unwrap()))
        }
        _ => return Err(invalid("socket error queue record has no valid sender address")),
    };
    Ok(Some((ip, d[5], d[6])))
}
