//! Read the kernel's cached IP packet ceiling for an app-owned UDP peer.
use core::{ffi::c_void, num::NonZeroU32};
use std::{
    io,
    net::{SocketAddr, UdpSocket},
    os::fd::AsRawFd,
};

const IPPROTO_IP: i32 = 0;
const IPPROTO_IPV6: i32 = 41;
const IP_MTU: i32 = 14;
const IPV6_MTU: i32 = 24;

#[link(name = "c")]
unsafe extern "C" {
    fn getsockopt(fd: i32, level: i32, option: i32, value: *mut c_void, length: *mut u32) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UdpPathFamily {
    Ipv4,
    Ipv6,
}

/// A point-in-time IP-layer MTU for one connected app-owned socket.
/// It does not track network changes, IP headers, or delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectedUdpPathMtu {
    family: UdpPathFamily,
    ip_packet_bytes: NonZeroU32,
}

impl ConnectedUdpPathMtu {
    pub const fn family(self) -> UdpPathFamily {
        self.family
    }

    pub const fn ip_packet_bytes(self) -> NonZeroU32 {
        self.ip_packet_bytes
    }

    /// Ceiling for ordinary UDP payload assuming base IP headers only:
    /// IPv4 options and IPv6 extensions, encapsulation or a changing route
    /// can require less. IPv6 jumbograms are not included. A zero byte
    /// payload is valid; None means the headers alone exceed this MTU.
    pub fn base_header_payload_ceiling(self) -> Option<u32> {
        let (headers, protocol_maximum) = match self.family {
            UdpPathFamily::Ipv4 => (20 + 8, u16::MAX as u32 - (20 + 8)),
            UdpPathFamily::Ipv6 => (40 + 8, u16::MAX as u32 - 8),
        };
        self.ip_packet_bytes
            .get()
            .checked_sub(headers)
            .map(|n| n.min(protocol_maximum))
    }
}

/// Read IP_MTU or IPV6_MTU without sending a packet or changing a socket
/// option. Requires a connected socket. An IPv4-mapped IPv6 peer
/// uses the effective IPv4 route and base headers.
/// Serialize reconnects with this call. The kernel's cached answer is
/// advisory and can change; handle send errors independently.
pub fn connected_udp_path_mtu(socket: &UdpSocket) -> io::Result<ConnectedUdpPathMtu> {
    let (family, level, option) = match socket.peer_addr()? {
        SocketAddr::V4(_) => (UdpPathFamily::Ipv4, IPPROTO_IP, IP_MTU),
        SocketAddr::V6(peer) if peer.ip().to_ipv4_mapped().is_some() => {
            (UdpPathFamily::Ipv4, IPPROTO_IP, IP_MTU)
        }
        SocketAddr::V6(_) => (UdpPathFamily::Ipv6, IPPROTO_IPV6, IPV6_MTU),
    };
    let mut value = 0_i32;
    let mut len = size_of::<i32>() as u32;
    // SAFETY: live typed UDP socket, exact option and one writable C int
    // plus its socklen_t length. No process-global state is read.
    if unsafe {
        getsockopt(
            socket.as_raw_fd(),
            level,
            option,
            (&mut value as *mut i32).cast(),
            &mut len,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    decode_mtu(family, value, len)
}

fn decode_mtu(family: UdpPathFamily, value: i32, len: u32) -> io::Result<ConnectedUdpPathMtu> {
    if len as usize != size_of::<i32>() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid socket MTU length",
        ));
    }
    let ip_packet_bytes = u32::try_from(value)
        .ok()
        .and_then(NonZeroU32::new)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid socket MTU value"))?;
    Ok(ConnectedUdpPathMtu {
        family,
        ip_packet_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn mtu_uses_family_overhead_and_ordinary_udp_length_limits() {
        use UdpPathFamily::{Ipv4, Ipv6};
        for (family, mtu, expected) in [
            (Ipv4, 1500, Some(1472)),
            (Ipv6, 1280, Some(1232)),
            (Ipv4, 28, Some(0)),
            (Ipv6, 47, None),
            (Ipv4, 65_536, Some(65_507)),
            (Ipv6, 100_000, Some(65_527)),
        ] {
            let info = decode_mtu(family, mtu, 4).unwrap();
            assert_eq!(info.base_header_payload_ceiling(), expected);
        }
        for (val, len) in [(0, 4), (-1, 4), (1500, 0), (1500, 3), (1500, 8)] {
            assert_eq!(
                decode_mtu(Ipv4, val, len).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
    }

    #[test]
    fn connected_udp_loopback_mtu_reads_do_not_change_normal_datagrams() {
        for (endpoint, expected) in [
            ("127.0.0.1:0", UdpPathFamily::Ipv4),
            ("[::1]:0", UdpPathFamily::Ipv6),
        ] {
            let sender = UdpSocket::bind(endpoint).unwrap();
            let receiver = UdpSocket::bind(endpoint).unwrap();
            assert!(connected_udp_path_mtu(&sender).is_err());
            sender.connect(receiver.local_addr().unwrap()).unwrap();
            let mtu = connected_udp_path_mtu(&sender).unwrap();
            assert_eq!(mtu.family(), expected);
            assert!(mtu
                .base_header_payload_ceiling()
                .is_some_and(|limit| limit >= 3));
            receiver
                .set_read_timeout(Some(Duration::from_millis(200)))
                .unwrap();
            assert_eq!(sender.send(b"mtu").unwrap(), 3);
            let mut result = [0; 3];
            assert_eq!(receiver.recv(&mut result).unwrap(), 3);
            assert_eq!(&result, b"mtu");
            assert_eq!(connected_udp_path_mtu(&sender).unwrap(), mtu);
            let batched = super::super::ConnectedUdpBatchSender::new(sender).unwrap();
            assert_eq!(batched.path_mtu().unwrap(), mtu);
        }
    }

    #[test]
    fn dual_stack_mapped_peer_uses_the_effective_ipv4_route_and_payload_budget() {
        let native_peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let native = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mapped = UdpSocket::bind("[::ffff:127.0.0.1]:0").unwrap();
        let peer = native_peer.local_addr().unwrap();
        let mapped_peer = std::net::SocketAddrV6::new(
            std::net::Ipv4Addr::LOCALHOST.to_ipv6_mapped(),
            peer.port(),
            0,
            0,
        );
        native.connect(peer).unwrap();
        mapped.connect(mapped_peer).unwrap();
        assert!(
            matches!(mapped.peer_addr().unwrap(), SocketAddr::V6(addr) if addr.ip().to_ipv4_mapped().is_some())
        );
        let native_mtu = connected_udp_path_mtu(&native).unwrap();
        let mapped_mtu = connected_udp_path_mtu(&mapped).unwrap();
        assert_eq!(mapped_mtu.family(), UdpPathFamily::Ipv4);
        assert_eq!(mapped_mtu, native_mtu);
        native_peer
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        assert_eq!(mapped.send(b"v4").unwrap(), 2);
        let mut result = [0; 2];
        assert_eq!(native_peer.recv(&mut result).unwrap(), 2);
        assert_eq!(&result, b"v4");
    }
}
