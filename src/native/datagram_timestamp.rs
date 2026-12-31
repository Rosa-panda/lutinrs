//! Bounded native datagram I/O for an application-owned, connected UDP socket.
use core::{ffi::c_void, mem::size_of, ptr};
use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    os::fd::{AsFd, AsRawFd, BorrowedFd},
};

#[path = "tcp_inq.rs"]
mod tcp_inq;
pub use tcp_inq::{TcpInqRead, TcpInqReader, TcpInqWait, TcpReceiveQueueHint, MAX_TCP_INQ_READ_VECTORS};
#[path = "udp_error_queue.rs"]
mod udp_error_queue;
pub use udp_error_queue::{Ipv4UdpErrorOrigin, Ipv4UdpErrorQueue, Ipv4UdpExtendedError, Ipv6UdpErrorOrigin, Ipv6UdpErrorQueue, Ipv6UdpExtendedError};

const SOL_SOCKET: i32 = 1;
const SO_RCVBUF: i32 = 8;
const SO_TIMESTAMPNS_NEW: i32 = 64;
const SO_RXQ_OVFL: i32 = 40;
const IPPROTO_UDP: i32 = 17;
const IPPROTO_IP: i32 = 0;
const IP_TOS: i32 = 1;
const IP_TTL: i32 = 2;
const IP_PKTINFO: i32 = 8;
const IP_RECVTTL: i32 = 12;
const IP_RECVTOS: i32 = 13;
const IPPROTO_IPV6: i32 = 41;
const IPV6_RECVPKTINFO: i32 = 49;
const IPV6_PKTINFO: i32 = 50;
const IPV6_RECVHOPLIMIT: i32 = 51;
const IPV6_HOPLIMIT: i32 = 52;
const IPV6_RECVTCLASS: i32 = 66;
const IPV6_TCLASS: i32 = 67;
const UDP_SEGMENT: i32 = 103;
const UDP_GRO: i32 = 104;
const ENOPROTOOPT: i32 = 92;
const MSG_PEEK: i32 = 2;
const MSG_CTRUNC: i32 = 8;
const MSG_TRUNC: i32 = 0x20;
const MSG_DONTWAIT: i32 = 0x40;
const CMSG_HEADER: usize = size_of::<usize>() + 8;
// Fit timestamp, queue drops, packet info, hop limit and traffic class:
// 108 bytes on ILP32, 144 on LP64. Align to the native CMSG word.
const CONTROL_WORDS: usize = if usize::BITS == 32 { 28 } else { 18 };
/// Maximum number of datagrams drained by one bounded native batch.
pub const MAX_TIMESTAMPED_DATAGRAM_BATCH: usize = 8;

#[derive(Clone, Copy)]
#[repr(C)]
struct Iovec {
    base: *mut c_void,
    len: usize,
}
#[derive(Clone, Copy)]
#[repr(C)]
struct Message {
    name: *mut c_void,
    name_len: u32,
    iov: *mut Iovec,
    iov_len: usize,
    ancillary: *mut c_void,
    ancillary_len: usize,
    flags: i32,
}
#[derive(Clone, Copy)]
#[repr(C)]
struct MultiMessage {
    message: Message,
    transferred: u32,
}
impl Message {
    const EMPTY: Self = Self {
        name: ptr::null_mut(),
        name_len: 0,
        iov: ptr::null_mut(),
        iov_len: 0,
        ancillary: ptr::null_mut(),
        ancillary_len: 0,
        flags: 0,
    };
}
const _: () = {
    let word = size_of::<usize>();
    assert!(size_of::<Iovec>() == 2 * word);
    assert!(size_of::<Message>() == 7 * word);
    assert!(size_of::<MultiMessage>() == 8 * word);
    assert!(core::mem::offset_of!(MultiMessage, transferred) == 7 * word);
    assert!(core::mem::offset_of!(Message, iov) == 2 * word);
    assert!(core::mem::offset_of!(Message, ancillary) == 4 * word);
    assert!(core::mem::offset_of!(Message, flags) == 6 * word);
};

#[link(name = "c")]
unsafe extern "C" {
    fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
    fn getsockopt(fd: i32, level: i32, option: i32, value: *mut c_void, length: *mut u32) -> i32;
    fn sendmmsg(fd: i32, messages: *const MultiMessage, count: u32, flags: i32) -> i32;
    fn sendmsg(fd: i32, message: *const Message, flags: i32) -> isize;
    fn recvmsg(fd: i32, message: *mut Message, flags: i32) -> isize;
    fn recv(fd: i32, buffer: *mut c_void, size: usize, flags: i32) -> isize;
    // Only a null timeout is used: no platform time_t layout is assumed.
    fn recvmmsg(
        fd: i32,
        messages: *mut MultiMessage,
        count: u32,
        flags: i32,
        timeout: *mut c_void,
    ) -> i32;
}

/// Observe the full payload length of the next datagram on an app-owned
/// UDP socket. None means no packet was immediately available, distinct
/// from Some(0), a queued zero-byte datagram. Does not consume the packet,
/// return the sender address, allocate, or change the socket's mode.
/// The result is a hint if another receiver uses this socket concurrently.
/// On sockets explicitly configured with UDP_GRO this is the aggregate
/// kernel record length, not the size of one constituent datagram.
pub fn next_udp_datagram_size(socket: &UdpSocket) -> io::Result<Option<usize>> {
    let mut byte = 0_u8;
    // SAFETY: Linux/Bionic will write at most this one-byte buffer.
    // MSG_TRUNC supplies the complete UDP payload length as a return
    // value, MSG_PEEK keeps the record queued, and DONTWAIT is per call.
    let result = unsafe {
        recv(
            socket.as_raw_fd(),
            (&mut byte as *mut u8).cast(),
            1,
            MSG_PEEK | MSG_TRUNC | MSG_DONTWAIT,
        )
    };
    if result >= 0 {
        return Ok(Some(result as usize));
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(error)
    }
}

/// Software ingress timestamp in the kernel's realtime clock domain. It
/// can step when wall time is adjusted; do not use as a media or boot clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatagramRealtime {
    pub seconds: i64,
    pub nanoseconds: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatagramStamp {
    Realtime(DatagramRealtime),
    Absent,
    TruncatedControl,
    InvalidControl,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatagramQueueDrops {
    /// Cumulative kernel receive-queue count carried by this datagram.
    /// This is a wrapping u32, not a delta or network loss estimate.
    Cumulative(u32),
    /// No count record: not equivalent to zero known drops.
    Absent,
    TruncatedControl,
    InvalidControl,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceivedDatagram {
    /// Bytes written into the caller-supplied buffer.
    pub copied: usize,
    /// The native stack discarded the remainder of this datagram.
    pub payload_truncated: bool,
    pub stamp: DatagramStamp,
    pub queue_drops: DatagramQueueDrops,
}

/// Kernel IPv4 ingress metadata for this app socket's own received packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ipv4PacketInfo {
    /// Ingress interface index in the app socket's network namespace.
    pub interface_index: core::num::NonZeroU32,
    pub local_address: Ipv4Addr,
    pub header_destination: Ipv4Addr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ipv4DatagramIngress {
    Present(Ipv4PacketInfo),
    Absent,
    TruncatedControl,
    InvalidControl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceivedIpv4Datagram {
    pub datagram: ReceivedDatagram,
    pub ingress: Ipv4DatagramIngress,
}

/// IPv6 ingress metadata for one datagram addressed to this socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ipv6PacketInfo {
    pub interface_index: core::num::NonZeroU32,
    pub header_destination: Ipv6Addr,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ipv6DatagramIngress {
    Present(Ipv6PacketInfo),
    Absent,
    TruncatedControl,
    InvalidControl,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceivedIpv6Datagram {
    pub datagram: ReceivedDatagram,
    pub ingress: Ipv6DatagramIngress,
}

/// The two Explicit Congestion Notification bits from one received packet.
/// This is a wire observation, not a local congestion estimate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DatagramEcn {
    NotEct,
    Ect1,
    Ect0,
    CongestionExperienced,
}

/// Optional IPv4 Type of Service or IPv6 Traffic Class octet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DatagramTrafficClass {
    Absent,
    Ipv4(u8),
    Ipv6(u8),
    TruncatedControl,
    InvalidControl,
}

impl DatagramTrafficClass {
    pub const fn octet(self) -> Option<u8> {
        match self {
            Self::Ipv4(raw) | Self::Ipv6(raw) => Some(raw),
            _ => None,
        }
    }

    /// Raw six-bit differentiated services codepoint, without classification.
    pub const fn dscp(self) -> Option<u8> {
        match self.octet() {
            Some(raw) => Some(raw >> 2),
            None => None,
        }
    }

    pub const fn ecn(self) -> Option<DatagramEcn> {
        match self.octet() {
            Some(raw) => Some(match raw & 3 {
                0 => DatagramEcn::NotEct,
                1 => DatagramEcn::Ect1,
                2 => DatagramEcn::Ect0,
                _ => DatagramEcn::CongestionExperienced,
            }),
            None => None,
        }
    }
}

/// The delivered payload receipt and the traffic class of that same datagram.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReceivedTrafficDatagram {
    pub datagram: ReceivedDatagram,
    pub traffic_class: DatagramTrafficClass,
}

/// Network-header TTL or hop limit delivered with one app UDP datagram.
/// This is the field received from the kernel, not a count of network hops.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DatagramHopLimit {
    Absent,
    Ipv4Ttl(u8),
    Ipv6HopLimit(u8),
    TruncatedControl,
    InvalidControl,
}

/// Original payload receipt and optional hop limit from the same receive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReceivedHopDatagram {
    pub datagram: ReceivedDatagram,
    pub hop_limit: DatagramHopLimit,
}

/// Destination and interface of a native IPv4 or IPv6 datagram.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DatagramPacketInfo {
    Absent,
    Ipv4(Ipv4PacketInfo),
    Ipv6(Ipv6PacketInfo),
    TruncatedControl,
    InvalidControl,
}

/// Delivery and network-header metadata of the same consumed datagram.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReceivedIpDatagram {
    pub datagram: ReceivedDatagram,
    pub packet_info: DatagramPacketInfo,
    pub hop_limit: DatagramHopLimit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatagramBatchWait {
    /// Number of datagrams, not bytes. An empty datagram counts as one.
    Received(core::num::NonZeroUsize),
    TimedOut,
    Cancelled,
    /// The socket reported an error condition (POLLERR/POLLHUP) but neither
    /// a datagram nor a pending socket error could be received. On a socket
    /// with `IP_RECVERR`/`IPV6_RECVERR` enabled (for example one returned by
    /// `Ipv4UdpErrorQueue::into_socket`) this means extended errors are
    /// queued: Linux keeps reporting POLLERR until they are read. Drain them
    /// with `Ipv4UdpErrorQueue::try_take` / `Ipv6UdpErrorQueue::try_take`
    /// on an alias of the same socket before waiting again; otherwise every
    /// wait returns this immediately instead of spinning until its timeout.
    /// No datagram was consumed and reports and buffers are unchanged.
    ErrorQueuePending,
}

/// One application-owned, already-connected UDP socket with software
/// ingress timestamps. Construction only sets a socket option; nothing is
/// transmitted unless the application explicitly supplies a send batch.
pub struct TimestampedUdp(UdpSocket);
impl TimestampedUdp {
    /// Opt in on a socket already connected by the application. The option
    /// applies to its native descriptor and any duplicated aliases, which
    /// must not concurrently reconfigure or receive from this socket.
    /// A socket with UDP_GRO already enabled is rejected without changing
    /// its options: aggregated records would break the per-datagram API.
    /// Do not enable UDP_GRO through duplicated aliases afterwards.
    /// No fallback to the legacy 32-bit timestamp layout is attempted.
    pub fn new(socket: UdpSocket) -> Result<Self, (UdpSocket, io::Error)> {
        if let Err(error) = socket.peer_addr() {
            return Err((socket, error));
        }
        if let Err(error) = require_individual_udp_records(&socket) {
            return Err((socket, error));
        }
        if let Err(error) = set_socket_int(&socket, SO_TIMESTAMPNS_NEW, 1) {
            return Err((socket, error));
        }
        Ok(Self(socket))
    }

    /// Read the same socket's cached path MTU without changing its timestamp or queue options.
    pub fn path_mtu(&self) -> io::Result<super::ConnectedUdpPathMtu> {
        super::connected_udp_path_mtu(&self.0)
    }

    /// Opt in to kernel SO_RXQ_OVFL records on this socket. Changing this
    /// option does not read, drain, resize, or otherwise alter its queue.
    pub fn enable_queue_drop_count(&mut self) -> io::Result<()> {
        set_socket_int(&self.0, SO_RXQ_OVFL, 1)
    }

    /// Send a bounded batch through this very same connected UDP socket.
    /// Receive timestamping stays enabled, with no clone or extra descriptor.
    /// See [ConnectedUdpBatchSender::try_send_batch] for prefix semantics.
    pub fn try_send_batch(&mut self, datagrams: &[DatagramParts<'_>]) -> io::Result<usize> {
        send_connected_batch(&self.0, datagrams)
    }

    /// Wait for one app-owned writable opportunity before offering the batch.
    /// A ready cancellation wins without sending or consuming the signal.
    /// Use a positive timeout only off the UI thread.
    #[cfg(any(target_os = "android", test))]
    pub fn wait_send_batch(
        &mut self, datagrams: &[DatagramParts<'_>], timeout: std::time::Duration,
        cancellation: &super::NativeEventCounter,
    ) -> io::Result<DatagramSendWait> {
        wait_send_connected_batch(&self.0, datagrams, timeout, cancellation)
    }

    /// Read Linux's effective receive-memory accounting limit for this UDP
    /// descriptor. It includes kernel overhead; it is not a UDP payload
    /// capacity, queue depth, or permission to send a larger datagram.
    pub fn receive_buffer_limit(&self) -> io::Result<core::num::NonZeroU32> {
        let raw = read_integer_option(&self.0, SOL_SOCKET, SO_RCVBUF)?;
        u32::try_from(raw).ok().and_then(core::num::NonZeroU32::new).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "non-positive UDP receive buffer limit")
        })
    }

    /// Request a new receive-buffer size using normal SO_RCVBUF policy.
    /// The kernel can clamp the request and return a different accounting
    /// limit through `receive_buffer_limit`. No privileged force option
    /// is used, and no receive data is copied or read by this method.
    pub fn request_receive_buffer(&mut self, bytes: core::num::NonZeroU32) -> io::Result<()> {
        let requested = i32::try_from(bytes.get()).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "UDP receive buffer request exceeds native int")
        })?;
        set_integer_option(&self.0, SOL_SOCKET, SO_RCVBUF, requested)
    }

    /// Nonblocking for this receive only. None means there is no ready
    /// datagram, not that the app received an empty valid datagram.
    /// MSG_TRUNC and MSG_CTRUNC remain independent observations.
    pub fn try_receive(&mut self, dest: &mut [u8]) -> io::Result<Option<ReceivedDatagram>> {
        self.receive_one(dest, |report, _, _| report)
    }

    /// Opt in to IPv4 ingress interface/address metadata on an existing
    /// app-owned IPv4 socket. Does not bind an interface, change a route,
    /// or read traffic from any other socket. Does not support mapped IPv6.
    pub fn enable_ipv4_packet_info(&mut self) -> io::Result<()> {
        if !self.0.local_addr()?.is_ipv4() || !self.0.peer_addr()?.is_ipv4() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "IPv4 packet info requires an IPv4 socket"));
        }
        set_integer_option(&self.0, IPPROTO_IP, IP_PKTINFO, 1)
    }

    /// Receive one record and classify its own optional IPv4 packet info.
    /// Payload, timestamp, and drop count retain ordinary receive semantics.
    /// Absence is distinct from truncated or invalid control metadata.
    pub fn try_receive_with_ipv4_info(&mut self, dest: &mut [u8]) -> io::Result<Option<ReceivedIpv4Datagram>> {
        self.receive_one(dest, |datagram, message, ancillary| {
            let ingress = if message.flags & MSG_CTRUNC != 0 {
                Ipv4DatagramIngress::TruncatedControl
            } else {
                // SAFETY: receive_one validated the native length against
                // this live, initialized buffer before invoking the closure.
                let bytes = unsafe {
                    core::slice::from_raw_parts(ancillary.as_ptr().cast(), message.ancillary_len)
                };
                parse_ipv4_ingress(bytes)
            };
            ReceivedIpv4Datagram { datagram, ingress }
        })
    }

    /// Opt in to native IPv6 packet destination/interface reports.
    /// Excludes IPv4-mapped peers. Does not bind to an interface or
    /// reconfigure this connection's route.
    pub fn enable_ipv6_packet_info(&mut self) -> io::Result<()> {
        let native_ipv6 = |address| matches!(address, SocketAddr::V6(v6) if v6.ip().to_ipv4_mapped().is_none());
        if !native_ipv6(self.0.local_addr()?) || !native_ipv6(self.0.peer_addr()?) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "IPv6 packet info requires a native IPv6 socket"));
        }
        set_integer_option(&self.0, IPPROTO_IPV6, IPV6_RECVPKTINFO, 1)
    }

    /// Receive one record with its optional IPv6 ingress metadata.
    pub fn try_receive_with_ipv6_info(&mut self, dest: &mut [u8]) -> io::Result<Option<ReceivedIpv6Datagram>> {
        self.receive_one(dest, |datagram, message, ancillary| {
            let ingress = if message.flags & MSG_CTRUNC != 0 {
                Ipv6DatagramIngress::TruncatedControl
            } else {
                // SAFETY: receive_one validated this initialized native slice.
                let bytes = unsafe {
                    core::slice::from_raw_parts(ancillary.as_ptr().cast(), message.ancillary_len)
                };
                parse_ipv6_ingress(bytes)
            };
            ReceivedIpv6Datagram { datagram, ingress }
        })
    }

    /// Opt in to the inbound IPv4 TTL or native IPv6 hop-limit report.
    /// Does not change the outgoing TTL, route, or packet filtering.
    /// Rejects mixed and IPv4-mapped addresses before changing options.
    pub fn enable_hop_limit(&mut self) -> io::Result<()> {
        let native_ipv6 = |addr: SocketAddr| match addr {
            SocketAddr::V6(addr) => addr.ip().to_ipv4_mapped().is_none(),
            SocketAddr::V4(_) => false,
        };
        let local = self.0.local_addr()?;
        let peer = self.0.peer_addr()?;
        if local.is_ipv4() && peer.is_ipv4() {
            set_integer_option(&self.0, IPPROTO_IP, IP_RECVTTL, 1)
        } else if native_ipv6(local) && native_ipv6(peer) {
            set_integer_option(&self.0, IPPROTO_IPV6, IPV6_RECVHOPLIMIT, 1)
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "hop-limit reporting requires native IPv4 or native IPv6",
            ))
        }
    }

    /// Receive one datagram and decode its optional hop limit. An invalid or
    /// truncated control message does not discard the already copied payload.
    pub fn try_receive_with_hop_limit(
        &mut self,
        dest: &mut [u8],
    ) -> io::Result<Option<ReceivedHopDatagram>> {
        self.receive_one(dest, |datagram, message, ancillary| {
            let hop_limit = if message.flags & MSG_CTRUNC != 0 {
                DatagramHopLimit::TruncatedControl
            } else {
                // SAFETY: receive_one validated the length in this initialized buffer.
                let bytes = unsafe {
                    core::slice::from_raw_parts(ancillary.as_ptr().cast(), message.ancillary_len)
                };
                parse_hop_limit(bytes)
            };
            ReceivedHopDatagram { datagram, hop_limit }
        })
    }

    /// Opt in to the traffic-class report for native IPv4 or native IPv6.
    /// Does not change any packet's outgoing marking, route, or queue policy.
    /// Rejects mixed or IPv4-mapped addresses before an option change.
    pub fn enable_traffic_class(&mut self) -> io::Result<()> {
        let local = self.0.local_addr()?;
        let peer = self.0.peer_addr()?;
        match (local, peer) {
            (SocketAddr::V4(_), SocketAddr::V4(_)) =>
                set_integer_option(&self.0, IPPROTO_IP, IP_RECVTOS, 1),
            (SocketAddr::V6(local), SocketAddr::V6(peer))
                if local.ip().to_ipv4_mapped().is_none() && peer.ip().to_ipv4_mapped().is_none() =>
                set_integer_option(&self.0, IPPROTO_IPV6, IPV6_RECVTCLASS, 1),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "traffic-class reporting requires native IPv4 or native IPv6",
            )),
        }
    }

    /// Read one datagram and the optional traffic-class octet. Missing or
    /// invalid control does not discard the already copied payload.
    pub fn try_receive_with_traffic_class(
        &mut self,
        dest: &mut [u8],
    ) -> io::Result<Option<ReceivedTrafficDatagram>> {
        self.receive_one(dest, |datagram, message, ancillary| {
            let traffic_class = if message.flags & MSG_CTRUNC != 0 {
                DatagramTrafficClass::TruncatedControl
            } else {
                // SAFETY: receive_one validated this initialized byte range.
                let bytes = unsafe {
                    core::slice::from_raw_parts(ancillary.as_ptr().cast(), message.ancillary_len)
                };
                parse_traffic_class(bytes)
            };
            ReceivedTrafficDatagram { datagram, traffic_class }
        })
    }

    fn receive_one<T>(
        &mut self,
        dest: &mut [u8],
        finish: impl FnOnce(ReceivedDatagram, &Message, &[usize; CONTROL_WORDS]) -> T,
    ) -> io::Result<Option<T>> {
        // A word-aligned, zero-initialized ancillary area: native padding
        // is never interpreted as a timestamp or exposed to callers.
        let mut ancillary = [0_usize; CONTROL_WORDS];
        let mut iov = Iovec {
            base: dest.as_mut_ptr().cast(),
            len: dest.len(),
        };
        let mut message = Message {
            name: ptr::null_mut(),
            name_len: 0,
            iov: &mut iov,
            iov_len: 1,
            ancillary: ancillary.as_mut_ptr().cast(),
            ancillary_len: size_of_val(&ancillary),
            flags: 0,
        };
        // SAFETY: exact native live layout and bounded current buffers.
        // MSG_DONTWAIT does not turn the app's descriptor nonblocking.
        let count = unsafe { recvmsg(self.0.as_raw_fd(), &mut message, MSG_DONTWAIT) };
        if count < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::WouldBlock {
                Ok(None)
            } else {
                Err(error)
            };
        }
        let report = decode_datagram(count as usize, dest.len(), &message, &ancillary)?;
        Ok(Some(finish(report, &message, &ancillary)))
    }

    /// Drain at most eight already-ready datagrams with one native
    /// receive call. A valid request clears reports first; only the
    /// returned prefix is filled. Each datagram keeps its own original
    /// payload and ancillary truncation observations.
    pub fn try_receive_batch(
        &mut self,
        buffers: &mut [&mut [u8]],
        reports: &mut [Option<ReceivedDatagram>],
    ) -> io::Result<usize> {
        Self::check_batch_shape(buffers.len(), reports.len())?;
        reports.fill(None);
        self.receive_ready_batch(buffers, reports, |receipt, _, _| receipt)
    }

    /// Drain at most eight datagrams into caller buffers with one
    /// `recvmmsg`, preserving separate destination, hop-limit, and timestamp
    /// reports. Enable the relevant packet-info and hop-limit options
    /// separately before receiving. Absent metadata does not make the
    /// payload invalid. A valid request clears reports even on WouldBlock.
    pub fn try_receive_ip_batch(
        &mut self,
        buffers: &mut [&mut [u8]],
        reports: &mut [Option<ReceivedIpDatagram>],
    ) -> io::Result<usize> {
        Self::check_batch_shape(buffers.len(), reports.len())?;
        reports.fill(None);
        self.receive_ready_batch(buffers, reports, decode_ip_metadata)
    }

    /// Wait off the UI thread for one bounded receive batch. Cancellation
    /// wins if both descriptors report readiness in the same poll; it
    /// consumes neither. Timeout and cancellation preserve reports and
    /// payload buffers even after a spurious readiness wake. Successful
    /// batches update reports exactly as try_receive_batch does.
    /// A pending socket error (for example `ConnectionRefused` after an
    /// ICMP port-unreachable on a socket without `IP_RECVERR`) is returned
    /// as `Err` once and clears. With `IP_RECVERR`/`IPV6_RECVERR` enabled,
    /// queued extended errors end the wait as `ErrorQueuePending`.
    #[cfg(any(target_os = "android", test))]
    pub fn wait_receive_batch(
        &mut self,
        buffers: &mut [&mut [u8]],
        reports: &mut [Option<ReceivedDatagram>],
        timeout: std::time::Duration,
        cancel: &super::NativeEventCounter,
    ) -> io::Result<DatagramBatchWait> {
        self.wait_batch(buffers, reports, timeout, cancel, |receipt, _, _| receipt)
    }

    /// Wait for one bounded IP-metadata batch without consuming queued
    /// datagrams or changing reports on timeout or simultaneous cancellation.
    /// A ready batch has the same per-slot metadata as `try_receive_ip_batch`.
    /// Use a worker thread and clear cancellation explicitly before resuming.
    #[cfg(any(target_os = "android", test))]
    pub fn wait_receive_ip_batch(
        &mut self,
        buffers: &mut [&mut [u8]],
        reports: &mut [Option<ReceivedIpDatagram>],
        timeout: std::time::Duration,
        cancel: &super::NativeEventCounter,
    ) -> io::Result<DatagramBatchWait> {
        self.wait_batch(buffers, reports, timeout, cancel, decode_ip_metadata)
    }

    #[cfg(any(target_os = "android", test))]
    fn wait_batch<T: Copy>(
        &mut self,
        buffers: &mut [&mut [u8]],
        reports: &mut [Option<T>],
        timeout: std::time::Duration,
        cancel: &super::NativeEventCounter,
        finish: impl Fn(ReceivedDatagram, &Message, &[usize; CONTROL_WORDS]) -> T,
    ) -> io::Result<DatagramBatchWait> {
        use super::fence_wait::{read_or_cancel_flagged_once, wait_until_ready, CancellableReadiness};
        Self::check_batch_shape(buffers.len(), reports.len())?;
        let cancellation = cancel.borrowed_poll_fd();
        let mut outcome = DatagramBatchWait::TimedOut;
        wait_until_ready(timeout, std::time::Instant::now, |millis| {
            outcome = match read_or_cancel_flagged_once(self.as_fd(), cancellation, millis)? {
                (CancellableReadiness::Pending, _) => return Ok(false),
                (CancellableReadiness::Cancelled, _) => DatagramBatchWait::Cancelled,
                (CancellableReadiness::Ready, error_condition) => {
                    let count = self.receive_ready_batch(buffers, reports, &finish)?;
                    match core::num::NonZeroUsize::new(count) {
                        Some(nonzero) => DatagramBatchWait::Received(nonzero),
                        // POLLERR/POLLHUP persists while an extended-error
                        // queue is non-empty and ordinary receives report
                        // EAGAIN; polling again would return at once and
                        // spin until the timeout.
                        None if error_condition => DatagramBatchWait::ErrorQueuePending,
                        // Spurious readable wake: keep waiting.
                        None => return Ok(false),
                    }
                }
            };
            Ok(true)
        })?;
        Ok(outcome)
    }

    fn check_batch_shape(count: usize, reports: usize) -> io::Result<()> {
        if count == 0 || count > MAX_TIMESTAMPED_DATAGRAM_BATCH || reports != count {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected one to eight buffers and matching reports",
            ));
        }
        Ok(())
    }

    fn receive_ready_batch<T: Copy>(
        &mut self,
        buffers: &mut [&mut [u8]],
        reports: &mut [Option<T>],
        finish: impl Fn(ReceivedDatagram, &Message, &[usize; CONTROL_WORDS]) -> T,
    ) -> io::Result<usize> {
        let count = buffers.len();
        let mut vectors = [Iovec {
            base: ptr::null_mut(),
            len: 0,
        }; MAX_TIMESTAMPED_DATAGRAM_BATCH];
        let mut controls = [[0_usize; CONTROL_WORDS]; MAX_TIMESTAMPED_DATAGRAM_BATCH];
        let mut batch = [MultiMessage {
            message: Message::EMPTY,
            transferred: 0,
        }; MAX_TIMESTAMPED_DATAGRAM_BATCH];
        for (i, buffer) in buffers.iter_mut().enumerate() {
            vectors[i] = Iovec {
                base: buffer.as_mut_ptr().cast(),
                len: buffer.len(),
            };
            batch[i].message = Message {
                iov: &mut vectors[i],
                iov_len: 1,
                ancillary: controls[i].as_mut_ptr().cast(),
                ancillary_len: size_of_val(&controls[i]),
                ..Message::EMPTY
            };
        }
        // SAFETY: each disjoint caller buffer and each distinct stack
        // control area remains live through this exact native ABI. A null
        // timeout and MSG_DONTWAIT forbid waiting for additional packets.
        let received = unsafe {
            recvmmsg(
                self.0.as_raw_fd(),
                batch.as_mut_ptr(),
                count as u32,
                MSG_DONTWAIT,
                ptr::null_mut(),
            )
        };
        if received < 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::WouldBlock {
                Ok(0)
            } else {
                Err(error)
            };
        }
        let received = received as usize;
        if received > count {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "native datagram batch count exceeded request",
            ));
        }
        let mut decoded = [None; MAX_TIMESTAMPED_DATAGRAM_BATCH];
        for i in 0..received {
            let message = &batch[i].message;
            let receipt = decode_datagram(
                batch[i].transferred as usize,
                buffers[i].len(),
                message,
                &controls[i],
            )?;
            decoded[i] = Some(finish(receipt, message, &controls[i]));
        }
        if received != 0 {
            reports.copy_from_slice(&decoded[..count]);
        }
        Ok(received)
    }
}
impl AsFd for TimestampedUdp {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

/// Maximum number of messages per native send, independent of socket buffer size.
pub const MAX_CONNECTED_DATAGRAM_SEND_BATCH: usize = 8;

/// Outcome of an app-owned connected datagram send wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatagramSendWait {
    /// Exactly this prefix was accepted by the kernel, not delivered.
    Accepted(core::num::NonZeroUsize),
    /// Readiness was observed but no datagram was accepted. The caller
    /// decides whether to wait again; this method does not busy-retry.
    WouldBlock,
    TimedOut,
    Cancelled,
}

/// A single UDP datagram assembled by the OS from two borrowed slices.
/// Two empty slices request a valid zero-length datagram.
#[derive(Debug, Clone, Copy)]
pub struct DatagramParts<'a> {
    pub header: &'a [u8],
    pub payload: &'a [u8],
}

/// Send only to the peer of an application-owned, already-connected socket.
pub struct ConnectedUdpBatchSender(UdpSocket);

impl ConnectedUdpBatchSender {
    /// On failure returns the original socket. The wrapper does not connect,
    /// change the socket's flags, capture traffic, or choose destinations.
    pub fn new(socket: UdpSocket) -> Result<Self, (UdpSocket, io::Error)> {
        if let Err(error) = socket.peer_addr() {
            return Err((socket, error));
        }
        Ok(Self(socket))
    }

    /// Read the cached path MTU for this sender's existing connection.
    pub fn path_mtu(&self) -> io::Result<super::ConnectedUdpPathMtu> {
        super::connected_udp_path_mtu(&self.0)
    }

    /// Offer one to eight datagrams to the kernel with one nonblocking call.
    ///
    /// A success value is the accepted prefix (not remote delivery); offer
    /// only the remaining suffix after partial progress. Zero means the
    /// socket would block. A later error may be masked by a nonempty prefix.
    /// Do not configure duplicated aliases (e.g. UDP cork/GSO) concurrently
    /// or otherwise use settings that change datagram boundaries.
    pub fn try_send_batch(&mut self, datagrams: &[DatagramParts<'_>]) -> io::Result<usize> {
        send_connected_batch(&self.0, datagrams)
    }

    /// Wait for one app-owned writable opportunity before offering the batch.
    /// A ready cancellation wins without sending or consuming the signal.
    /// Use a positive timeout only off the UI thread.
    #[cfg(any(target_os = "android", test))]
    pub fn wait_send_batch(
        &mut self, datagrams: &[DatagramParts<'_>], timeout: std::time::Duration,
        cancellation: &super::NativeEventCounter,
    ) -> io::Result<DatagramSendWait> {
        wait_send_connected_batch(&self.0, datagrams, timeout, cancellation)
    }

    /// Offer a contiguous payload as two to eight separate connected UDP
    /// datagrams via a single per-message UDP_SEGMENT control record.
    /// Only the last datagram may be shorter than `segment_bytes`. Success
    /// counts the kernel-accepted datagrams, not delivery or NIC offload.
    /// None means WouldBlock. There is no implicit retry or software
    /// fallback. Does not configure segmentation on the socket.
    ///
    /// The caller must exclude socket aliases that connect elsewhere,
    /// enable corking, or change datagram boundaries. Each segment must
    /// fit the path's datagram size; the kernel reports unsupported
    /// segmentation and path errors without changing the fallback policy.
    pub fn try_send_segmented(
        &mut self,
        payload: &[u8],
        segment_bytes: core::num::NonZeroU16,
    ) -> io::Result<Option<core::num::NonZeroUsize>> {
        send_connected_segments(&self.0, payload, segment_bytes)
    }

    /// Offer two to eight already partitioned app datagrams through
    /// the same UDP_SEGMENT operation, without joining their buffers.
    /// Header plus payload lengths must match the first datagram except
    /// for a possibly shorter nonempty final datagram. On kernel refusal
    /// the caller can explicitly use `try_send_batch` on the same slices.
    /// No retry or per-socket configuration change occurs here.
    pub fn try_send_segmented_batch(
        &mut self,
        datagrams: &[DatagramParts<'_>],
    ) -> io::Result<Option<core::num::NonZeroUsize>> {
        let (segment, total) = segmented_batch_layout(datagrams)?;
        send_segmented_batch_prechecked(&self.0, datagrams, segment, total)
    }

    /// Wait for the first writable opportunity for a segmented batch.
    /// Cancellation wins over simultaneously ready output and does not
    /// consume the event counter. Shape is validated before polling.
    /// A WouldBlock after readiness returns immediately. Use a positive
    /// timeout only off the UI thread.
    #[cfg(any(target_os = "android", test))]
    pub fn wait_send_segmented_batch(
        &mut self, datagrams: &[DatagramParts<'_>], timeout: std::time::Duration,
        cancellation: &super::NativeEventCounter,
    ) -> io::Result<DatagramSendWait> {
        let (segment, total) = segmented_batch_layout(datagrams)?;
        wait_connected_writable(&self.0, timeout, cancellation, || {
            send_segmented_batch_prechecked(&self.0, datagrams, segment, total)
        })
    }
}

impl AsFd for ConnectedUdpBatchSender {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

fn send_connected_segments(
    socket: &UdpSocket,
    payload: &[u8],
    segment_bytes: core::num::NonZeroU16,
) -> io::Result<Option<core::num::NonZeroUsize>> {
    let count = payload.len().div_ceil(usize::from(segment_bytes.get()));
    if payload.len() > 65_507 || !(2..=8).contains(&count) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected two to eight bounded UDP segments"));
    }
    let mut iov = [Iovec { base: payload.as_ptr().cast_mut().cast(), len: payload.len() }];
    send_segmented_message(socket, &mut iov, payload.len(), segment_bytes, count)
}

fn send_segmented_batch_prechecked(
    socket: &UdpSocket,
    datagrams: &[DatagramParts<'_>],
    segment: core::num::NonZeroU16,
    total: usize,
) -> io::Result<Option<core::num::NonZeroUsize>> {
    let empty = Iovec { base: ptr::null_mut(), len: 0 };
    let mut iov = [empty; 2 * MAX_CONNECTED_DATAGRAM_SEND_BATCH];
    for (parts, packet) in iov.as_chunks_mut::<2>().0.iter_mut().zip(datagrams) {
        parts[0] = Iovec { base: packet.header.as_ptr().cast_mut().cast(), len: packet.header.len() };
        parts[1] = Iovec { base: packet.payload.as_ptr().cast_mut().cast(), len: packet.payload.len() };
    }
    send_segmented_message(socket, &mut iov[..2 * datagrams.len()], total, segment, datagrams.len())
}

fn segmented_batch_layout(datagrams: &[DatagramParts<'_>]) -> io::Result<(core::num::NonZeroU16, usize)> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "invalid segmented datagram layout");
    if !(2..=8).contains(&datagrams.len()) {
        return Err(invalid());
    }
    let length = |packet: &DatagramParts<'_>| packet.header.len().checked_add(packet.payload.len()).ok_or_else(invalid);
    let first = length(&datagrams[0])?;
    let segment = u16::try_from(first).ok().and_then(core::num::NonZeroU16::new).ok_or_else(invalid)?;
    let mut total = 0usize;
    for (i, packet) in datagrams.iter().enumerate() {
        let bytes = length(packet)?;
        let last = i + 1 == datagrams.len();
        if bytes == 0 || bytes > first || (!last && bytes != first) {
            return Err(invalid());
        }
        total = total.checked_add(bytes).ok_or_else(invalid)?;
    }
    if total > 65_507 {
        return Err(invalid());
    }
    Ok((segment, total))
}

fn send_segmented_message(
    socket: &UdpSocket,
    vectors: &mut [Iovec],
    total: usize,
    segment_bytes: core::num::NonZeroU16,
    count: usize,
) -> io::Result<Option<core::num::NonZeroUsize>> {
    // cmsghdr alignment is the native word. Each field is serialized
    // explicitly and padding initialized. CMSG_LEN and CMSG_SPACE differ.
    let mut control = [0_usize; 4];
    let control_len = CMSG_HEADER + size_of::<usize>();
    // SAFETY: at most four initialized native words are used on both ABIs.
    let bytes = unsafe {
        core::slice::from_raw_parts_mut(control.as_mut_ptr().cast::<u8>(), control_len)
    };
    let word = size_of::<usize>();
    bytes[..word].copy_from_slice(&(CMSG_HEADER + 2).to_ne_bytes());
    bytes[word..word + 4].copy_from_slice(&IPPROTO_UDP.to_ne_bytes());
    bytes[word + 4..CMSG_HEADER].copy_from_slice(&UDP_SEGMENT.to_ne_bytes());
    bytes[CMSG_HEADER..CMSG_HEADER + 2].copy_from_slice(&segment_bytes.get().to_ne_bytes());
    let msg = Message {
        iov: vectors.as_mut_ptr(),
        iov_len: vectors.len(),
        ancillary: control.as_mut_ptr().cast(),
        ancillary_len: control_len,
        ..Message::EMPTY
    };
    // SAFETY: exact NDK msghdr/cmsghdr ABI; kernel only reads the live
    // input slices and sends only to the socket's existing peer.
    let sent = unsafe { sendmsg(socket.as_raw_fd(), &msg, MSG_DONTWAIT) };
    if sent < 0 {
        let error = io::Error::last_os_error();
        return if error.kind() == io::ErrorKind::WouldBlock { Ok(None) } else { Err(error) };
    }
    if sent as usize != total {
        return Err(io::Error::other("unexpected partial UDP segmented send"));
    }
    Ok(core::num::NonZeroUsize::new(count))
}

fn check_send_shape(count: usize) -> io::Result<()> {
    if count == 0 || count > MAX_CONNECTED_DATAGRAM_SEND_BATCH {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "expected one to eight datagrams"));
    }
    Ok(())
}

#[cfg(any(target_os = "android", test))]
fn wait_send_connected_batch(
    socket: &UdpSocket, datagrams: &[DatagramParts<'_>], timeout: std::time::Duration,
    cancellation: &super::NativeEventCounter,
) -> io::Result<DatagramSendWait> {
    check_send_shape(datagrams.len())?;
    wait_connected_writable(socket, timeout, cancellation, || {
        send_connected_batch(socket, datagrams).map(core::num::NonZeroUsize::new)
    })
}

#[cfg(any(target_os = "android", test))]
fn wait_connected_writable(
    socket: &UdpSocket, timeout: std::time::Duration, cancellation: &super::NativeEventCounter,
    mut offer: impl FnMut() -> io::Result<Option<core::num::NonZeroUsize>>,
) -> io::Result<DatagramSendWait> {
    use super::fence_wait::{write_or_cancel_once, wait_until_ready, CancellableReadiness};
    let cancel = cancellation.borrowed_poll_fd();
    let mut outcome = DatagramSendWait::TimedOut;
    wait_until_ready(timeout, std::time::Instant::now, |millis| {
        outcome = match write_or_cancel_once(socket.as_fd(), cancel, millis)?.0 {
            CancellableReadiness::Pending => return Ok(false),
            CancellableReadiness::Cancelled => DatagramSendWait::Cancelled,
            CancellableReadiness::Ready => match offer()? {
                Some(accepted) => DatagramSendWait::Accepted(accepted),
                None => DatagramSendWait::WouldBlock,
            },
        };
        Ok(true)
    })?;
    Ok(outcome)
}

fn send_connected_batch(socket: &UdpSocket, datagrams: &[DatagramParts<'_>]) -> io::Result<usize> {
    let count = datagrams.len();
    check_send_shape(count)?;
    let empty = Iovec {
        base: ptr::null_mut(),
        len: 0,
    };
    let mut vectors = [[empty; 2]; MAX_CONNECTED_DATAGRAM_SEND_BATCH];
    let mut batch = [MultiMessage {
        message: Message::EMPTY,
        transferred: 0,
    }; MAX_CONNECTED_DATAGRAM_SEND_BATCH];
    for (i, packet) in datagrams.iter().enumerate() {
        for (vector, bytes) in vectors[i].iter_mut().zip([packet.header, packet.payload]) {
            *vector = Iovec {
                base: bytes.as_ptr().cast_mut().cast(),
                len: bytes.len(),
            };
        }
        batch[i].message.iov = vectors[i].as_mut_ptr();
        batch[i].message.iov_len = 2;
    }
    // SAFETY: exact C layouts; the OS reads live iovecs and the immutable
    // byte slices, and writes message counts into our writable stack batch.
    // Bionic declares a const mmsghdr pointer despite this output.
    let messages = batch.as_mut_ptr();
    let accepted = unsafe {
        sendmmsg(
            socket.as_raw_fd(),
            messages.cast_const(),
            count as u32,
            MSG_DONTWAIT,
        )
    };
    if accepted < 0 {
        let error = io::Error::last_os_error();
        return if error.kind() == io::ErrorKind::WouldBlock {
            Ok(0)
        } else {
            Err(error)
        };
    }
    if accepted as usize > count {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "native datagram send exceeded request",
        ));
    }
    Ok(accepted as usize)
}

fn decode_datagram(
    copied: usize,
    capacity: usize,
    message: &Message,
    ancillary: &[usize; CONTROL_WORDS],
) -> io::Result<ReceivedDatagram> {
    if copied > capacity || message.ancillary_len > size_of_val(ancillary) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "native datagram footprint exceeded its destination",
        ));
    }
    let (stamp, queue_drops) = if message.flags & MSG_CTRUNC != 0 {
        (
            DatagramStamp::TruncatedControl,
            DatagramQueueDrops::TruncatedControl,
        )
    } else {
        // SAFETY: native reported a validated length in this initialized buffer.
        let bytes = unsafe {
            core::slice::from_raw_parts(ancillary.as_ptr().cast(), message.ancillary_len)
        };
        parse_ancillary(bytes)
    };
    Ok(ReceivedDatagram {
        copied,
        payload_truncated: message.flags & MSG_TRUNC != 0,
        stamp,
        queue_drops,
    })
}

fn read_integer_option(socket: &UdpSocket, level: i32, option: i32) -> io::Result<i32> {
    let mut value = 0_i32;
    let mut length = size_of::<i32>() as u32;
    // SAFETY: the optval and socklen are writable for the exact integer
    // option, and this app-owned descriptor is live throughout the call.
    let status = unsafe {
        getsockopt(socket.as_raw_fd(), level, option, ptr::from_mut(&mut value).cast(), &mut length)
    };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    if length != size_of::<i32>() as u32 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid integer socket option width"));
    }
    Ok(value)
}

fn require_individual_udp_records(socket: &UdpSocket) -> io::Result<()> {
    match read_integer_option(socket, IPPROTO_UDP, UDP_GRO) {
        Ok(0) => Ok(()),
        Ok(1) => Err(io::Error::new(io::ErrorKind::InvalidInput, "timestamped UDP requires individual records; UDP_GRO is enabled")),
        Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidData, "invalid UDP_GRO option value")),
        // Kernels without UDP_GRO report ENOPROTOOPT. Do not reinterpret
        // denial or any other error as absent support.
        Err(error) if error.raw_os_error() == Some(ENOPROTOOPT) => Ok(()),
        Err(error) => Err(error),
    }
}

fn set_socket_int(socket: &UdpSocket, option: i32, value: i32) -> io::Result<()> {
    set_integer_option(socket, SOL_SOCKET, option, value)
}

fn set_integer_option(socket: &UdpSocket, level: i32, option: i32, value: i32) -> io::Result<()> {
    // SAFETY: exact Linux/Bionic integer option, live own V4/V6 UDP fd.
    let status = unsafe {
        setsockopt(
            socket.as_raw_fd(),
            level,
            option,
            ptr::from_ref(&value).cast(),
            size_of::<i32>() as u32,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn take_control_record<'a>(bytes: &mut &'a [u8]) -> Option<(i32, i32, &'a [u8])> {
    let word = size_of::<usize>();
    let current = *bytes;
    let header = current.get(..CMSG_HEADER)?;
    let len = usize::from_ne_bytes(header[..word].try_into().ok()?);
    if len < CMSG_HEADER || len > current.len() {
        return None;
    }
    let level = i32::from_ne_bytes(header[word..word + 4].try_into().ok()?);
    let kind = i32::from_ne_bytes(header[word + 4..word + 8].try_into().ok()?);
    let payload = &current[CMSG_HEADER..len];
    let aligned = len.checked_add(word - 1)? & !(word - 1);
    *bytes = &current[aligned.min(current.len())..];
    Some((level, kind, payload))
}

fn find_single_control(
    mut bytes: &[u8], expected_level: i32, expected_kind: i32,
) -> Result<Option<&[u8]>, ()> {
    let mut found = None;
    while !bytes.is_empty() {
        let (level, kind, payload) = take_control_record(&mut bytes).ok_or(())?;
        if (level, kind) == (expected_level, expected_kind) && found.replace(payload).is_some() {
            return Err(());
        }
    }
    Ok(found)
}

fn parse_ipv4_ingress(bytes: &[u8]) -> Ipv4DatagramIngress {
    let payload = match find_single_control(bytes, IPPROTO_IP, IP_PKTINFO) {
        Ok(Some(payload)) => payload,
        Ok(None) => return Ipv4DatagramIngress::Absent,
        Err(()) => return Ipv4DatagramIngress::InvalidControl,
    };
    packet_info_v4(payload)
        .map_or(Ipv4DatagramIngress::InvalidControl, Ipv4DatagramIngress::Present)
}

fn packet_info_v4(payload: &[u8]) -> Option<Ipv4PacketInfo> {
    let raw = <[u8; 12]>::try_from(payload).ok()?;
    let number = i32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let interface_index = core::num::NonZeroU32::new(u32::try_from(number).ok()?)?;
    Some(Ipv4PacketInfo {
        interface_index,
        local_address: Ipv4Addr::new(raw[4], raw[5], raw[6], raw[7]),
        header_destination: Ipv4Addr::new(raw[8], raw[9], raw[10], raw[11]),
    })
}

fn parse_ipv6_ingress(bytes: &[u8]) -> Ipv6DatagramIngress {
    let payload = match find_single_control(bytes, IPPROTO_IPV6, IPV6_PKTINFO) {
        Ok(Some(payload)) => payload,
        Ok(None) => return Ipv6DatagramIngress::Absent,
        Err(()) => return Ipv6DatagramIngress::InvalidControl,
    };
    packet_info_v6(payload)
        .map_or(Ipv6DatagramIngress::InvalidControl, Ipv6DatagramIngress::Present)
}

fn packet_info_v6(payload: &[u8]) -> Option<Ipv6PacketInfo> {
    let raw = <[u8; 20]>::try_from(payload).ok()?;
    let number = u32::from_ne_bytes([raw[16], raw[17], raw[18], raw[19]]);
    let interface_index = core::num::NonZeroU32::new(number)?;
    let mut address = [0_u8; 16];
    address.copy_from_slice(&raw[..16]);
    Some(Ipv6PacketInfo {
        interface_index,
        header_destination: Ipv6Addr::from(address),
    })
}

// Linux v6.6 ip_cmsg_recv_ttl and ip6_datagram_recv_specific_ctl both
// send a native signed int, unlike the one-byte IPv4 TOS report.
fn native_header_octet(payload: &[u8]) -> Option<u8> {
    let raw = <[u8; 4]>::try_from(payload).ok()?;
    u8::try_from(i32::from_ne_bytes(raw)).ok()
}

fn parse_hop_limit(mut bytes: &[u8]) -> DatagramHopLimit {
    let mut report = DatagramHopLimit::Absent;
    while !bytes.is_empty() {
        let Some((level, kind, payload)) = take_control_record(&mut bytes) else {
            return DatagramHopLimit::InvalidControl;
        };
        let wrap = match (level, kind) {
            (IPPROTO_IP, IP_TTL) => DatagramHopLimit::Ipv4Ttl,
            (IPPROTO_IPV6, IPV6_HOPLIMIT) => DatagramHopLimit::Ipv6HopLimit,
            _ => continue,
        };
        if report != DatagramHopLimit::Absent {
            return DatagramHopLimit::InvalidControl;
        }
        let Some(value) = native_header_octet(payload) else {
            return DatagramHopLimit::InvalidControl;
        };
        report = wrap(value);
    }
    report
}

// Linux v6.6 uses one byte for IPv4 TOS and a native int for IPv6 traffic class.
fn parse_traffic_class(mut bytes: &[u8]) -> DatagramTrafficClass {
    use DatagramTrafficClass as Class;
    let mut report = Class::Absent;
    while !bytes.is_empty() {
        let Some((level, kind, payload)) = take_control_record(&mut bytes) else {
            return Class::InvalidControl;
        };
        let value = match (level, kind) {
            (IPPROTO_IP, IP_TOS) => match payload {
                &[raw] => Class::Ipv4(raw),
                _ => return Class::InvalidControl,
            },
            (IPPROTO_IPV6, IPV6_TCLASS) => match native_header_octet(payload) {
                Some(raw) => Class::Ipv6(raw),
                None => return Class::InvalidControl,
            },
            _ => continue,
        };
        if report != Class::Absent {
            return Class::InvalidControl;
        }
        report = value;
    }
    report
}

fn decode_ip_metadata(
    datagram: ReceivedDatagram,
    message: &Message,
    ancillary: &[usize; CONTROL_WORDS],
) -> ReceivedIpDatagram {
    let (packet_info, hop_limit) = if message.flags & MSG_CTRUNC != 0 {
        (DatagramPacketInfo::TruncatedControl, DatagramHopLimit::TruncatedControl)
    } else if message.ancillary_len > size_of_val(ancillary) {
        (DatagramPacketInfo::InvalidControl, DatagramHopLimit::InvalidControl)
    } else {
        // SAFETY: the byte range was checked in this initialized buffer.
        let bytes = unsafe {
            core::slice::from_raw_parts(ancillary.as_ptr().cast(), message.ancillary_len)
        };
        parse_ip_metadata(bytes)
    };
    ReceivedIpDatagram { datagram, packet_info, hop_limit }
}

fn parse_ip_metadata(mut bytes: &[u8]) -> (DatagramPacketInfo, DatagramHopLimit) {
    use DatagramPacketInfo as Packet;
    use DatagramHopLimit as Hop;
    let (mut packet, mut hop) = (Packet::Absent, Hop::Absent);
    while !bytes.is_empty() {
        let Some((level, kind, payload)) = take_control_record(&mut bytes) else {
            return (Packet::InvalidControl, Hop::InvalidControl);
        };
        match (level, kind) {
            (IPPROTO_IP, IP_PKTINFO) if packet == Packet::Absent => {
                packet = packet_info_v4(payload).map_or(Packet::InvalidControl, Packet::Ipv4);
            }
            (IPPROTO_IPV6, IPV6_PKTINFO) if packet == Packet::Absent => {
                packet = packet_info_v6(payload).map_or(Packet::InvalidControl, Packet::Ipv6);
            }
            (IPPROTO_IP, IP_PKTINFO) | (IPPROTO_IPV6, IPV6_PKTINFO) => {
                packet = Packet::InvalidControl;
            }
            (IPPROTO_IP, IP_TTL) if hop == Hop::Absent => {
                hop = native_header_octet(payload).map_or(Hop::InvalidControl, Hop::Ipv4Ttl);
            }
            (IPPROTO_IPV6, IPV6_HOPLIMIT) if hop == Hop::Absent => {
                hop = native_header_octet(payload).map_or(Hop::InvalidControl, Hop::Ipv6HopLimit);
            }
            (IPPROTO_IP, IP_TTL) | (IPPROTO_IPV6, IPV6_HOPLIMIT) => {
                hop = Hop::InvalidControl;
            }
            _ => {}
        }
    }
    if matches!((packet, hop), (Packet::Ipv4(_), Hop::Ipv6HopLimit(_)) | (Packet::Ipv6(_), Hop::Ipv4Ttl(_))) {
        return (Packet::InvalidControl, Hop::InvalidControl);
    }
    (packet, hop)
}

fn parse_ancillary(mut bytes: &[u8]) -> (DatagramStamp, DatagramQueueDrops) {
    let invalid = (
        DatagramStamp::InvalidControl,
        DatagramQueueDrops::InvalidControl,
    );
    let (mut stamp, mut drops) = (None, None);
    while !bytes.is_empty() {
        let Some((level, kind, payload)) = take_control_record(&mut bytes) else {
            return invalid;
        };
        match (level, kind) {
            (SOL_SOCKET, SO_TIMESTAMPNS_NEW) => {
                if stamp.is_some() || payload.len() != 16 {
                    return invalid;
                }
                let seconds = i64::from_ne_bytes(payload[..8].try_into().unwrap());
                let nanoseconds = i64::from_ne_bytes(payload[8..].try_into().unwrap());
                if !(0..1_000_000_000).contains(&nanoseconds) {
                    return invalid;
                }
                stamp = Some(DatagramRealtime {
                    seconds,
                    nanoseconds: nanoseconds as u32,
                });
            }
            (SOL_SOCKET, SO_RXQ_OVFL) => {
                let Ok(raw) = payload.try_into() else {
                    return invalid;
                };
                if drops.replace(u32::from_ne_bytes(raw)).is_some() {
                    return invalid;
                }
            }
            _ => {}
        }
    }
    (
        stamp.map_or(DatagramStamp::Absent, DatagramStamp::Realtime),
        drops.map_or(DatagramQueueDrops::Absent, DatagramQueueDrops::Cumulative),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control_record(level: i32, kind: i32, payload: &[u8]) -> Vec<u8> {
        let len = CMSG_HEADER + payload.len();
        let mut record = Vec::from(len.to_ne_bytes());
        record.extend(level.to_ne_bytes());
        record.extend(kind.to_ne_bytes());
        record.extend(payload);
        record.resize(len.next_multiple_of(size_of::<usize>()), 0);
        record
    }

    #[test]
    fn traffic_class_matches_the_two_distinct_kernel_field_widths() {
        use DatagramTrafficClass as Class;
        let a = control_record(IPPROTO_IP, IP_TOS, &[0x2a]);
        let b = control_record(IPPROTO_IPV6, IPV6_TCLASS, &0xb3_i32.to_ne_bytes());
        assert_eq!(parse_traffic_class(&a), Class::Ipv4(0x2a));
        assert_eq!(parse_traffic_class(&b), Class::Ipv6(0xb3));
        assert_eq!(Class::Ipv4(0x2a).dscp(), Some(10));
        assert_eq!(Class::Ipv4(0x2a).ecn(), Some(DatagramEcn::Ect0));
        assert_eq!(Class::Ipv6(0xb3).ecn(), Some(DatagramEcn::CongestionExperienced));
        assert_eq!(Class::Ipv6(1).ecn(), Some(DatagramEcn::Ect1));
        assert_eq!(Class::Ipv4(0).ecn(), Some(DatagramEcn::NotEct));
        assert_eq!(Class::Absent.ecn(), None);
        for malformed in [
            control_record(IPPROTO_IP, IP_TOS, &0x2a_i32.to_ne_bytes()),
            control_record(IPPROTO_IPV6, IPV6_TCLASS, &[0xb3]),
            control_record(IPPROTO_IPV6, IPV6_TCLASS, &256_i32.to_ne_bytes()),
            a.into_iter().chain(b).collect(),
        ] {
            assert_eq!(parse_traffic_class(&malformed), Class::InvalidControl);
        }
    }

    #[test]
    fn full_ipv6_control_envelope_preserves_independent_records() {
        let mut packet = Ipv6Addr::LOCALHOST.octets().to_vec();
        packet.extend(1_u32.to_ne_bytes());
        let packet = control_record(IPPROTO_IPV6, IPV6_PKTINFO, &packet);
        let mut timestamp = Vec::from(9_i64.to_ne_bytes());
        timestamp.extend(88_i64.to_ne_bytes());
        let stamp = control_record(SOL_SOCKET, SO_TIMESTAMPNS_NEW, &timestamp);
        let drops = control_record(SOL_SOCKET, SO_RXQ_OVFL, &3_u32.to_ne_bytes());
        let hop = control_record(IPPROTO_IPV6, IPV6_HOPLIMIT, &34_i32.to_ne_bytes());
        let class = control_record(IPPROTO_IPV6, IPV6_TCLASS, &0x2a_i32.to_ne_bytes());
        let batch: Vec<_> = stamp.into_iter().chain(drops).chain(packet.clone()).chain(hop).chain(class).collect();
        assert!(batch.len() <= CONTROL_WORDS * size_of::<usize>());
        assert_eq!(
            parse_ancillary(&batch),
            (DatagramStamp::Realtime(DatagramRealtime { seconds: 9, nanoseconds: 88 }),
             DatagramQueueDrops::Cumulative(3))
        );
        let (packet_info, hop) = parse_ip_metadata(&batch);
        assert!(matches!(packet_info, DatagramPacketInfo::Ipv6(p) if p.header_destination == Ipv6Addr::LOCALHOST));
        assert_eq!(hop, DatagramHopLimit::Ipv6HopLimit(34));
        assert_eq!(parse_traffic_class(&batch), DatagramTrafficClass::Ipv6(0x2a));
        let mut duplicate = batch.clone();
        duplicate.extend(packet);
        assert_eq!(parse_ip_metadata(&duplicate), (DatagramPacketInfo::InvalidControl, hop));
    }

    #[test]
    fn udp_receive_buffer_request_separates_bounds_from_kernel_accounting() {
        use core::num::NonZeroU32;
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        sender.connect(receiver.local_addr().unwrap()).unwrap();
        receiver.connect(sender.local_addr().unwrap()).unwrap();
        let mut receiver = TimestampedUdp::new(receiver).unwrap();
        let initial = receiver.receive_buffer_limit().unwrap();
        assert_eq!(
            receiver.request_receive_buffer(NonZeroU32::new(u32::MAX).unwrap()).unwrap_err().kind(),
            io::ErrorKind::InvalidInput,
        );
        assert_eq!(receiver.receive_buffer_limit().unwrap(), initial);
        receiver.request_receive_buffer(NonZeroU32::new(8192).unwrap()).unwrap();
        let live = receiver.receive_buffer_limit().unwrap().get();
        assert_eq!(live, u32::try_from(read_integer_option(&receiver.0, SOL_SOCKET, SO_RCVBUF).unwrap()).unwrap());
        sender.send(b"ok").unwrap();
        let mut bytes = [0; 3];
        assert_eq!(receiver.try_receive(&mut bytes).unwrap().unwrap().copied, 2);
        assert_eq!(bytes, [b'o', b'k', 0]);
    }

    #[test]
    fn ip_batch_keeps_packet_and_hop_metadata_with_their_payload_slot() {
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        sender.connect(receiver.local_addr().unwrap()).unwrap();
        receiver.connect(sender.local_addr().unwrap()).unwrap();
        let mut receiver = TimestampedUdp::new(receiver).unwrap();
        receiver.enable_ipv4_packet_info().unwrap();
        receiver.enable_hop_limit().unwrap();
        sender.set_ttl(17).unwrap();
        sender.send(b"ab").unwrap();
        sender.set_ttl(101).unwrap();
        sender.send(&[]).unwrap();
        let mut a = [0x5b; 1];
        let mut b = [0x6c; 3];
        let mut c = [0x7d; 3];
        let mut reports = [None; 3];
        assert_eq!(receiver.try_receive_ip_batch(&mut [&mut a, &mut b, &mut c], &mut reports).unwrap(), 2);
        let first = reports[0].unwrap();
        let second = reports[1].unwrap();
        assert_eq!(first.hop_limit, DatagramHopLimit::Ipv4Ttl(17));
        assert_eq!(second.hop_limit, DatagramHopLimit::Ipv4Ttl(101));
        for r in [first, second] {
            assert!(matches!(
                r.packet_info,
                DatagramPacketInfo::Ipv4(p) if p.header_destination == Ipv4Addr::LOCALHOST
            ));
            assert!(matches!(r.datagram.stamp, DatagramStamp::Realtime(_)));
        }
        assert_eq!(first.datagram.copied, 1);
        assert!(first.datagram.payload_truncated);
        assert_eq!(second.datagram.copied, 0);
        assert!(!second.datagram.payload_truncated);
        assert!(reports[2].is_none());
        assert_eq!(a, *b"a");
        assert_eq!(b, [0x6c; 3]);
        assert_eq!(c, [0x7d; 3]);
        assert_eq!(receiver.try_receive_ip_batch(&mut [&mut a, &mut b, &mut c], &mut reports).unwrap(), 0);
        assert_eq!(reports, [None; 3]);
    }

    #[test]
    fn hop_limit_checks_native_int_width_range_and_family() {
        let v4 = control_record(IPPROTO_IP, IP_TTL, &255_i32.to_ne_bytes());
        let v6 = control_record(IPPROTO_IPV6, IPV6_HOPLIMIT, &0_i32.to_ne_bytes());
        assert_eq!(parse_hop_limit(&v4), DatagramHopLimit::Ipv4Ttl(255));
        assert_eq!(parse_hop_limit(&v6), DatagramHopLimit::Ipv6HopLimit(0));
        let duplicate: Vec<_> = v4.into_iter().chain(v6).collect();
        assert_eq!(parse_hop_limit(&duplicate), DatagramHopLimit::InvalidControl);
        for bad in [control_record(IPPROTO_IP, IP_TTL, &[64]),
                    control_record(IPPROTO_IPV6, IPV6_HOPLIMIT, &(-1_i32).to_ne_bytes()),
                    control_record(IPPROTO_IP, IP_TTL, &256_i32.to_ne_bytes())] {
            assert_eq!(parse_hop_limit(&bad), DatagramHopLimit::InvalidControl);
        }
        assert_eq!(parse_hop_limit(&[]), DatagramHopLimit::Absent);
    }

    #[test]
    fn ipv6_ingress_preserves_address_bytes_and_native_index_order() {
        let mut record = Vec::new();
        record.extend((CMSG_HEADER + 20).to_ne_bytes());
        record.extend(IPPROTO_IPV6.to_ne_bytes());
        record.extend(IPV6_PKTINFO.to_ne_bytes());
        let address = Ipv6Addr::new(0x2001, 0x0db8, 0, 1, 2, 3, 4, 5);
        record.extend(address.octets());
        record.extend(100u32.to_ne_bytes());
        let alignment = size_of::<usize>();
        record.resize(record.len().div_ceil(alignment) * alignment, 0);
        assert_eq!(parse_ipv6_ingress(&record), Ipv6DatagramIngress::Present(Ipv6PacketInfo {
            interface_index: core::num::NonZeroU32::new(100).unwrap(),
            header_destination: address,
        }));
        assert_eq!(parse_ipv6_ingress(&record[..CMSG_HEADER + 19]), Ipv6DatagramIngress::InvalidControl);
        let copy = record.clone();
        record.extend(copy);
        assert_eq!(parse_ipv6_ingress(&record), Ipv6DatagramIngress::InvalidControl);
        assert_eq!(parse_ipv6_ingress(&[]), Ipv6DatagramIngress::Absent);
    }

    #[test]
    fn ipv4_ingress_preserves_network_order_and_rejects_duplicate_control() {
        let mut record = Vec::new();
        record.extend((CMSG_HEADER + 12).to_ne_bytes());
        record.extend(IPPROTO_IP.to_ne_bytes());
        record.extend(IP_PKTINFO.to_ne_bytes());
        record.extend(7i32.to_ne_bytes());
        record.extend([127, 0, 0, 2, 198, 51, 100, 6]);
        let alignment = size_of::<usize>();
        record.resize(record.len().div_ceil(alignment) * alignment, 0);
        assert_eq!(parse_ipv4_ingress(&record), Ipv4DatagramIngress::Present(Ipv4PacketInfo {
            interface_index: core::num::NonZeroU32::new(7).unwrap(),
            local_address: Ipv4Addr::new(127, 0, 0, 2),
            header_destination: Ipv4Addr::new(198, 51, 100, 6),
        }));
        assert_eq!(parse_ipv4_ingress(&record[..CMSG_HEADER + 10]), Ipv4DatagramIngress::InvalidControl);
        let copy = record.clone();
        record.extend(copy);
        assert_eq!(parse_ipv4_ingress(&record), Ipv4DatagramIngress::InvalidControl);
        assert_eq!(parse_ipv4_ingress(&[]), Ipv4DatagramIngress::Absent);
    }

    #[test]
    fn udp_peek_distinguishes_empty_queue_and_empty_packet_without_consuming_either() {
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        receiver.set_read_timeout(Some(std::time::Duration::from_secs(1))).unwrap();
        sender.connect(receiver.local_addr().unwrap()).unwrap();
        receiver.connect(sender.local_addr().unwrap()).unwrap();
        let mut storage = [0_u8; 8];
        assert_eq!(next_udp_datagram_size(&receiver).unwrap(), None);
        sender.send(&[]).unwrap();
        assert_eq!(receiver.peek(&mut storage).unwrap(), 0);
        assert_eq!(next_udp_datagram_size(&receiver).unwrap(), Some(0));
        assert_eq!(next_udp_datagram_size(&receiver).unwrap(), Some(0));
        assert_eq!(receiver.recv(&mut storage).unwrap(), 0);
        sender.send(b"peek").unwrap();
        assert_eq!(receiver.peek(&mut storage[..1]).unwrap(), 1);
        assert_eq!(next_udp_datagram_size(&receiver).unwrap(), Some(4));
        assert_eq!(receiver.recv(&mut storage).unwrap(), 4);
        assert_eq!(&storage[..4], b"peek");
        assert_eq!(next_udp_datagram_size(&receiver).unwrap(), None);
    }

    #[test]
    fn batch_wait_cancels_without_touching_empty_packet_or_old_reports() {
        use core::num::NonZeroU64;
        use std::time::Duration;
        let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        sender.connect(socket.local_addr().unwrap()).unwrap();
        socket.connect(sender.local_addr().unwrap()).unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        sender.send(&[]).unwrap();
        assert_eq!(socket.peek(&mut [0]).unwrap(), 0);
        let mut receiver = TimestampedUdp::new(socket).ok().unwrap();
        let mut cancel = crate::native::NativeEventCounter::new().unwrap();
        let one = NonZeroU64::MIN;
        cancel.sender().unwrap().notify(one).unwrap();
        let mut bytes = [0x34; 2];
        let stored = ReceivedDatagram {
            copied: 2, payload_truncated: false, stamp: DatagramStamp::Absent,
            queue_drops: DatagramQueueDrops::Absent,
        };
        let mut reports = [Some(stored)];
        assert_eq!(
            receiver.wait_receive_batch(&mut [&mut bytes], &mut reports, Duration::ZERO, &cancel).unwrap(),
            DatagramBatchWait::Cancelled
        );
        assert_eq!(reports, [Some(stored)]);
        assert_eq!(bytes, [0x34; 2]);
        assert_eq!(cancel.try_take().unwrap(), Some(one));
        assert!(matches!(receiver.wait_receive_batch(&mut [&mut bytes], &mut reports,
            Duration::from_millis(500), &cancel).unwrap(), DatagramBatchWait::Received(n) if n.get() == 1));
        assert!(matches!(reports[0], Some(record) if record.copied == 0 && !record.payload_truncated));
        let saved = reports;
        assert_eq!(
            receiver.wait_receive_batch(&mut [&mut bytes], &mut reports, Duration::ZERO, &cancel).unwrap(),
            DatagramBatchWait::TimedOut
        );
        assert_eq!(reports, saved);
        assert_eq!(bytes, [0x34; 2]);
    }

    #[test]
    fn batch_wait_reports_queued_extended_errors_instead_of_spinning() {
        use std::time::{Duration, Instant};
        let closed = UdpSocket::bind("127.0.0.1:0").unwrap();
        let target = closed.local_addr().unwrap();
        drop(closed);
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.connect(target).unwrap();
        let alias = socket.try_clone().unwrap();
        let mut errors = Ipv4UdpErrorQueue::enable(alias).ok().unwrap();
        let mut receiver = TimestampedUdp::new(socket).ok().unwrap();
        receiver
            .try_send_batch(&[DatagramParts { header: b"x", payload: &[] }])
            .unwrap();
        let cancel = crate::native::NativeEventCounter::new().unwrap();
        let mut bytes = [0_u8; 4];
        let mut reports = [None];
        // The first wait may surface the pending socket error once.
        let mut first = receiver.wait_receive_batch(
            &mut [&mut bytes], &mut reports, Duration::from_secs(2), &cancel);
        if let Err(error) = &first {
            assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
            first = receiver.wait_receive_batch(
                &mut [&mut bytes], &mut reports, Duration::from_secs(2), &cancel);
        }
        let started = Instant::now();
        assert_eq!(first.unwrap(), DatagramBatchWait::ErrorQueuePending);
        assert_eq!(
            receiver
                .wait_receive_batch(&mut [&mut bytes], &mut reports, Duration::from_secs(5), &cancel)
                .unwrap(),
            DatagramBatchWait::ErrorQueuePending
        );
        assert!(started.elapsed() < Duration::from_secs(1), "wait spun toward its timeout");
        assert_eq!(reports, [None]);
        assert!(errors.try_take().unwrap().is_some());
        while errors.try_take().unwrap().is_some() {}
        assert_eq!(
            receiver
                .wait_receive_batch(&mut [&mut bytes], &mut reports, Duration::from_millis(20), &cancel)
                .unwrap(),
            DatagramBatchWait::TimedOut
        );
    }

    #[test]
    fn same_timestamped_socket_sends_and_receives_without_a_clone() {
        use std::{net::Ipv4Addr, time::Duration};
        let first = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let peer = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        peer.connect(first.local_addr().unwrap()).unwrap();
        first.connect(peer.local_addr().unwrap()).unwrap();
        let mut first = TimestampedUdp::new(first).ok().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        assert_eq!(
            first
                .try_send_batch(&[DatagramParts {
                    header: b"p",
                    payload: b"ing"
                }])
                .unwrap(),
            1
        );
        let mut request = [0_u8; 4];
        assert_eq!(peer.recv(&mut request).unwrap(), 4);
        assert_eq!(&request, b"ping");
        assert_eq!(peer.send(b"pong").unwrap(), 4);
        let receipt = first.try_receive(&mut request).unwrap().unwrap();
        assert_eq!(&request, b"pong");
        assert_eq!(receipt.copied, 4);
        assert!(matches!(receipt.stamp, DatagramStamp::Realtime(_)));
    }

    #[test]
    fn writable_batch_cancellation_wins_without_sending_or_consuming_the_signal() {
        use core::num::NonZeroU64;
        use std::time::Duration;
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.connect(peer.local_addr().unwrap()).unwrap();
        peer.connect(socket.local_addr().unwrap()).unwrap();
        let mut send = ConnectedUdpBatchSender::new(socket).ok().unwrap();
        let mut cancel = crate::native::NativeEventCounter::new().unwrap();
        let one = NonZeroU64::MIN;
        cancel.sender().unwrap().notify(one).unwrap();
        let packets = [DatagramParts { header: b"b", payload: b"atch" }];
        assert_eq!(send.wait_send_batch(&[], Duration::ZERO, &cancel).unwrap_err().kind(),
            io::ErrorKind::InvalidInput);
        assert_eq!(send.wait_send_batch(&packets, Duration::ZERO, &cancel).unwrap(),
            DatagramSendWait::Cancelled);
        peer.set_nonblocking(true).unwrap();
        let mut output = [0; 8];
        assert_eq!(peer.recv(&mut output).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert_eq!(cancel.try_take().unwrap(), Some(one));
        assert!(matches!(send.wait_send_batch(&packets, Duration::from_secs(1), &cancel).unwrap(),
            DatagramSendWait::Accepted(n) if n.get() == 1));
        peer.set_nonblocking(false).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        assert_eq!(peer.recv(&mut output).unwrap(), 5);
        assert_eq!(&output[..5], b"batch");
    }

    #[test]
    fn batch_send_keeps_scatter_gather_boundaries_and_exact_partial_prefix() {
        use std::{net::Ipv4Addr, time::Duration};
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let sender = match ConnectedUdpBatchSender::new(sender) {
            Err((socket, _)) => socket,
            Ok(_) => panic!("accepted unconnected UDP"),
        };
        let address = receiver.local_addr().unwrap();
        sender.connect(address).unwrap();
        let mut sender = ConnectedUdpBatchSender::new(sender).ok().unwrap();
        let first = DatagramParts {
            header: b"ab",
            payload: b"c",
        };
        let empty = DatagramParts {
            header: b"",
            payload: b"",
        };
        let tail = DatagramParts {
            header: b"d",
            payload: b"ef",
        };
        assert!(sender.try_send_batch(&[]).is_err());
        assert!(sender.try_send_batch(&[first; 9]).is_err());
        assert_eq!(sender.try_send_batch(&[first, empty]).unwrap(), 2);
        let oversized = vec![0; 65_536];
        let invalid = DatagramParts {
            header: b"",
            payload: &oversized,
        };
        assert_eq!(sender.try_send_batch(&[tail, invalid, first]).unwrap(), 1);
        assert!(sender.try_send_batch(&[invalid]).is_err());
        let mut data = [0_u8; 4];
        for expected in [b"abc".as_slice(), b"", b"def"] {
            let len = receiver.recv(&mut data).unwrap();
            assert_eq!(&data[..len], expected);
        }
        receiver.set_nonblocking(true).unwrap();
        assert_eq!(
            receiver.recv(&mut data).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn checks_ancillary_length_duplicates_and_timestamp_domain() {
        let mut record = Vec::new();
        record.extend((CMSG_HEADER + 16).to_ne_bytes());
        record.extend(SOL_SOCKET.to_ne_bytes());
        record.extend(SO_TIMESTAMPNS_NEW.to_ne_bytes());
        // Preserve signed realtime and the 64-bit ABI independent of time_t.
        record.extend((-1_i64).to_ne_bytes());
        record.extend((999_999_999_i64).to_ne_bytes());
        assert_eq!(
            parse_ancillary(&record).0,
            DatagramStamp::Realtime(DatagramRealtime {
                seconds: -1,
                nanoseconds: 999_999_999
            })
        );
        assert_eq!(
            parse_ancillary(&record[..record.len() - 1]).0,
            DatagramStamp::InvalidControl
        );
        assert_eq!(
            parse_ancillary(&[record.as_slice(), &record].concat()).0,
            DatagramStamp::InvalidControl
        );
        let last = record.len() - 8;
        record[last..].copy_from_slice(&1_000_000_000_i64.to_ne_bytes());
        assert_eq!(parse_ancillary(&record).0, DatagramStamp::InvalidControl);
        assert_eq!(parse_ancillary(&[]).0, DatagramStamp::Absent);
    }

    #[test]
    fn queue_counter_is_optional_and_wrapping_metadata() {
        let mut record = Vec::new();
        record.extend((CMSG_HEADER + 4).to_ne_bytes());
        record.extend(SOL_SOCKET.to_ne_bytes());
        record.extend(SO_RXQ_OVFL.to_ne_bytes());
        record.extend(u32::MAX.to_ne_bytes());
        assert_eq!(
            parse_ancillary(&record),
            (
                DatagramStamp::Absent,
                DatagramQueueDrops::Cumulative(u32::MAX)
            )
        );
        assert_eq!(parse_ancillary(&[]).1, DatagramQueueDrops::Absent);
        assert_eq!(
            parse_ancillary(&record[..record.len() - 1]).1,
            DatagramQueueDrops::InvalidControl
        );
    }

    #[test]
    fn batch_native_call_handles_truncation_empty_payload_and_unwritten_suffix() {
        use std::net::Ipv4Addr;
        let receive = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let send = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        receive.connect(send.local_addr().unwrap()).unwrap();
        send.connect(receive.local_addr().unwrap()).unwrap();
        let mut receive = TimestampedUdp::new(receive).unwrap();
        let mut a = [0_u8; 2];
        let mut b = [0_u8; 3];
        let mut c = [0_u8; 4];
        let mut d = [0x77_u8; 4];
        let mut reports = [None; 4];
        send.send(b"short").unwrap();
        send.send(b"").unwrap();
        send.send(b"tail").unwrap();
        assert_eq!(
            receive
                .try_receive_batch(&mut [&mut a, &mut b, &mut c, &mut d], &mut reports)
                .unwrap(),
            3
        );
        assert_eq!(a, *b"sh");
        assert_eq!(c, *b"tail");
        assert_eq!(d, [0x77; 4]);
        assert_eq!(reports[0].unwrap().copied, 2);
        assert!(reports[0].unwrap().payload_truncated);
        assert_eq!(reports[1].unwrap().copied, 0);
        assert_eq!(reports[2].unwrap().copied, 4);
        assert!(reports[..3]
            .iter()
            .all(|r| matches!(r.unwrap().stamp, DatagramStamp::Realtime(_))));
        assert_eq!(reports[3], None);
        assert_eq!(
            receive
                .try_receive_batch(&mut [&mut a, &mut b, &mut c, &mut d], &mut reports)
                .unwrap(),
            0
        );
        assert_eq!(reports, [None; 4]);
        assert!(receive
            .try_receive_batch(&mut [&mut a], &mut reports)
            .is_err());
    }

    #[test]
    fn overflow_marker_from_bounded_private_loopback_queue() {
        use std::net::Ipv4Addr;
        let receive = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let send = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        receive.connect(send.local_addr().unwrap()).unwrap();
        send.connect(receive.local_addr().unwrap()).unwrap();
        set_socket_int(&receive, 8, 4096).unwrap(); // SO_RCVBUF; disposable test only.
        let mut receive = TimestampedUdp::new(receive).unwrap();
        receive.enable_queue_drop_count().unwrap();
        for _ in 0..64 {
            send.send(&[0; 64]).unwrap();
        }
        let mut data = [0_u8; 64];
        for _ in 0..64 {
            if receive.try_receive(&mut data).unwrap().is_none() {
                break;
            }
        }
        send.send(b"done").unwrap();
        let last = receive.try_receive(&mut data).unwrap().unwrap();
        assert_eq!(&data[..last.copied], b"done");
        assert!(matches!(last.stamp, DatagramStamp::Realtime(_)));
        assert!(matches!(last.queue_drops, DatagramQueueDrops::Cumulative(n) if n > 0));
    }

    #[test]
    fn kernel_loopback_distinguishes_short_datagram_empty_and_would_block() {
        use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
        let receive = UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let send = UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        receive.connect(send.local_addr().unwrap()).unwrap();
        send.connect(receive.local_addr().unwrap()).unwrap();
        let mut receive = TimestampedUdp::new(receive).unwrap();
        let mut dest = [0_u8; 3];
        assert_eq!(receive.try_receive(&mut dest).unwrap(), None);
        let before = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        send.send(b"hello").unwrap();
        send.send(b"").unwrap();
        let mut next = |dest: &mut [u8]| {
            let deadline = Instant::now() + Duration::from_secs(1);
            loop {
                if let Some(received) = receive.try_receive(dest).unwrap() {
                    break received;
                }
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
        };
        let short = next(&mut dest);
        assert_eq!(
            (short.copied, short.payload_truncated, &dest),
            (3, true, b"hel")
        );
        let empty = next(&mut dest);
        assert_eq!((empty.copied, empty.payload_truncated), (0, false));
        for returned in [short, empty] {
            let DatagramStamp::Realtime(stamp) = returned.stamp else {
                panic!("{:?}", returned.stamp);
            };
            // Loose comparison corroborates the realtime domain without
            // assuming the test runner's wall clock is monotonically ordered.
            assert!(stamp.seconds.abs_diff(before.as_secs() as i64) < 3);
        }
    }
}

#[cfg(test)]
#[test]
fn segmented_scatter_requires_equal_full_packets_and_a_nonempty_tail() {
    let packet = |header: &'static [u8], payload: &'static [u8]| DatagramParts { header, payload };
    assert_eq!(segmented_batch_layout(&[packet(b"a", b"bc"), packet(b"XY", b"Z"), packet(b"", b"12")])
        .map(|(size, bytes)| (size.get(), bytes)).unwrap(), (3, 8));
    assert!(segmented_batch_layout(&[packet(b"a", b"bc"), packet(b"X", b"Y"), packet(b"", b"12")]).is_err());
    assert!(segmented_batch_layout(&[packet(b"a", b"bc"), packet(b"", b"")]).is_err());
    assert!(segmented_batch_layout(&[packet(b"a", b"bc"), packet(b"XYZ", b"1")]).is_err());
}
