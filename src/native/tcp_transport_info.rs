//! Length-checked Linux/Bionic TCP_INFO on a borrowed, application-owned stream.
use core::{ffi::c_void, num::NonZeroU32};
use std::{io, net::TcpStream, os::fd::AsRawFd, time::Duration};

const SOL_SOCKET: i32 = 1;
const SO_SNDBUF: i32 = 7;
const SO_RCVBUF: i32 = 8;
const SO_KEEPALIVE: i32 = 9;
const SO_MEMINFO: i32 = 55;
const IPPROTO_TCP: i32 = 6;
const TCP_KEEPIDLE: i32 = 4;
const TCP_KEEPINTVL: i32 = 5;
const TCP_KEEPCNT: i32 = 6;
const TCP_INFO: i32 = 11;
const TCP_USER_TIMEOUT: i32 = 18;
const TCP_NOTSENT_LOWAT: i32 = 25;
// Linux this module is built for the four Android ABI-compatible
// architectures. Android uses a C int command while glibc uses c_ulong.
#[cfg(target_os = "android")]
type IoctlCommand = i32;
#[cfg(target_os = "linux")]
type IoctlCommand = core::ffi::c_ulong;
const SIOCINQ: IoctlCommand = 0x541b;
const SIOCOUTQ: IoctlCommand = 0x5411;
const LEGACY_PREFIX: usize = 104;
const REQUESTED_PREFIX: usize = 192;

#[link(name = "c")]
unsafe extern "C" {
    fn setsockopt(fd: i32, level: i32, option: i32, value: *const c_void, len: u32) -> i32;
    fn getsockopt(fd: i32, level: i32, option: i32, value: *mut c_void, len: *mut u32) -> i32;
    fn ioctl(fd: i32, command: IoctlCommand, ...) -> i32;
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
    /// Total kernel send-busy time, including the two limited categories.
    /// None means the field was not returned, not that the socket was idle.
    pub busy_sending: Option<Duration>,
    /// Time sending was limited by the peer's advertised receive window.
    pub receive_window_limited: Option<Duration>,
    /// Time sending was limited by the local send buffer.
    pub send_buffer_limited: Option<Duration>,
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

/// Kernel memory/accounting fields for the borrowed app-owned TCP socket.
/// Queue allocations and backlog bytes are not wire payload sizes or RSS.
/// None on a trailing field means the kernel did not report it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct TcpSocketMemory {
    pub receive_allocated_bytes: u32,
    pub receive_limit_bytes: u32,
    pub write_allocated_bytes: u32,
    pub send_limit_bytes: u32,
    pub forward_allocated_bytes: Option<u32>,
    pub write_queued_bytes: Option<u32>,
    pub option_memory_bytes: Option<u32>,
    pub backlog_bytes: Option<u32>,
    pub socket_drops: Option<u32>,
}

/// Read the kernel's configured limits for the app stream. Linux's
/// buffer limits are accounting budgets; this is not queued payload size.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TcpSocketBufferLimits {
    pub receive_bytes: NonZeroU32,
    pub send_bytes: NonZeroU32,
}

/// This uses the independent SO_RCVBUF and SO_SNDBUF getters and remains
/// useful when the kernel does not offer SO_MEMINFO.
pub fn tcp_socket_buffer_limits(stream: &TcpStream) -> io::Result<TcpSocketBufferLimits> {
    let positive = |option| {
        let value = read_tcp_c_int(stream, SOL_SOCKET, option)?;
        u32::try_from(value)
            .ok()
            .and_then(NonZeroU32::new)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid TCP buffer limit"))
    };
    Ok(TcpSocketBufferLimits {
        receive_bytes: positive(SO_RCVBUF)?,
        send_bytes: positive(SO_SNDBUF)?,
    })
}

/// Read Linux SO_MEMINFO on this stream only. No changes to buffer sizes,
/// no traffic, and no other socket is queried. Unsupported kernels return
/// their native socket error rather than a fabricated all-zero snapshot.
pub fn tcp_socket_memory(stream: &TcpStream) -> io::Result<TcpSocketMemory> {
    let mut record = [0_u8; 9 * size_of::<u32>()];
    let mut length = record.len() as u32;
    // SAFETY: writable size-limited record, exact Bionic socklen_t and
    // borrowed app-owned stream retained across the native call.
    if unsafe {
        getsockopt(
            stream.as_raw_fd(), SOL_SOCKET, SO_MEMINFO, record.as_mut_ptr().cast(), &mut length,
        )
    } != 0 {
        return Err(io::Error::last_os_error());
    }
    let returned = record.get(..length as usize).ok_or_else(invalid_socket_memory)?;
    decode_socket_memory(returned)
}

fn invalid_socket_memory() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid SO_MEMINFO returned prefix")
}

fn decode_socket_memory(record: &[u8]) -> io::Result<TcpSocketMemory> {
    if record.len() < 4 * size_of::<u32>()
        || record.len() > 9 * size_of::<u32>()
        || !record.len().is_multiple_of(size_of::<u32>())
    {
        return Err(invalid_socket_memory());
    }
    let field = |position: usize| {
        let i = position * size_of::<u32>();
        let word: [u8; 4] = record.get(i..i + 4)?.try_into().ok()?;
        Some(u32::from_ne_bytes(word))
    };
    Ok(TcpSocketMemory {
        receive_allocated_bytes: field(0).ok_or_else(invalid_socket_memory)?,
        receive_limit_bytes: field(1).ok_or_else(invalid_socket_memory)?,
        write_allocated_bytes: field(2).ok_or_else(invalid_socket_memory)?,
        send_limit_bytes: field(3).ok_or_else(invalid_socket_memory)?,
        forward_allocated_bytes: field(4),
        write_queued_bytes: field(5),
        option_memory_bytes: field(6),
        backlog_bytes: field(7),
        socket_drops: field(8),
    })
}

/// Point-in-time data queued for this app's TCP stream. Each side is
/// sampled separately, not atomically; use for observation, not admission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TcpQueueDepth {
    /// Payload currently readable without consuming it. Zero is not EOF.
    pub readable_payload_bytes: u32,
    /// Local TCP send sequence bytes outstanding (including unsent bytes).
    /// This is not just unsent payload and is not a delivery receipt.
    pub outstanding_send_bytes: u32,
}

/// Read the app's own TCP queue counters without receiving or sending a
/// byte. SIOCINQ/SIOCOUTQ are fixed operations, not caller-supplied ioctls.
pub fn tcp_queue_depth(stream: &TcpStream) -> io::Result<TcpQueueDepth> {
    Ok(TcpQueueDepth {
        readable_payload_bytes: read_queue_count(stream, SIOCINQ)?,
        outstanding_send_bytes: read_queue_count(stream, SIOCOUTQ)?,
    })
}

fn read_queue_count(stream: &TcpStream, command: IoctlCommand) -> io::Result<u32> {
    let mut count = 0_i32;
    // SAFETY: only the two fixed TCP queue operations are passed, both
    // writing one signed C int to the exact argument slot.
    if unsafe { ioctl(stream.as_raw_fd(), command, &mut count as *mut i32) } < 0 {
        return Err(io::Error::last_os_error());
    }
    u32::try_from(count).map_err(|_| {
        io::Error::new(io::ErrorKind::InvalidData, "negative kernel TCP queue counter")
    })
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

/// Effective values as reported by Linux for this stream. Individual
/// options are read separately; this is not an atomic policy snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TcpKeepalive {
    pub enabled: bool,
    pub idle: Duration,
    pub interval: Duration,
    pub probes: NonZeroU32,
}

/// A single app-owned policy change, not a multi-syscall transaction.
/// Changing an idle/interval/count override does not enable keepalive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TcpKeepaliveOption {
    Enabled(bool),
    Idle(Duration),
    Interval(Duration),
    Probes(NonZeroU32),
}

pub fn tcp_keepalive(stream: &TcpStream) -> io::Result<TcpKeepalive> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid TCP keepalive readback");
    let enabled = match read_tcp_c_int(stream, SOL_SOCKET, SO_KEEPALIVE)? {
        0 => false,
        1 => true,
        _ => return Err(invalid()),
    };
    let positive = |name| {
        let value = read_tcp_c_int(stream, IPPROTO_TCP, name)?;
        u32::try_from(value)
            .ok()
            .and_then(NonZeroU32::new)
            .ok_or_else(invalid)
    };
    Ok(TcpKeepalive {
        enabled,
        idle: Duration::from_secs(u64::from(positive(TCP_KEEPIDLE)?.get())),
        interval: Duration::from_secs(u64::from(positive(TCP_KEEPINTVL)?.get())),
        probes: positive(TCP_KEEPCNT)?,
    })
}

/// Apply exactly one option to the supplied app-owned TCP socket. Whole
/// seconds only: there is no implicit duration rounding. Socket clones
/// share changes; serialize policy writes. Keepalive is transport-level,
/// not an application heartbeat, connect timer or request deadline.
pub fn set_tcp_keepalive(stream: &TcpStream, option: TcpKeepaliveOption) -> io::Result<()> {
    let (level, name, value) = keepalive_option(option)?;
    // SAFETY: exact initialized C int on the caller's live TcpStream.
    if unsafe {
        setsockopt(
            stream.as_raw_fd(), level, name, (&value as *const i32).cast(),
            size_of::<i32>() as u32,
        )
    } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn keepalive_option(option: TcpKeepaliveOption) -> io::Result<(i32, i32, i32)> {
    const MAX_SECONDS: u64 = 32_767;
    const MAX_PROBES: u32 = 127;
    let invalid = || io::Error::new(
        io::ErrorKind::InvalidInput,
        "TCP keepalive requires 1..32767 whole seconds or 1..127 probes",
    );
    let exact_seconds = |duration: Duration| {
        if (1..=MAX_SECONDS).contains(&duration.as_secs()) && duration.subsec_nanos() == 0 {
            Ok(duration.as_secs() as i32)
        } else {
            Err(invalid())
        }
    };
    match option {
        TcpKeepaliveOption::Enabled(enabled) => Ok((SOL_SOCKET, SO_KEEPALIVE, i32::from(enabled))),
        TcpKeepaliveOption::Idle(duration) => Ok((IPPROTO_TCP, TCP_KEEPIDLE, exact_seconds(duration)?)),
        TcpKeepaliveOption::Interval(duration) => {
            Ok((IPPROTO_TCP, TCP_KEEPINTVL, exact_seconds(duration)?))
        }
        TcpKeepaliveOption::Probes(probes) if probes.get() <= MAX_PROBES => {
            Ok((IPPROTO_TCP, TCP_KEEPCNT, probes.get() as i32))
        }
        TcpKeepaliveOption::Probes(_) => Err(invalid()),
    }
}

fn read_tcp_c_int(stream: &TcpStream, level: i32, name: i32) -> io::Result<i32> {
    let mut value = 0_i32;
    let mut length = size_of::<i32>() as u32;
    // SAFETY: a writable fixed-size C int on a live app-owned socket.
    if unsafe {
        getsockopt(
            stream.as_raw_fd(), level, name, (&mut value as *mut i32).cast(), &mut length,
        )
    } != 0 {
        return Err(io::Error::last_os_error());
    }
    if length != size_of::<i32>() as u32 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid TCP socket integer option width"));
    }
    Ok(value)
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
        busy_sending: read_u64(bytes, 168).map(Duration::from_micros),
        receive_window_limited: read_u64(bytes, 176).map(Duration::from_micros),
        send_buffer_limited: read_u64(bytes, 184).map(Duration::from_micros),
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
    fn keepalive_changes_one_setting_at_a_time_and_only_the_owned_socket() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let alias = sender.try_clone().unwrap();
        let (peer, _) = listener.accept().unwrap();
        let initial = tcp_keepalive(&alias).unwrap();
        let initial_peer = tcp_keepalive(&peer).unwrap();
        let probes = NonZeroU32::new(7).unwrap();
        assert!(set_tcp_keepalive(&sender, TcpKeepaliveOption::Idle(Duration::ZERO)).is_err());
        assert!(set_tcp_keepalive(&sender, TcpKeepaliveOption::Idle(Duration::from_millis(1500))).is_err());
        assert!(set_tcp_keepalive(&sender, TcpKeepaliveOption::Probes(NonZeroU32::new(128).unwrap())).is_err());
        assert_eq!(tcp_keepalive(&alias).unwrap(), initial);
        set_tcp_keepalive(&sender, TcpKeepaliveOption::Idle(Duration::from_secs(37))).unwrap();
        set_tcp_keepalive(&sender, TcpKeepaliveOption::Interval(Duration::from_secs(9))).unwrap();
        set_tcp_keepalive(&sender, TcpKeepaliveOption::Probes(probes)).unwrap();
        let tuned = tcp_keepalive(&alias).unwrap();
        assert_eq!(tuned, TcpKeepalive {
            enabled: initial.enabled,
            idle: Duration::from_secs(37),
            interval: Duration::from_secs(9),
            probes,
        });
        set_tcp_keepalive(&sender, TcpKeepaliveOption::Enabled(!initial.enabled)).unwrap();
        assert_eq!(tcp_keepalive(&alias).unwrap(), TcpKeepalive { enabled: !initial.enabled, ..tuned });
        assert_eq!(tcp_keepalive(&peer).unwrap(), initial_peer);
    }

    #[test]
    fn socket_memory_uses_the_returned_prefix_and_keeps_zero_distinct_from_absent() {
        let mut raw = Vec::new();
        for value in [9_u32, 1024, u32::MAX, 4096, 0, 37, 0, 0, 0] {
            raw.extend_from_slice(&value.to_ne_bytes());
        }
        assert!(decode_socket_memory(&raw[..15]).is_err());
        assert!(decode_socket_memory(&raw[..17]).is_err());
        let brief = decode_socket_memory(&raw[..16]).unwrap();
        assert_eq!(brief.write_allocated_bytes, u32::MAX);
        assert_eq!(brief.receive_limit_bytes, 1024);
        assert_eq!(brief.send_limit_bytes, 4096);
        assert_eq!(brief.forward_allocated_bytes, None);
        let full = decode_socket_memory(&raw).unwrap();
        assert_eq!(full.forward_allocated_bytes, Some(0));
        assert_eq!(full.write_queued_bytes, Some(37));
        assert_eq!(full.socket_drops, Some(0));
    }

    #[test]
    fn socket_memory_is_readable_on_both_private_loopback_endpoints() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (peer, _) = listener.accept().unwrap();
        for stream in [&sender, &peer] {
            let stats = tcp_socket_memory(stream).unwrap();
            let limits = tcp_socket_buffer_limits(stream).unwrap();
            assert_eq!(stats.receive_limit_bytes, limits.receive_bytes.get());
            assert_eq!(stats.send_limit_bytes, limits.send_bytes.get());
        }
    }

    #[test]
    fn observing_a_local_tcp_queue_does_not_consume_its_byte() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        assert_eq!(tcp_queue_depth(&peer).unwrap().readable_payload_bytes, 0);
        sender.write_all(b"q").unwrap();
        let mut byte = [0];
        assert_eq!(peer.peek(&mut byte).unwrap(), 1);
        assert_eq!(tcp_queue_depth(&peer).unwrap().readable_payload_bytes, 1);
        assert!(tcp_queue_depth(&sender).unwrap().outstanding_send_bytes <= 1);
        peer.read_exact(&mut byte).unwrap();
        assert_eq!(&byte, b"q");
        assert_eq!(tcp_queue_depth(&peer).unwrap().readable_payload_bytes, 0);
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
    fn send_timers_preserve_truncation_zero_and_64_bit_microseconds() {
        let mut raw = [0_u8; REQUESTED_PREFIX];
        let busy = 0x1_0000_0017_u64;
        raw[168..176].copy_from_slice(&busy.to_ne_bytes());
        raw[184..192].copy_from_slice(&19_u64.to_ne_bytes());
        assert_eq!(decode(&raw[..175]).unwrap().busy_sending, None);
        let partial = decode(&raw[..176]).unwrap();
        assert_eq!(partial.busy_sending, Some(Duration::from_micros(busy)));
        assert_eq!(partial.receive_window_limited, None);
        let with_receive = decode(&raw[..184]).unwrap();
        assert_eq!(with_receive.receive_window_limited, Some(Duration::ZERO));
        assert_eq!(decode(&raw[..191]).unwrap().send_buffer_limited, None);
        assert_eq!(decode(&raw).unwrap().send_buffer_limited, Some(Duration::from_micros(19)));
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
