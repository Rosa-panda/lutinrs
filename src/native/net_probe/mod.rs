//! Network diagnostics for a worker thread (`net-tools`, Linux/Android, no root).
//! Android apps need `android.permission.INTERNET`. Use only on endpoints and local
//! networks you have permission to test. No built-in servers, shell commands or UI.
//!
//! ```no_run
//! use lutin_android_bridge::native::net_probe::{Probe, PingOptions};
//! use std::{net::Ipv4Addr, time::Duration};
//! let probe = Probe::default().timeout(Duration::from_secs(10));
//! let stats = probe.ping(Ipv4Addr::LOCALHOST.into(), PingOptions::default(),
//!     |sample| println!("{:?}", sample.rtt))?;
//! println!("lost {} of {}", stats.sent - stats.received, stats.sent);
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! With `task::TaskContext`, bind `let stop = || ctx.canceled();` and use
//! `Probe::default().cancel_if(&stop)`. All calls on that probe share one deadline
//! (30 s from construction by default). Callbacks run inline: keep them short.
//! Cancellation returns `Interrupted`, total deadline `TimedOut`, not a negative
//! observation. Owned sockets close on return; waits check cancellation at least
//! every 10 ms, subject to scheduling. Only system resolution needs a helper thread.
//! By default sockets follow system routes (including VPN). On Android pass
//! `.on_socket(&|fd| vpn.protect(fd))` to opt out **before** connecting/sending.
//! System resolution uses OS policy regardless. Other targets support subnet math
//! and system resolution only. Linux ping requires an allowed `ping_group_range`.
mod dns;
mod lan;
mod path;
#[cfg(any(target_os = "linux", target_os = "android"))]
mod sys;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
#[path = "unsupported.rs"]
mod sys;
mod tcp;

pub use dns::*;
pub use lan::*;
pub use path::*;
use std::{
    io::{self, ErrorKind},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, UdpSocket},
    time::{Duration, Instant},
};
use sys::Interest;
pub use tcp::*;

/// A shared time budget and optional hooks, not a worker or a socket pool.
pub struct Probe<'a> {
    start: Instant,
    budget: Duration,
    stop: &'a dyn Fn() -> bool,
    #[cfg(unix)]
    protect: &'a dyn Fn(std::os::fd::BorrowedFd<'_>) -> bool,
}
impl Default for Probe<'_> {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            budget: Duration::from_secs(30),
            stop: &|| false,
            #[cfg(unix)]
            protect: &|_| true,
        }
    }
}
impl<'a> Probe<'a> {
    /// Change the total budget without restarting the clock.
    /// ```
    /// use lutin_android_bridge::native::net_probe::Probe;
    /// let probe = Probe::default().timeout(std::time::Duration::from_secs(5));
    /// ```
    pub fn timeout(mut self, total: Duration) -> Self {
        self.budget = total;
        self
    }
    /// Share a cancellation check across calls, without depending on a UI thread.
    /// ```
    /// use lutin_android_bridge::native::net_probe::Probe;
    /// let stop = || true;
    /// let err = Probe::default().cancel_if(&stop).resolve("localhost", |_| {}).unwrap_err();
    /// assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
    /// ```
    pub fn cancel_if(mut self, canceled: &'a dyn Fn() -> bool) -> Self {
        self.stop = canceled;
        self
    }
    /// Return false to abort before network traffic. Do not retain or close the fd.
    /// The OS resolver is outside this hook; use [`Probe::dns`] for protected DNS.
    /// ```
    /// use lutin_android_bridge::native::net_probe::Probe;
    /// let probe = Probe::default().on_socket(&|fd| { println!("{fd:?}"); true });
    /// ```
    #[cfg(unix)]
    pub fn on_socket(mut self, callback: &'a dyn Fn(std::os::fd::BorrowedFd<'_>) -> bool) -> Self {
        self.protect = callback;
        self
    }
    fn remaining(&self) -> io::Result<Duration> {
        if (self.stop)() {
            return Err(io::Error::new(ErrorKind::Interrupted, "probe canceled"));
        }
        let left = self.budget.saturating_sub(self.start.elapsed());
        if left.is_zero() {
            return Err(io::Error::new(ErrorKind::TimedOut, "probe exceeded its total time limit"));
        }
        Ok(left)
    }
    fn deadline(&self, timeout: Duration) -> io::Result<Instant> {
        let span = timeout.min(self.remaining()?);
        Instant::now()
            .checked_add(span)
            .ok_or_else(|| input("probe time limit is too long; shorten it"))
    }
    // One poll, including error/hangup wakeups. Never retry a user cancellation.
    fn poll(&self, interests: &mut [Interest], until: Instant) -> io::Result<()> {
        let wait = self
            .remaining()?
            .min(until.saturating_duration_since(Instant::now()))
            .min(SLICE);
        sys::wait(interests, wait)?;
        self.remaining().map(|_| ())
    }
    fn ready(&self, mut interest: Interest, until: Instant) -> io::Result<bool> {
        while Instant::now() < until {
            self.poll(std::slice::from_mut(&mut interest), until)?;
            if interest.ready() {
                return Ok(true);
            }
        }
        self.remaining()?;
        Ok(false)
    }
    fn udp(&self, remote: SocketAddr) -> io::Result<UdpSocket> {
        let local = if remote.is_ipv4() {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V6(Ipv6Addr::UNSPECIFIED)
        };
        let socket = sys::udp(self, local)?;
        socket.connect(remote)?;
        Ok(socket)
    }
}
const SLICE: Duration = Duration::from_millis(10);
fn input(reason: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, reason)
}
fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, reason)
}
fn retry(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}
fn target(ip: IpAddr) -> io::Result<()> {
    if ip.is_unspecified()
        || ip.is_multicast()
        || ip == Ipv4Addr::BROADCAST
        || matches!(ip, IpAddr::V6(a) if a.to_ipv4_mapped().is_some())
    {
        return Err(input("give a unicast IPv4 or native IPv6 target address"));
    }
    Ok(())
}

/// Inclusive interval; `last` is the broadcast address for IPv4 prefixes below /31.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Subnet {
    pub prefix: u8,
    pub mask: IpAddr,
    pub network: IpAddr,
    pub last: IpAddr,
    pub first_host: IpAddr,
    pub last_host: IpAddr,
}
/// IPv4 /31 and /32 use all addresses. IPv6 has no broadcast address.
/// ```
/// use lutin_android_bridge::native::net_probe::subnet;
/// let lan = subnet([192,168,1,42].into(), 24).unwrap();
/// assert_eq!(lan.network.to_string(), "192.168.1.0");
/// ```
pub fn subnet(ip: IpAddr, prefix: u8) -> io::Result<Subnet> {
    let (value, bits) = match ip {
        IpAddr::V4(a) => (u128::from(u32::from(a)), 32),
        IpAddr::V6(a) => (u128::from(a), 128),
    };
    if prefix > bits {
        return Err(input("prefix must be 0..=32 for IPv4 and 0..=128 for IPv6"));
    }
    let addr = |n| {
        if bits == 32 {
            IpAddr::V4(Ipv4Addr::from(n as u32))
        } else {
            IpAddr::V6(Ipv6Addr::from(n))
        }
    };
    let mask = u128::MAX.checked_shl(u32::from(bits - prefix)).unwrap_or(0);
    let first = value & mask;
    let last = value | !mask;
    let skip = u128::from(bits == 32 && prefix < 31);
    Ok(Subnet {
        prefix,
        mask: addr(mask),
        network: addr(first),
        last: addr(last),
        first_host: addr(first + skip),
        last_host: addr(last - skip),
    })
}
