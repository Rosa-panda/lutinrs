//! Length-checked Linux/Bionic TCP_INFO on a borrowed, application-owned stream.
use core::{ffi::c_void, num::NonZeroU32};
use std::{io, net::TcpStream, os::fd::AsRawFd, time::Duration};

const IPPROTO_TCP: i32 = 6;
const TCP_INFO: i32 = 11;
const TCP_USER_TIMEOUT: i32 = 18;
const TCP_NOTSENT_LOWAT: i32 = 25;
const LEGACY_PREFIX: usize = 104;
const REQUESTED_PREFIX: usize = 152;

#[link(name = "c")]
unsafe extern "C" {
    fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, len: u32) -> i32;
    fn getsockopt(fd: i32, level: i32, option: i32, value: *mut c_void, len: *mut u32) -> i32;
}

/// One kernel snapshot of an application-owned TCP stream. Estimates and
/// counters are local TCP stack observations, not remote application signals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TcpTransportInfo {
    /// Raw Linux TCP connection state; unknown future values are preserved.
    pub state: u8,
    /// The kernel's nonzero smoothed RTT estimate, not application round-trip time.
    pub smoothed_rtt: Option<Duration>,
    /// Raw scaled variation estimate. May hold a kernel default before the
    /// first RTT sample; use only alongside a present smoothed estimate.
    pub rtt_variation: Duration,
    /// Number of packets outstanding according to the kernel.
    pub unacknowledged_packets: u32,
    /// Congestion window measured in segments, not in bytes.
    pub congestion_window_segments: u32,
    /// Kernel TCP retransmission counter (can wrap).
    pub total_retransmissions: u32,
    /// Cumulative acknowledged bytes, including any sequence-space accounting
    /// the kernel uses. None means this kernel did not return the field.
    pub bytes_acknowledged: Option<u64>,
    pub bytes_received: Option<u64>,
    /// Bytes queued for TCP but not yet transmitted. None is not zero.
    pub unsent_bytes: Option<u32>,
    /// None if the field is absent or the kernel has no minimum RTT sample.
    pub minimum_rtt: Option<Duration>,
}

/// Read the kernel's TCP_INFO for this app-owned stream. No traffic is sent,
/// no options are changed, and no socket or global state is retained.
pub fn tcp_transport_info(stream: &TcpStream) -> io::Result<TcpTransportInfo> {
    // Only fixed-width fields from the UAPI prefix are read; no Rust layout
    // is passed as a kernel struct and bitfields are deliberately skipped.
    let mut bytes = [0_u8; REQUESTED_PREFIX];
    let mut size = bytes.len() as u32;
    // SAFETY: libc writes at most the requested prefix on the borrowed
    // stream; socket option length uses socklen_t (32-bit on these ABIs).
    if unsafe {
        getsockopt(
            stream.as_raw_fd(),
            IPPROTO_TCP,
            TCP_INFO,
            bytes.as_mut_ptr().cast(),
            &mut size,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    let initialized = bytes.get(..size as usize).ok_or_else(bad_prefix)?;
    decode(initialized)
}

/// Read this socket's configured transport timeout. None is the kernel
/// default, not an assertion that the connection never times out.
pub fn tcp_user_timeout(stream: &TcpStream) -> io::Result<Option<Duration>> {
    let mut value = 0_i32;
    let mut size = size_of::<i32>() as u32;
    // SAFETY: Bionic's TCP option returns a signed int in milliseconds.
    if unsafe {
        getsockopt(
            stream.as_raw_fd(),
            IPPROTO_TCP,
            TCP_USER_TIMEOUT,
            (&mut value as *mut i32).cast(),
            &mut size,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    if size != size_of::<i32>() as u32 || value < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid TCP_USER_TIMEOUT readback",
        ));
    }
    Ok((value != 0).then(|| Duration::from_millis(value as u64)))
}

/// Apply TCP_USER_TIMEOUT only to this application's stream. None resets it
/// to the kernel default. Durations must be positive whole milliseconds and
/// fit the kernel's signed option; no rounding or saturation is performed.
///
/// This is transport policy for unacknowledged data or a closed peer receive
/// window, not an idle, connect, socket I/O, or application request deadline.
/// It changes the socket shared by cloned handles; serialize policy changes.
pub fn set_tcp_user_timeout(stream: &TcpStream, timeout: Option<Duration>) -> io::Result<()> {
    let value = user_timeout_milliseconds(timeout)?;
    // SAFETY: the option takes an initialized signed int on this live socket.
    if unsafe {
        setsockopt(
            stream.as_raw_fd(),
            IPPROTO_TCP,
            TCP_USER_TIMEOUT,
            (&value as *const i32).cast(),
            size_of::<i32>() as u32,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Read the stream-specific TCP_NOTSENT_LOWAT override in bytes. None
/// means the socket inherits the kernel setting, not a zero byte limit.
pub fn tcp_notsent_low_watermark(stream: &TcpStream) -> io::Result<Option<NonZeroU32>> {
    let mut value: i32 = 0;
    let mut size = size_of::<i32>() as u32;
    // SAFETY: Linux/Bionic copies one C int from this live stream.
    if unsafe {
        getsockopt(
            stream.as_raw_fd(),
            IPPROTO_TCP,
            TCP_NOTSENT_LOWAT,
            (&mut value as *mut i32).cast(),
            &mut size,
        )
    } != 0 {
        return Err(io::Error::last_os_error());
    }
    if size != size_of::<i32>() as u32 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid TCP_NOTSENT_LOWAT option width",
        ));
    }
    // The socket's internal threshold is u32; preserve all 32 bits of
    // the kernel's signed C-int transport, unlike TCP_USER_TIMEOUT.
    Ok(NonZeroU32::new(u32::from_ne_bytes(value.to_ne_bytes())))
}

/// Set this app's stream-specific unsent-data low-water mark. None
/// removes the per-socket override. Affects all clones of this socket,
/// but does not change sysctls, buffer sizes or congestion control.
/// This influences writable readiness; it is not a hard byte cap or an
/// application deadline. Serialize policy changes on a shared socket.
pub fn set_tcp_notsent_low_watermark(
    stream: &TcpStream,
    threshold: Option<NonZeroU32>,
) -> io::Result<()> {
    let bits = threshold.map_or(0, NonZeroU32::get);
    let value = i32::from_ne_bytes(bits.to_ne_bytes());
    // SAFETY: exact C-int option on this app's live TcpStream.
    if unsafe {
        setsockopt(
            stream.as_raw_fd(),
            IPPROTO_TCP,
            TCP_NOTSENT_LOWAT,
            (&value as *const i32).cast(),
            size_of::<i32>() as u32,
        )
    } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn user_timeout_milliseconds(timeout: Option<Duration>) -> io::Result<i32> {
    let Some(timeout) = timeout else {
        return Ok(0);
    };
    match i32::try_from(timeout.as_millis()) {
        Ok(ms) if ms > 0 && timeout.subsec_nanos().is_multiple_of(1_000_000) => Ok(ms),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a positive whole millisecond TCP timeout that fits i32",
        )),
    }
}

fn bad_prefix() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid TCP_INFO prefix length")
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_ne_bytes(
        bytes.get(offset..offset + 8)?.try_into().ok()?,
    ))
}

fn decode(bytes: &[u8]) -> io::Result<TcpTransportInfo> {
    if bytes.len() < LEGACY_PREFIX {
        return Err(bad_prefix());
    }
    let u32_at = |offset| read_u32(bytes, offset).ok_or_else(bad_prefix);
    let micros = |value| Duration::from_micros(u64::from(value));
    let rtt = u32_at(68)?;
    Ok(TcpTransportInfo {
        state: bytes[0],
        smoothed_rtt: (rtt != 0).then(|| micros(rtt)),
        rtt_variation: micros(u32_at(72)?),
        unacknowledged_packets: u32_at(24)?,
        congestion_window_segments: u32_at(80)?,
        total_retransmissions: u32_at(100)?,
        bytes_acknowledged: read_u64(bytes, 120),
        bytes_received: read_u64(bytes, 128),
        unsent_bytes: read_u32(bytes, 144),
        minimum_rtt: read_u32(bytes, 148)
            .filter(|value| *value != u32::MAX)
            .map(micros),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::{Ipv4Addr, TcpListener},
    };

    #[test]
    fn policy_bounds_and_socket_alias_readback_are_exact() {
        assert!(user_timeout_milliseconds(Some(Duration::ZERO)).is_err());
        assert!(user_timeout_milliseconds(Some(Duration::from_micros(1001))).is_err());
        assert!(
            user_timeout_milliseconds(Some(Duration::from_millis(i32::MAX as u64 + 1))).is_err()
        );
        assert_eq!(
            user_timeout_milliseconds(Some(Duration::from_millis(i32::MAX as u64))).unwrap(),
            i32::MAX
        );
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let alias = sender.try_clone().unwrap();
        let (other, _) = listener.accept().unwrap();
        let custom = Duration::from_millis(2_375);
        assert_eq!(tcp_user_timeout(&alias).unwrap(), None);
        set_tcp_user_timeout(&sender, Some(custom)).unwrap();
        assert_eq!(tcp_user_timeout(&alias).unwrap(), Some(custom));
        assert_eq!(tcp_user_timeout(&other).unwrap(), None);
        assert!(set_tcp_user_timeout(&sender, Some(Duration::ZERO)).is_err());
        assert_eq!(tcp_user_timeout(&alias).unwrap(), Some(custom));
        set_tcp_user_timeout(&sender, None).unwrap();
        assert_eq!(tcp_user_timeout(&alias).unwrap(), None);
    }

    #[test]
    fn notsent_override_is_inherited_on_zero_and_unsigned_bits_survive_readback() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let alias = sender.try_clone().unwrap();
        let (peer, _) = listener.accept().unwrap();
        assert_eq!(tcp_notsent_low_watermark(&sender).unwrap(), None);
        for width in [1, 4096, 0x8000_0000, u32::MAX] {
            let limit = NonZeroU32::new(width);
            set_tcp_notsent_low_watermark(&sender, limit).unwrap();
            assert_eq!(tcp_notsent_low_watermark(&alias).unwrap(), limit);
            assert_eq!(tcp_notsent_low_watermark(&peer).unwrap(), None);
        }
        set_tcp_notsent_low_watermark(&sender, None).unwrap();
        assert_eq!(tcp_notsent_low_watermark(&alias).unwrap(), None);
    }

    #[test]
    fn decodes_only_fields_present_in_returned_prefix() {
        let mut raw = [0_u8; REQUESTED_PREFIX];
        raw[0] = 253;
        raw[68..72].copy_from_slice(&1500_u32.to_ne_bytes());
        raw[148..152].copy_from_slice(&u32::MAX.to_ne_bytes());
        assert_eq!(
            decode(&raw).unwrap().smoothed_rtt,
            Some(Duration::from_micros(1500))
        );
        assert_eq!(decode(&raw).unwrap().minimum_rtt, None);
        raw[120..128].copy_from_slice(&0x0000_0102_0304_0506_u64.to_ne_bytes());
        assert!(decode(&raw[..103]).is_err());
        let legacy = decode(&raw[..104]).unwrap();
        assert_eq!(legacy.state, 253);
        assert_eq!(legacy.smoothed_rtt, Some(Duration::from_micros(1500)));
        assert_eq!(legacy.bytes_acknowledged, None);
        assert_eq!(decode(&raw[..127]).unwrap().bytes_acknowledged, None);
        let extended = decode(&raw[..128]).unwrap();
        assert_eq!(extended.bytes_acknowledged, Some(0x0000_0102_0304_0506));
        assert_eq!(extended.bytes_received, None);
        assert_eq!(decode(&raw).unwrap().unsent_bytes, Some(0));
    }

    #[test]
    fn kernel_local_stream_reports_at_least_the_delivered_bytes() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut receiver, _) = listener.accept().unwrap();
        sender
            .set_write_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let before = tcp_transport_info(&receiver).unwrap();
        assert_eq!(before.state, 1);
        assert!(before.congestion_window_segments > 0);
        sender.write_all(b"testing").unwrap();
        let mut data = [0_u8; 7];
        receiver.read_exact(&mut data).unwrap();
        assert_eq!(&data, b"testing");
        let after = tcp_transport_info(&receiver).unwrap();
        assert_eq!(
            after.bytes_received.unwrap() - before.bytes_received.unwrap(),
            7
        );
    }
}
