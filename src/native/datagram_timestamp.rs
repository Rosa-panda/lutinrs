//! Local kernel receive timestamps for one caller-owned, connected UDP socket.
use core::{ffi::c_void, mem::size_of, ptr};
use std::{
    io,
    net::UdpSocket,
    os::fd::{AsFd, AsRawFd, BorrowedFd},
};

const SOL_SOCKET: i32 = 1;
const SO_TIMESTAMPNS_NEW: i32 = 64;
const MSG_CTRUNC: i32 = 8;
const MSG_TRUNC: i32 = 0x20;
const MSG_DONTWAIT: i32 = 0x40;
const CMSG_HEADER: usize = size_of::<usize>() + 8;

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
    ancillary: *mut c_void,
    ancillary_len: usize,
    flags: i32,
}
const _: () = {
    let word = size_of::<usize>();
    assert!(size_of::<Iovec>() == 2 * word);
    assert!(size_of::<Message>() == 7 * word);
    assert!(core::mem::offset_of!(Message, iov) == 2 * word);
    assert!(core::mem::offset_of!(Message, ancillary) == 4 * word);
    assert!(core::mem::offset_of!(Message, flags) == 6 * word);
};

#[link(name = "c")]
unsafe extern "C" {
    fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
    fn recvmsg(fd: i32, message: *mut Message, flags: i32) -> isize;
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
pub struct ReceivedDatagram {
    /// Bytes written into the caller-supplied buffer.
    pub copied: usize,
    /// The native stack discarded the remainder of this datagram.
    pub payload_truncated: bool,
    pub stamp: DatagramStamp,
}

/// One application-owned UDP socket, with only the per-socket software
/// timestamp option enabled. Does not bind, connect, scan or send packets.
pub struct TimestampedUdp(UdpSocket);
impl TimestampedUdp {
    /// Opt in on a socket already connected by the application. The option
    /// applies to its native descriptor and any duplicated aliases, which
    /// must not concurrently reconfigure or receive from this socket.
    /// No fallback to the legacy 32-bit timestamp layout is attempted.
    pub fn new(socket: UdpSocket) -> Result<Self, (UdpSocket, io::Error)> {
        if let Err(error) = socket.peer_addr() {
            return Err((socket, error));
        }
        let enabled = 1_i32;
        // SAFETY: own native fd, exact option, initialized int and socklen_t.
        if unsafe {
            setsockopt(
                socket.as_raw_fd(),
                SOL_SOCKET,
                SO_TIMESTAMPNS_NEW,
                ptr::from_ref(&enabled).cast(),
                size_of::<i32>() as u32,
            )
        } != 0
        {
            return Err((socket, io::Error::last_os_error()));
        }
        Ok(Self(socket))
    }

    /// Nonblocking for this receive only. None means there is no ready
    /// datagram, not that the app received an empty valid datagram.
    /// MSG_TRUNC and MSG_CTRUNC remain independent observations.
    pub fn try_receive(&mut self, dest: &mut [u8]) -> io::Result<Option<ReceivedDatagram>> {
        // A word-aligned, zero-initialized ancillary area: native padding
        // is never interpreted as a timestamp or exposed to callers.
        let mut ancillary = [0_usize; 16];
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
        if count as usize > dest.len() || message.ancillary_len > size_of_val(&ancillary) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "native datagram footprint exceeded its destination",
            ));
        }
        let stamp = if message.flags & MSG_CTRUNC != 0 {
            DatagramStamp::TruncatedControl
        } else {
            // SAFETY: native reported a validated length in this initialized buffer.
            let bytes = unsafe {
                core::slice::from_raw_parts(ancillary.as_ptr().cast(), message.ancillary_len)
            };
            parse_stamp(bytes)
        };
        Ok(Some(ReceivedDatagram {
            copied: count as usize,
            payload_truncated: message.flags & MSG_TRUNC != 0,
            stamp,
        }))
    }
}
impl AsFd for TimestampedUdp {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

fn parse_stamp(mut bytes: &[u8]) -> DatagramStamp {
    let word = size_of::<usize>();
    let mut known = None;
    while !bytes.is_empty() {
        let Some(header) = bytes.get(..CMSG_HEADER) else {
            return DatagramStamp::InvalidControl;
        };
        let len = usize::from_ne_bytes(header[..word].try_into().unwrap());
        if len < CMSG_HEADER || len > bytes.len() {
            return DatagramStamp::InvalidControl;
        }
        let level = i32::from_ne_bytes(header[word..word + 4].try_into().unwrap());
        let kind = i32::from_ne_bytes(header[word + 4..word + 8].try_into().unwrap());
        if level == SOL_SOCKET && kind == SO_TIMESTAMPNS_NEW {
            if known.is_some() || len != CMSG_HEADER + 16 {
                return DatagramStamp::InvalidControl;
            }
            let ts = &bytes[CMSG_HEADER..len];
            let seconds = i64::from_ne_bytes(ts[..8].try_into().unwrap());
            let nanoseconds = i64::from_ne_bytes(ts[8..].try_into().unwrap());
            if !(0..1_000_000_000).contains(&nanoseconds) {
                return DatagramStamp::InvalidControl;
            }
            known = Some(DatagramRealtime {
                seconds,
                nanoseconds: nanoseconds as u32,
            });
        }
        let aligned = (len + word - 1) & !(word - 1);
        // A final native record may omit trailing alignment padding.
        bytes = &bytes[aligned.min(bytes.len())..];
    }
    known.map_or(DatagramStamp::Absent, DatagramStamp::Realtime)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            parse_stamp(&record),
            DatagramStamp::Realtime(DatagramRealtime {
                seconds: -1,
                nanoseconds: 999_999_999
            })
        );
        assert_eq!(
            parse_stamp(&record[..record.len() - 1]),
            DatagramStamp::InvalidControl
        );
        assert_eq!(
            parse_stamp(&[record.as_slice(), &record].concat()),
            DatagramStamp::InvalidControl
        );
        let last = record.len() - 8;
        record[last..].copy_from_slice(&1_000_000_000_i64.to_ne_bytes());
        assert_eq!(parse_stamp(&record), DatagramStamp::InvalidControl);
        assert_eq!(parse_stamp(&[]), DatagramStamp::Absent);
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
