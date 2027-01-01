//! Raw network access on a rooted device: capture every interface, send
//! hand-made packets, filter traffic per app, and hold, rewrite or drop
//! individual packets with NFQUEUE.
//!
//! An app process cannot hold these rights, so a small helper binary shipped in
//! the APK is started through `su` and exchanges typed messages with the app.
//! Nothing the app sends is ever run as a shell command. The helper undoes every
//! rule it installed when the app closes the channel, exits or crashes.
//!
//! Setup, once per app:
//!
//! 1. `src/bin/root_helper.rs`:
//!    ```ignore
//!    fn main() -> std::io::Result<()> {
//!        lutin_android_bridge::native::root::helper_main()
//!    }
//!    ```
//! 2. `Cargo.toml`: `helpers = ["root_helper"]` in `[package.metadata.android]`.
//!
//! Then, on a worker thread (`Root::open` waits for the user to answer `su`):
//!
//! ```no_run
//! use lutin_android_bridge::native::root::*;
//! # fn demo(app_uid: u32) -> Result<(), RootError> {
//! let root = Root::open(|| false)?;
//!
//! let capture = root.capture(|frame| println!("{} bytes", frame.data.len()))?;
//!
//! // First match wins; an empty list removes all rules.
//! root.firewall(&[FirewallRule::new(
//!     PacketMatch::outbound().uid(app_uid).remote_ports(443..=443),
//!     FirewallAction::Reject,
//! )])?;
//!
//! // Lower the TTL of this app's pings; lengths and checksums are redone.
//! let pings = QueueOptions::new([PacketMatch::outbound().uid(app_uid).protocol(IpProtocol::Icmp)]);
//! let held = root.intercept(pings, |mut packet, reply| {
//!     if packet.bytes[0] >> 4 == 4 { packet.bytes[8] = 3; }
//!     let _ = reply.respond(PacketVerdict::Replace(packet.bytes));
//! })?;
//!
//! drop((capture, held)); // stop both; the firewall stays until `close`
//! root.close();
//! # Ok(()) }
//! ```
mod client;
mod helper;
mod packet;
mod queue;
mod wire;
pub use super::tun_relay::Direction;
pub use client::{Capture, Interception, PacketReply, Root};
pub use helper::helper_main;
pub use packet::seal_packet;
use std::{fmt, io, net::IpAddr, ops::RangeInclusive, time::Duration};

/// Why the channel or one of its abilities is unavailable.
#[derive(Debug)]
#[non_exhaustive]
pub enum RootError {
    /// There is no `su`: the device is not rooted.
    NotRooted,
    /// `su` exists but the user or the root manager refused, or did not answer.
    Denied(String),
    /// The APK lacks the helper binary. See the module documentation.
    MissingHelper(String),
    /// This kernel or its `iptables` lacks a feature, such as NFQUEUE.
    Unsupported(String),
    /// The cancel callback of `Root::open` returned true.
    Canceled,
    /// The helper is gone. Its rules were removed; open a new channel.
    Closed,
    Io(io::Error),
}
impl fmt::Display for RootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRooted => f.write_str("the device is not rooted (no su found)"),
            Self::Denied(s) => write!(f, "root access was not granted: {s}"),
            Self::MissingHelper(s) => write!(f, "the package has no root helper: {s}"),
            Self::Unsupported(s) => write!(f, "not supported by this device's kernel: {s}"),
            Self::Canceled => f.write_str("canceled"),
            Self::Closed => f.write_str("the root helper has exited"),
            Self::Io(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for RootError {}
impl From<io::Error> for RootError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// What the first bytes of a captured frame are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Layer {
    Ethernet = 1,
    /// Mobile data and VPN interfaces have no link header.
    Ip = 2,
    Radiotap = 3,
}
pub struct Frame<'a> {
    pub layer: Layer,
    pub outbound: bool,
    /// Kernel interface index, as in `/sys/class/net/*/ifindex`.
    pub interface: u32,
    /// Length on the wire; `data` holds at most 64 KiB of it.
    pub original: u32,
    /// Unix time.
    pub time_ns: i64,
    pub data: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum IpProtocol {
    Tcp = 1,
    Udp = 2,
    /// ICMP and ICMPv6.
    Icmp = 3,
}
/// Which packets a rule applies to. Every condition set must hold. "Remote" is
/// the other end: the destination when outbound, the source when inbound.
#[derive(Debug, Clone)]
pub struct PacketMatch {
    pub direction: Direction,
    /// Android app UID (`ApplicationInfo.uid`). Outbound only: the kernel does
    /// not know the receiving app yet when an inbound packet is filtered.
    pub uid: Option<u32>,
    pub protocol: Option<IpProtocol>,
    /// Address and prefix length.
    pub remote: Option<(IpAddr, u8)>,
    pub remote_ports: Option<RangeInclusive<u16>>,
    pub local_ports: Option<RangeInclusive<u16>>,
    /// Interface name such as `wlan0`.
    pub interface: Option<String>,
}
impl PacketMatch {
    fn new(direction: Direction) -> Self {
        Self {
            direction,
            uid: None,
            protocol: None,
            remote: None,
            remote_ports: None,
            local_ports: None,
            interface: None,
        }
    }
    /// Everything this device sends, until narrowed down.
    pub fn outbound() -> Self {
        Self::new(Direction::Outbound)
    }
    /// Everything this device receives, until narrowed down.
    pub fn inbound() -> Self {
        Self::new(Direction::Inbound)
    }
    pub fn uid(mut self, uid: u32) -> Self {
        self.uid = Some(uid);
        self
    }
    pub fn protocol(mut self, protocol: IpProtocol) -> Self {
        self.protocol = Some(protocol);
        self
    }
    pub fn remote(self, address: IpAddr) -> Self {
        self.network(address, if address.is_ipv4() { 32 } else { 128 })
    }
    pub fn network(mut self, address: IpAddr, prefix: u8) -> Self {
        self.remote = Some((address, prefix));
        self
    }
    /// TCP and UDP, unless `protocol` picks one.
    pub fn remote_ports(mut self, ports: RangeInclusive<u16>) -> Self {
        self.remote_ports = Some(ports);
        self
    }
    /// TCP and UDP, unless `protocol` picks one.
    pub fn local_ports(mut self, ports: RangeInclusive<u16>) -> Self {
        self.local_ports = Some(ports);
        self
    }
    pub fn interface(mut self, name: impl Into<String>) -> Self {
        self.interface = Some(name.into());
        self
    }
    fn check(&self) -> io::Result<()> {
        let bad = |m| Err(io::Error::new(io::ErrorKind::InvalidInput, m));
        if self.uid.is_some() && self.direction == Direction::Inbound {
            return bad("an inbound packet has no owning app yet; uid works only with outbound()");
        }
        if (self.remote_ports.is_some() || self.local_ports.is_some())
            && self.protocol == Some(IpProtocol::Icmp)
        {
            return bad("ICMP has no ports");
        }
        if [&self.remote_ports, &self.local_ports]
            .into_iter()
            .flatten()
            .any(|p| p.is_empty())
        {
            return bad("the port range starts after it ends");
        }
        if self
            .remote
            .is_some_and(|(a, n)| n > if a.is_ipv4() { 32 } else { 128 })
        {
            return bad("the address prefix is too long");
        }
        if self.interface.as_ref().is_some_and(|n| {
            n.is_empty()
                || n.len() > 15
                || n.starts_with('-')
                || !n
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
        }) {
            return bad("invalid interface name");
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FirewallAction {
    /// Stop looking at later rules; the system's own rules still apply.
    Allow = 1,
    /// Discard silently: the app waits until it times out.
    Drop = 2,
    /// Refuse, so that the app fails at once.
    Reject = 3,
}
#[derive(Debug, Clone)]
pub struct FirewallRule {
    pub matching: PacketMatch,
    pub action: FirewallAction,
}
impl FirewallRule {
    pub fn new(matching: PacketMatch, action: FirewallAction) -> Self {
        Self { matching, action }
    }
}
#[derive(Debug, Clone)]
pub struct QueueOptions {
    /// A packet matching any of these is handed to the callback.
    pub matches: Vec<PacketMatch>,
    /// Per packet, 1 ms to 60 s. TCP retransmits what is held for longer than
    /// about 200 ms, so its copies may be offered too.
    pub timeout: Duration,
    /// Also decides packets arriving faster than the app takes them, and
    /// packets whose reply is dropped unanswered.
    pub accept_on_timeout: bool,
}
impl QueueOptions {
    /// Five seconds, then accept.
    pub fn new(matches: impl IntoIterator<Item = PacketMatch>) -> Self {
        Self {
            matches: matches.into_iter().collect(),
            timeout: Duration::from_secs(5),
            accept_on_timeout: true,
        }
    }
}
/// One packet the kernel is holding.
#[derive(Debug, Clone)]
pub struct QueuedPacket {
    pub direction: Direction,
    /// Sending app, when the kernel knows it.
    pub uid: Option<u32>,
    /// Kernel interface index.
    pub interface: u32,
    /// Complete IPv4 or IPv6 packet, starting at the IP header.
    pub bytes: Vec<u8>,
}
/// Largest packet `PacketVerdict::Replace` or `ReplaceRaw` can hand back:
/// the kernel takes it in a netlink attribute whose 16-bit length includes a
/// 4-byte header. `PacketReply::respond` refuses longer ones and stays usable.
pub const MAX_REPLACEMENT: usize = 65531;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacketVerdict {
    Accept,
    Drop,
    /// Send this packet on instead, after `seal_packet` redid its lengths and
    /// checksums. The kernel does not renumber TCP: keep the payload length
    /// unless the connection may break. `tun_relay` rewrites streams freely.
    /// At most [`MAX_REPLACEMENT`] bytes.
    Replace(Vec<u8>),
    /// Send exactly these bytes on, even if a checksum is wrong. 1 byte to
    /// [`MAX_REPLACEMENT`], like `Replace`.
    ReplaceRaw(Vec<u8>),
}
