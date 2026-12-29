//! Read-only observations of local interfaces visible to this process.
use std::{io, net::IpAddr, num::NonZeroU32};

/// One local network interface, not necessarily the app's default route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkInterface {
    /// Exact interface name, not a display label.
    pub name: String,
    /// Kernel ifindex at lookup time. Names and indices can be reused.
    pub index: Option<NonZeroU32>,
    /// Administrative IFF_UP, not carrier state or internet reachability.
    pub up: Option<bool>,
    /// IFF_LOOPBACK. Both flags are unknown if Android supplies no flags.
    pub loopback: Option<bool>,
    /// Interface MTU in bytes, not the path MTU to a remote host.
    pub mtu: Option<u32>,
    /// Local IPv4 and IPv6 addresses. A missing or invalid mask has no prefix.
    pub addresses: Vec<(IpAddr, Option<u8>)>,
}

/// List local network interfaces visible to the caller on Android API 26+ or Linux.
/// Enable `socket-io`; declare `android.permission.INTERNET` for socket queries
/// on Android. Call on a worker thread. No packets are sent to other hosts.
///
/// This non-atomic snapshot can omit interfaces (especially those without IPs)
/// under Android's app restrictions. Only names representable as UTF-8 are
/// returned. Missing indices, flags or MTUs do not discard visible addresses.
/// A failed enumeration returns the OS error; other platforms return `Unsupported`.
#[doc(alias = "getifaddrs")]
#[doc(alias = "ifindex")]
pub fn network_interfaces() -> io::Result<Vec<NetworkInterface>> {
    #[cfg(any(target_os = "android", target_os = "linux"))]
    {
        sys::list()
    }
    #[cfg(not(any(target_os = "android", target_os = "linux")))]
    {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "network interface enumeration requires Android or Linux",
        ))
    }
}

#[cfg(any(target_os = "android", target_os = "linux"))]
mod sys {
    use super::*;
    use std::{
        collections::BTreeMap,
        ffi::{c_char, c_void, CStr},
        os::fd::{AsRawFd, FromRawFd, OwnedFd},
        ptr,
    };

    const AF_INET: u16 = 2;
    const AF_INET6: u16 = 10;
    const IFF_UP: u32 = 1;
    const IFF_LOOPBACK: u32 = 8;
    const IFNAMSIZ: usize = 16;
    #[cfg(target_os = "android")]
    type IoctlCommand = i32;
    #[cfg(target_os = "linux")]
    type IoctlCommand = std::ffi::c_ulong;
    const SIOCGIFMTU: IoctlCommand = 0x8921;

    #[repr(C)]
    struct IfAddrs {
        next: *const IfAddrs,
        name: *const c_char,
        flags: u32,
        addr: *const u16, // sockaddr starts with sa_family_t
        netmask: *const u16,
        _broadcast_or_peer: *const c_void,
        _data: *const c_void,
    }

    // ifreq's union starts at byte 16 with an int for SIOCGIFMTU. Reserve
    // the entire LP64 structure (40 bytes), also sufficient for ILP32 (32).
    #[repr(C, align(8))]
    #[derive(Default)]
    struct IfReq {
        name: [u8; IFNAMSIZ],
        mtu: i32,
        _rest: [u8; 20],
    }

    unsafe extern "C" {
        fn getifaddrs(list: *mut *mut IfAddrs) -> i32;
        fn freeifaddrs(list: *mut IfAddrs);
        fn if_nametoindex(name: *const c_char) -> u32;
        fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
        fn ioctl(fd: i32, command: IoctlCommand, ...) -> i32;
    }

    struct List(*mut IfAddrs);
    impl Drop for List {
        fn drop(&mut self) {
            // SAFETY: sole owner of the original successful getifaddrs result.
            unsafe { freeifaddrs(self.0) };
        }
    }

    fn mtu(fd: &OwnedFd, name: &str) -> Option<u32> {
        let mut req = IfReq::default();
        req.name[..name.len()].copy_from_slice(name.as_bytes());
        // SAFETY: live socket, bounded NUL-terminated name and writable ifreq.
        let rc = unsafe { ioctl(fd.as_raw_fd(), SIOCGIFMTU, &raw mut req) };
        (rc == 0 && req.mtu > 0).then_some(req.mtu as u32)
    }

    // The caller supplies a nullable sockaddr from the live getifaddrs list.
    unsafe fn ip(addr: *const u16) -> Option<IpAddr> {
        if addr.is_null() {
            return None;
        }
        // SAFETY: only inspect the family for non-IP records. In sockaddr_in
        // and sockaddr_in6 the network-order address starts at byte 4 and 8.
        unsafe {
            match *addr {
                AF_INET => Some(IpAddr::from(addr.byte_add(4).cast::<[u8; 4]>().read())),
                AF_INET6 => Some(IpAddr::from(addr.byte_add(8).cast::<[u8; 16]>().read())),
                _ => None,
            }
        }
    }

    fn prefix(address: IpAddr, mask: Option<IpAddr>) -> Option<u8> {
        let bits = match (address, mask?) {
            (IpAddr::V4(_), IpAddr::V4(m)) => u128::from(m.to_bits()) << 96,
            (IpAddr::V6(_), IpAddr::V6(m)) => m.to_bits(),
            _ => return None,
        };
        let n = bits.leading_ones();
        (n == bits.count_ones()).then_some(n as u8)
    }

    pub(super) fn list() -> io::Result<Vec<NetworkInterface>> {
        let mut first = ptr::null_mut();
        // SAFETY: writable output pointer; only take ownership on success.
        if unsafe { getifaddrs(&mut first) } != 0 {
            return Err(io::Error::last_os_error());
        }
        if first.is_null() {
            return Ok(Vec::new());
        }
        let list = List(first);
        // SAFETY: unbound SOCK_DGRAM | SOCK_CLOEXEC, used only for MTU reads.
        let fd = unsafe { socket(AF_INET.into(), 2 | 0o2000000, 0) };
        // SAFETY: a nonnegative return is a fresh descriptor owned by us.
        let fd = (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) });
        let mut interfaces = BTreeMap::new();
        let mut next = list.0.cast_const();
        // SAFETY: the guard keeps the list and its pointers alive throughout.
        while let Some(row) = unsafe { next.as_ref() } {
            next = row.next;
            if row.name.is_null() {
                continue;
            }
            // SAFETY: non-null ifa_name is a NUL-terminated string in the list.
            let Ok(name) = unsafe { CStr::from_ptr(row.name) }.to_str() else { continue };
            if name.is_empty() || name.len() >= IFNAMSIZ {
                continue;
            }
            let item = interfaces.entry(name).or_insert_with(|| NetworkInterface {
                name: name.to_owned(),
                // SAFETY: pass the exact same live C string, never a lossy name.
                index: NonZeroU32::new(unsafe { if_nametoindex(row.name) }),
                up: None,
                loopback: None,
                mtu: fd.as_ref().and_then(|fd| mtu(fd, name)),
                addresses: Vec::new(),
            });
            // Bionic can leave flags zero when the per-interface query failed.
            if row.flags != 0 || !cfg!(target_os = "android") {
                item.up = Some(row.flags & IFF_UP != 0);
                item.loopback = Some(row.flags & IFF_LOOPBACK != 0);
            }
            // SAFETY: both optional sockaddr pointers belong to the live list.
            if let Some(address) = unsafe { ip(row.addr) } {
                let entry = (address, prefix(address, unsafe { ip(row.netmask) }));
                if !item.addresses.contains(&entry) {
                    item.addresses.push(entry);
                }
            }
        }
        Ok(interfaces.into_values().collect())
    }
}
