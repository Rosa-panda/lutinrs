//! Read the Linux extended-error queue of an explicitly opted-in IPv4 or IPv6 UDP socket.
use super::{
    recvmsg, setsockopt, take_control_record, Message, IPPROTO_IP, IPPROTO_IPV6, MSG_CTRUNC,
    MSG_DONTWAIT,
};
use core::{
    mem::{size_of, size_of_val},
    num::NonZeroU32,
    ptr,
};
use std::{
    io,
    net::{SocketAddr, UdpSocket},
    os::fd::AsRawFd,
};

const IP_RECVERR: i32 = 11;
const IPV6_RECVERR: i32 = 25;
const MSG_ERRQUEUE: i32 = 0x2000;
// Room for the fixed error, offender address and other ancillary records.
// Refuse MSG_CTRUNC instead of treating a partial record as a real error.
const CONTROL_WORDS: usize = 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ipv4UdpErrorOrigin {
    Local,
    Icmp,
    Other(u8),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ipv6UdpErrorOrigin {
    Local,
    Icmp6,
    Other(u8),
}

pub type Ipv4UdpExtendedError = UdpExtendedError<Ipv4UdpErrorOrigin>;
pub type Ipv6UdpExtendedError = UdpExtendedError<Ipv6UdpErrorOrigin>;

/// Numeric Linux UAPI fields. No original payload or offender address is exposed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UdpExtendedError<Origin> {
    pub errno: NonZeroU32,
    pub origin: Origin,
    /// Interpretation depends on the origin.
    pub kind: u8,
    pub code: u8,
    pub info: u32,
    pub data: u32,
}

/// One live, connected IPv4 socket that explicitly opted in to IP_RECVERR.
pub struct Ipv4UdpErrorQueue(UdpSocket);

impl Ipv4UdpErrorQueue {
    /// Enable Linux extended errors without sending anything. Returns the
    /// original socket on failure. This option applies to descriptor
    /// aliases and changes how Linux reports asynchronous errors on sends
    /// and receives. Coordinate all aliases and do not reconnect while the
    /// wrapper is in use. IPv6 and IPv4-mapped IPv6 sockets are not accepted.
    pub fn enable(socket: UdpSocket) -> Result<Self, (UdpSocket, io::Error)> {
        let result = enable(&socket, IPPROTO_IP, IP_RECVERR, |addr| addr.is_ipv4());
        match result {
            Ok(()) => Ok(Self(socket)),
            Err(error) => Err((socket, error)),
        }
    }

    pub fn socket(&self) -> &UdpSocket {
        &self.0
    }

    /// Give back the socket. IP_RECVERR is left enabled on the same descriptor.
    pub fn into_socket(self) -> UdpSocket {
        self.0
    }

    /// Consume one queued asynchronous error without reading ordinary UDP
    /// data or changing descriptor blocking mode. None means the queue was
    /// empty at this observation. Reading the queue may change the pending
    /// socket error. Invalid or truncated controls are errors after dequeue,
    /// not retained events; an empty payload is not a queue-empty signal.
    pub fn try_take(&mut self) -> io::Result<Option<Ipv4UdpExtendedError>> {
        take_error(&self.0, IPPROTO_IP, IP_RECVERR, ipv4_origin)
    }
}

/// One connected native IPv6 socket with IPV6_RECVERR enabled.
pub struct Ipv6UdpErrorQueue(UdpSocket);

impl Ipv6UdpErrorQueue {
    /// Like `Ipv4UdpErrorQueue::enable`, but rejects IPv4 and mapped endpoints.
    /// Coordinate aliases; do not reconnect while consuming errors.
    pub fn enable(socket: UdpSocket) -> Result<Self, (UdpSocket, io::Error)> {
        let result = enable(
            &socket,
            IPPROTO_IPV6,
            IPV6_RECVERR,
            |addr| matches!(addr, SocketAddr::V6(v6) if v6.ip().to_ipv4_mapped().is_none()),
        );
        match result {
            Ok(()) => Ok(Self(socket)),
            Err(error) => Err((socket, error)),
        }
    }

    pub fn socket(&self) -> &UdpSocket {
        &self.0
    }

    /// IPV6_RECVERR stays enabled on the returned socket.
    pub fn into_socket(self) -> UdpSocket {
        self.0
    }

    /// Consume one asynchronous error, not ordinary data. As with IPv4,
    /// malformed controls are rejected after dequeue and None means empty.
    pub fn try_take(&mut self) -> io::Result<Option<Ipv6UdpExtendedError>> {
        take_error(&self.0, IPPROTO_IPV6, IPV6_RECVERR, |value| match value {
            1 => Ipv6UdpErrorOrigin::Local,
            3 => Ipv6UdpErrorOrigin::Icmp6,
            other => Ipv6UdpErrorOrigin::Other(other),
        })
    }
}

fn ipv4_origin(value: u8) -> Ipv4UdpErrorOrigin {
    match value {
        1 => Ipv4UdpErrorOrigin::Local,
        2 => Ipv4UdpErrorOrigin::Icmp,
        other => Ipv4UdpErrorOrigin::Other(other),
    }
}

fn enable(
    socket: &UdpSocket,
    level: i32,
    option: i32,
    accepts: impl Fn(SocketAddr) -> bool,
) -> io::Result<()> {
    if !accepts(socket.local_addr()?) || !accepts(socket.peer_addr()?) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unexpected UDP error queue address family",
        ));
    }
    let enabled = 1_i32;
    // SAFETY: live socket; both RECVERR options take one C int.
    if unsafe {
        setsockopt(
            socket.as_raw_fd(),
            level,
            option,
            ptr::from_ref(&enabled).cast(),
            size_of::<i32>() as u32,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn take_error<O>(
    socket: &UdpSocket,
    level: i32,
    option: i32,
    origin: fn(u8) -> O,
) -> io::Result<Option<UdpExtendedError<O>>> {
    let mut control = [0_usize; CONTROL_WORDS];
    let mut message = Message {
        ancillary: control.as_mut_ptr().cast(),
        ancillary_len: size_of_val(&control),
        ..Message::EMPTY
    };
    // SAFETY: libc receives an initialized aligned ancillary destination.
    // No iov/name buffers are supplied: original payload/address are discarded.
    let result = unsafe {
        recvmsg(
            socket.as_raw_fd(),
            &mut message,
            MSG_ERRQUEUE | MSG_DONTWAIT,
        )
    };
    if result < 0 {
        let error = io::Error::last_os_error();
        return if error.kind() == io::ErrorKind::WouldBlock {
            Ok(None)
        } else {
            Err(error)
        };
    }
    if message.flags & MSG_CTRUNC != 0 || message.ancillary_len > size_of_val(&control) {
        return Err(invalid("truncated UDP error control"));
    }
    // SAFETY: the returned length fits the initialized aligned buffer.
    let bytes =
        unsafe { core::slice::from_raw_parts(control.as_ptr().cast(), message.ancillary_len) };
    parse_control(bytes, level, option, origin).map(Some)
}

fn invalid(detail: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail)
}

fn parse_control<O>(
    mut control: &[u8],
    expected_level: i32,
    option: i32,
    origin: fn(u8) -> O,
) -> io::Result<UdpExtendedError<O>> {
    let mut found = None;
    while !control.is_empty() {
        let (level, kind, value) = take_control_record(&mut control)
            .ok_or_else(|| invalid("malformed error-queue control"))?;
        if (level, kind) == (expected_level, option) {
            if found.is_some() {
                return Err(invalid("duplicate UDP error controls"));
            }
            found = Some(decode_error(value, origin)?);
        }
    }
    found.ok_or_else(|| invalid("missing UDP extended error"))
}

fn decode_error<O>(value: &[u8], origin: fn(u8) -> O) -> io::Result<UdpExtendedError<O>> {
    let header: &[u8; 16] = value
        .first_chunk()
        .ok_or_else(|| invalid("short sock_extended_err"))?;
    let (number, tail) = header.split_at(4);
    let errno = NonZeroU32::new(u32::from_ne_bytes(number.try_into().unwrap()))
        .ok_or_else(|| invalid("zero errno in sock_extended_err"))?;
    Ok(UdpExtendedError {
        errno,
        origin: origin(tail[0]),
        kind: tail[1],
        code: tail[2],
        info: u32::from_ne_bytes(header[8..12].try_into().unwrap()),
        data: u32::from_ne_bytes(header[12..16].try_into().unwrap()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_native_header_fields_and_refuses_short_or_zero_errno() {
        let mut value = [0_u8; 32];
        value[..4].copy_from_slice(&90_u32.to_ne_bytes());
        value[4..7].copy_from_slice(&[2, 3, 4]);
        value[8..12].copy_from_slice(&1420_u32.to_ne_bytes());
        value[12..16].copy_from_slice(&77_u32.to_ne_bytes());
        assert!(decode_error(&value[..15], ipv4_origin).is_err());
        let info = decode_error(&value, ipv4_origin).unwrap();
        assert_eq!(
            (
                info.errno.get(),
                info.origin,
                info.kind,
                info.code,
                info.info,
                info.data
            ),
            (90, Ipv4UdpErrorOrigin::Icmp, 3, 4, 1420, 77)
        );
        value[..4].fill(0);
        assert!(decode_error(&value, ipv4_origin).is_err());
        assert!(parse_control(&[], IPPROTO_IP, IP_RECVERR, ipv4_origin).is_err());
    }
    #[test]
    fn consumes_local_icmp_without_consuming_normal_datagrams() {
        use std::{
            net::Ipv4Addr,
            time::{Duration, Instant},
        };
        let port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let closed = port.local_addr().unwrap();
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        sender.connect(closed).unwrap();
        let mut queue = Ipv4UdpErrorQueue::enable(sender).unwrap();
        assert!(queue.try_take().unwrap().is_none());
        drop(port);
        assert_eq!(queue.socket().send(b"fixture").unwrap(), 7);
        let deadline = Instant::now() + Duration::from_secs(1);
        let error = loop {
            if let Some(error) = queue.try_take().unwrap() {
                break error;
            }
            assert!(Instant::now() < deadline, "loopback ICMP was not delivered");
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(
            (error.errno.get(), error.origin, error.kind, error.code),
            (111, Ipv4UdpErrorOrigin::Icmp, 3, 3)
        );
        assert!(queue.try_take().unwrap().is_none());
        let receiver = UdpSocket::bind(closed).unwrap();
        receiver
            .send_to(b"ok", queue.socket().local_addr().unwrap())
            .unwrap();
        queue
            .socket()
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut bytes = [0_u8; 4];
        assert_eq!(queue.socket().recv(&mut bytes).unwrap(), 2);
        assert_eq!(&bytes[..2], b"ok");
    }
}
