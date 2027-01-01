//! Nonblocking, dual-stack relay for an authorized local TUN (IFF_NO_PI,
//! no offload headers). The caller owns routing and granting VPN access.
//! Observer callbacks run in order on a separate bounded queue; if overloaded,
//! forwarding takes priority and `RelayReport` records the gap.
//!
//! By default the relay forwards without inspecting payloads. `RelayHost::route`
//! decides per connection: refuse it, ask for permission before opening a socket
//! with [`Route::ask`], simulate a slow or lossy network, or offer
//! its content to `RelayHost::intercept`, which passes, drops, rewrites or
//! answers it, now or minutes later from another thread. [`Route::serve`] (TCP)
//! and [`Route::serve_datagrams`] (UDP) hand
//! the whole connection to a thread of yours, as a debugging proxy needs. Paused connections are
//! held by TCP flow control and bounded queues; the others are not affected.
//!
//! Content is what the app put on the wire: TLS stays encrypted. TCP content is
//! a byte stream, so a message may span several items or share one.
//!
//! ```no_run
//! use lutin_android_bridge::native::tun_relay::*;
//! use std::{io, os::fd::{BorrowedFd, OwnedFd}, sync::Arc, time::Duration};
//!
//! struct Rules { slow: Shaper }
//! impl RelayHost for Rules {
//!     // On Android: `self.network.protect(fd)` of the tunnel, or traffic loops.
//!     fn protect(&self, _: BorrowedFd<'_>) -> bool { true }
//!     fn route(&self, flow: FlowInfo) -> Route {
//!         match flow.remote.port() {
//!             23 => Route::Reject,
//!             80 => Route::Intercept(InterceptOptions::default()),
//!             443 => Route::Shape(self.slow.clone()),
//!             _ => Route::Forward,
//!         }
//!     }
//!     fn intercept(&self, item: Content, reply: Reply) {
//!         let verdict = if item.direction == Direction::Outbound && item.bytes.starts_with(b"GET /ads") {
//!             Verdict::Respond(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n".to_vec(), true)
//!         } else if item.bytes.starts_with(b"HTTP/1.1 200") {
//!             Verdict::Replace([b"HTTP/1.1 503", &item.bytes[12..]].concat())
//!         } else {
//!             Verdict::Pass
//!         };
//!         let _ = reply.respond(verdict); // Err: the connection ended meanwhile
//!     }
//!     fn modified(&self, m: Modification) {
//!         println!("{} -> {} bytes", m.original.bytes.len(), m.bytes.len());
//!     }
//! }
//! fn relay(tun: OwnedFd, stop: Arc<StopSignal>) -> io::Result<RelayReport> {
//!     let slow = Shaper::new(Shape { delay: Duration::from_millis(200), ..Shape::default() })?;
//!     TunRelay::run(tun, 1500, Arc::new(Rules { slow }), stop)
//! }
//! ```
mod admit;
mod ask;
pub use ask::PendingRoute;
mod serve;
pub use serve::{Endpoint, ServedConnection};
mod control;
use control::Gate;
pub use control::{
    Content, Direction, Fallback, InterceptOptions, Modification, Reply, Route, Shape, Shaper,
    Verdict, MAX_DATAGRAM_PAYLOAD, MAX_STREAM_PAYLOAD,
};
use Direction::{Inbound, Outbound};
mod ip;
#[cfg(feature = "root")]
pub(super) use ip::{checksum, pseudo, u16_at};
mod sys;
mod tcp;
#[cfg(test)]
mod tests;
use ip::{Fragments, Ip};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    fs::File,
    hash::BuildHasher,
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream, UdpSocket},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use sys::{Poll, ERROR, IN, OUT};
use tcp::{Segment, Tcp};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Key {
    protocol: u8,
    local: SocketAddr,
    remote: SocketAddr,
}
#[derive(Clone, Copy, Debug)]
pub struct FlowInfo {
    /// Stable until expiry. Zero for packets not associated with a flow.
    pub id: u64,
    pub protocol: u8,
    pub local: SocketAddr,
    pub remote: SocketAddr,
    /// Unix time at TUN I/O, not the time the observer consumer caught up.
    pub time_ns: i64,
}
/// A panic in a callback fails only that call, never the worker thread:
/// `route` refuses the flow, `protect` or `connect_to` fails its socket, `intercept` drops its
/// reply while unwinding, which disconnects the flow unless it was already
/// answered, and `packet` or `modified` skip the event and are counted in
/// [`RelayReport::last_error`]. (Not with `panic = "abort"`.)
pub trait RelayHost: Send + Sync + 'static {
    /// Called once per socket before connect. Must not defer protection.
    fn protect(&self, fd: BorrowedFd<'_>) -> bool;
    /// Where the network socket of an admitted flow connects, on the same
    /// worker pool as `protect`. The app still sees `flow.remote`: replies
    /// come from it. The default keeps it. With feature `vpn`, port 53 of
    /// `ui::VpnOptions::TUNNEL_DNS` goes to the running tunnel's `upstream_dns`.
    /// An override can return `ui::vpn::tunnel_dns_target(flow.remote)` for
    /// flows it does not change to keep that behavior.
    fn connect_to(&self, flow: FlowInfo) -> SocketAddr {
        #[cfg(feature = "vpn")]
        { crate::ui::vpn::tunnel_dns_target(flow.remote) }
        #[cfg(not(feature = "vpn"))]
        { flow.remote }
    }
    /// On a bounded worker pool, once per new flow before opening a socket.
    /// False rejects with RST or ICMP. Policy timeout defaults to allow;
    /// firewalls should select fail-closed via `TunRelay::run_with_options`.
    /// Socket protection, unlike policy, is never bypassed.
    fn allow(&self, _flow: FlowInfo) -> bool {
        true
    }
    /// Richer form of `allow`, with the same thread and timing: also shape the
    /// flow or offer its content to `intercept`. The default calls `allow`.
    /// For metadata-only consent, call [`Route::ask`] here and return its route
    /// immediately. Send the [`PendingRoute`] to the UI; never wait on this worker.
    fn route(&self, flow: FlowInfo) -> Route {
        if self.allow(flow) {
            Route::Forward
        } else {
            Route::Reject
        }
    }
    /// Content of a flow routed to `Route::Intercept`, in order and one item at
    /// a time per direction. Runs on one of four worker threads: decide here,
    /// or move `reply` elsewhere and return at once to wait for a person.
    /// Dropping `reply` applies the flow's fallback.
    fn intercept(&self, _item: Content, _reply: Reply) {}
    /// After `Verdict::Replace` or `Verdict::Respond` took effect. Runs on the
    /// observer thread, in order with `packet`.
    fn modified(&self, _event: Modification) {}
    /// Runs on the observer thread. `outbound` means phone to network.
    fn packet(&self, _outbound: bool, _ip: &[u8], _flow: FlowInfo) {}
}
#[derive(Debug, Default)]
pub struct RelayReport {
    /// Packets read from TUN (device → relay), including malformed input.
    pub outbound: u64,
    /// Packets successfully written to TUN (relay → device), not a delivery receipt.
    pub inbound: u64,
    /// Observer copies in either direction not enqueued after a TUN read or
    /// successful write (full/disconnected observer channel). Not forwarding
    /// loss; excludes drops before TUN read and in downstream consumers.
    pub observer_dropped: u64,
    /// User-space forwarding queue overflows only: a device-bound IP packet
    /// couldn't fit the pending TUN write queue, or a network-bound datagram
    /// couldn't fit the per-flow admission buffer. Not kernel TUN TX/RX drops,
    /// socket errors, observer loss, shutdown discards, or TCP retransmissions.
    /// An unavailable kernel counter is unknown, not zero.
    pub tun_dropped: u64,
    pub malformed: u64,
    /// Contents replaced or answered by `intercept`.
    pub modified: u64,
    /// Flows refused by policy or limits, or disconnected by `intercept`.
    pub rejected: u64,
    pub socket_errors: u64,
    pub last_error: Option<String>,
    pub peak_flows: usize,
}
/// One-shot stop handle. Stopping before `run` is safe too.
pub struct StopSignal {
    rx: UnixStream,
    tx: UnixStream,
    stopped: AtomicBool,
}
impl StopSignal {
    pub fn new() -> io::Result<Self> {
        let (rx, tx) = UnixStream::pair()?;
        Ok(Self {
            rx,
            tx,
            stopped: AtomicBool::new(false),
        })
    }
    pub fn stop(&self) {
        if !self.stopped.swap(true, Ordering::Release) {
            let _ = self.tx.shutdown(std::net::Shutdown::Write);
        }
    }
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}
/// Run one `RelayHost` callback. A panic in it becomes an error for that one
/// call, instead of silently ending the worker thread that made it (which,
/// for the policy and protection pools, ends up refusing every new flow).
/// Has no effect if the app is built with `panic = "abort"`.
fn guarded<T>(callback: &str, f: impl FnOnce() -> T) -> io::Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|payload| {
        let why = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("");
        io::Error::other(format!("RelayHost::{callback} callback panicked: {why}"))
    })
}
const TUN: u64 = 1;
const STOP: u64 = 2;
const MAX_FLOWS: usize = 4096;
enum Event {
    Packet {
        out: bool,
        info: FlowInfo,
        raw: Vec<u8>,
    },
    Modified(Modification),
}
struct Output {
    tun: File,
    mtu: usize,
    report: RelayReport,
    tx: SyncSender<Event>,
    pending: VecDeque<(Vec<u8>, Key, u64)>,
    fragment_id: u32,
    flow: u64,
    fatal: Option<io::Error>,
}
impl Output {
    fn busy(&self) -> bool {
        self.pending.len() >= 512 || self.fatal.is_some()
    }
    fn observer(&mut self, out: bool, k: Key, id: u64, raw: Vec<u8>) -> FlowInfo {
        if out {
            self.report.outbound += 1
        } else {
            self.report.inbound += 1
        }
        let time_ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as i64;
        let info = FlowInfo {
            id,
            time_ns,
            local: k.local,
            remote: k.remote,
            protocol: k.protocol,
        };
        if self.tx.try_send(Event::Packet { out, info, raw }).is_err() {
            self.report.observer_dropped += 1;
        }
        info
    }
    fn modified(&mut self, m: Modification) {
        self.report.modified += 1;
        if self.tx.try_send(Event::Modified(m)).is_err() {
            self.report.observer_dropped += 1;
        }
    }
    fn write(&mut self, raw: &[u8]) -> bool {
        loop {
            match self.tun.write(raw) {
                Ok(n) if n == raw.len() => return true,
                Ok(_) => {
                    self.fatal = Some(io::ErrorKind::WriteZero.into());
                    return false;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return false,
                Err(e) => {
                    self.fatal = Some(e);
                    return false;
                }
            }
        }
    }
    fn queue(&mut self, k: Key, raw: Vec<u8>) {
        if self.pending.is_empty() && self.write(&raw) {
            self.observer(false, k, self.flow, raw);
        } else if self.pending.len() < 2048 {
            self.pending.push_back((raw, k, self.flow))
        } else {
            self.report.tun_dropped += 1
        }
    }
    fn drain(&mut self) {
        while let Some((raw, k, id)) = self.pending.pop_front() {
            if !self.write(&raw) {
                self.pending.push_front((raw, k, id));
                break;
            }
            self.observer(false, k, id, raw);
        }
    }
    fn send(&mut self, k: Key, mut body: Vec<u8>) {
        ip::seal(k, &mut body);
        self.fragment_id = self.fragment_id.wrapping_add(1);
        let src = k.remote.ip();
        let dst = k.local.ip();
        let h = if src.is_ipv4() { 20 } else { 40 };
        if h + body.len() <= self.mtu {
            self.queue(
                k,
                ip::wrap(src, dst, k.protocol, &body, self.fragment_id, None),
            );
        } else {
            let size = (self.mtu - if h == 20 { 20 } else { 48 }) & !7;
            for (i, part) in body.chunks(size).enumerate() {
                self.queue(
                    k,
                    ip::wrap(
                        src,
                        dst,
                        k.protocol,
                        part,
                        self.fragment_id,
                        Some((i * size, i * size + part.len() < body.len())),
                    ),
                );
            }
        }
    }
    fn error(&mut self, e: &io::Error) {
        self.report.socket_errors += 1;
        self.report.last_error = Some(e.to_string());
    }
    fn unreachable(&mut self, k: Key, request: &[u8], e: &io::Error) {
        self.queue(k, ip::unreachable(k, request, e, self.mtu))
    }
}
struct Datagram {
    socket: UdpSocket,
    last: Instant,
    quote: Vec<u8>,
    gate: Option<Box<Gate>>,
    /// The other end is a [`ServedConnection`], not the network.
    served: bool,
}
/// The app must see the same address pair whoever produced the payload.
fn datagram(k: Key, payload: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(payload.len() + 8);
    b.extend_from_slice(&k.remote.port().to_be_bytes());
    b.extend_from_slice(&k.local.port().to_be_bytes());
    b.extend_from_slice(&((payload.len() + 8) as u16).to_be_bytes());
    b.extend_from_slice(&[0, 0]);
    b.extend_from_slice(payload);
    b
}
impl Datagram {
    /// Settle decisions and send what is due, in both directions.
    fn pump(&mut self, k: Key, now: Instant, out: &mut Output) -> io::Result<()> {
        let Some(gate) = &mut self.gate else {
            return Ok(());
        };
        gate.advance(now);
        for m in gate.modified.drain(..) {
            out.modified(m);
        }
        if gate.closed {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "connection closed by a rule",
            ));
        }
        while let Some(unit) = gate.next(Outbound, now) {
            self.last = now;
            match self.socket.send(&unit.bytes) {
                Ok(_) => (),
                // As on a real link, a full send buffer loses the datagram.
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => out.report.tun_dropped += 1,
                Err(e) => return Err(e),
            }
        }
        while let Some(unit) = gate.next(Inbound, now) {
            self.last = now;
            out.send(k, datagram(k, &unit.bytes));
        }
        Ok(())
    }
    fn send(
        &mut self,
        k: Key,
        body: &[u8],
        raw: &[u8],
        now: Instant,
        out: &mut Output,
    ) -> io::Result<()> {
        self.last = now;
        self.quote.clear();
        self.quote.extend_from_slice(&raw[..raw.len().min(1232)]);
        let b = if k.protocol == 17 { &body[8..] } else { body };
        if let Some(gate) = &mut self.gate {
            if !gate.lose() && !gate.offer(Outbound, b, false) {
                out.report.tun_dropped += 1;
            }
            return self.pump(k, now, out);
        }
        if self.served && b.is_empty() {
            return Ok(());
        }
        match self.socket.send(b) {
            Ok(n) if n == b.len() => Ok(()),
            Ok(_) => Err(io::ErrorKind::WriteZero.into()),
            // As on a real link, a full send buffer loses the datagram.
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                out.report.tun_dropped += 1;
                Ok(())
            }
            Err(_) if self.served => Err(io::Error::from_raw_os_error(111)),
            Err(e) => Err(e),
        }
    }
    fn ready(&mut self, k: Key, now: Instant, out: &mut Output, buf: &mut [u8]) -> io::Result<()> {
        self.pump(k, now, out)?;
        if let Some(e) = self.socket.take_error()? {
            return Err(e);
        }
        for _ in 0..32 {
            if out.busy() || self.gate.as_ref().is_some_and(|g| !g.idle(Inbound)) {
                break;
            }
            let n = match self.socket.recv(buf) {
                // Closed by the host: port unreachable, at once.
                Ok(0) if self.served => return Err(io::Error::from_raw_os_error(111)),
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            self.last = now;
            if k.protocol == 17 {
                if n > 65527 {
                    continue;
                }
                if let Some(gate) = &mut self.gate {
                    if !gate.lose() {
                        gate.offer(Inbound, &buf[..n], false);
                        self.pump(k, now, out)?;
                    }
                    continue;
                }
                out.send(k, datagram(k, &buf[..n]));
            } else if n >= 8 && buf[0] == if k.protocol == 1 { 0 } else { 129 } {
                // Linux ping sockets replace the identifier with their local port.
                buf[4..6].copy_from_slice(&k.local.port().to_be_bytes());
                out.send(k, buf[..n].to_vec());
            }
        }
        Ok(())
    }
}
enum Transport {
    Tcp(Box<Tcp>),
    Udp(Datagram),
}
struct Flow {
    id: u64,
    mask: u32,
    /// Its entry in `Relay::timers`.
    due: Option<Instant>,
    transport: Transport,
}
impl Flow {
    fn gate(&self) -> Option<&Gate> {
        match &self.transport {
            Transport::Tcp(t) => t.gate.as_deref(),
            Transport::Udp(d) => d.gate.as_deref(),
        }
    }
    fn schedule(&mut self, timers: &mut BTreeSet<(Instant, u64)>) {
        let due = match &self.transport {
            Transport::Tcp(t) => t.deadline(),
            Transport::Udp(d) => d.gate.as_ref().and_then(|g| g.deadline([false; 2])),
        };
        self.reschedule(due, timers);
    }
    fn reschedule(&mut self, due: Option<Instant>, timers: &mut BTreeSet<(Instant, u64)>) {
        if due != self.due {
            if let Some(old) = self.due {
                timers.remove(&(old, self.id));
            }
            if let Some(due) = due {
                timers.insert((due, self.id));
            }
            self.due = due;
        }
    }
    fn arm(&mut self, poll: &Poll) -> io::Result<()> {
        let (fd, mask) = match &self.transport {
            Transport::Tcp(t) => match &t.socket {
                Some(socket) => (socket.as_fd(), t.interest()),
                None => {
                    self.mask = 0;
                    return Ok(());
                }
            },
            Transport::Udp(d) => (
                d.socket.as_fd(),
                if d.gate.as_ref().is_none_or(|g| g.idle(Inbound)) {
                    IN
                } else {
                    0
                },
            ),
        };
        // Errors and hangups are reported whatever the mask. While a paused flow
        // wants nothing else, hear about them once instead of spinning.
        let mask = if mask == 0 && self.gate().is_some() {
            sys::EDGE
        } else {
            mask
        };
        poll.interest(fd, self.id, self.mask, mask)?;
        self.mask = mask;
        Ok(())
    }
    fn fail(&self, k: Key, e: io::Error, out: &mut Output) {
        if self.gate().is_some_and(|g| g.closed) {
            out.report.rejected += 1;
        } else {
            out.error(&e);
        }
        match &self.transport {
            Transport::Tcp(t) => t.abort(out),
            Transport::Udp(d) if e.raw_os_error() == Some(90) => {
                let mtu = super::connected_udp_path_mtu(&d.socket)
                    .map(|m| m.ip_packet_bytes().get() as usize)
                    .unwrap_or(out.mtu)
                    .min(out.mtu);
                out.queue(k, ip::unreachable(k, &d.quote, &e, mtu));
            }
            Transport::Udp(d) => out.unreachable(k, &d.quote, &e),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct RelayOptions {
    /// Policy worker budget, including queue time: 1 ms to 30 s. Timer precision
    /// is at most 100 ms. A timely [`Route::ask`] has its own user deadline.
    pub policy_timeout: Duration,
    /// Fallback for ordinary policy timeouts, never for a pending user question.
    pub allow_on_timeout: bool,
}
impl Default for RelayOptions {
    fn default() -> Self {
        Self {
            policy_timeout: Duration::from_millis(500),
            allow_on_timeout: true,
        }
    }
}
struct Relay {
    options: RelayOptions,
    admissions: admit::Admissions,
    workers: control::Workers,
    /// When gated flows need attention without any event.
    timers: BTreeSet<(Instant, u64)>,
    pending: HashMap<Key, (u64, admit::Pending)>,
    /// Earliest consent deadline. Rebuilt on user replies and expirations.
    question_due: Option<Instant>,
    out: Output,
    poll: Poll,
    flows: HashMap<Key, Flow>,
    tokens: HashMap<u64, Key>,
    /// Flows with unsettled input from the current run of TUN reads.
    unsettled: Vec<u64>,
    next: u64,
    fragments: Fragments,
    random: std::collections::hash_map::RandomState,
}
impl Relay {
    fn remove(&mut self, k: Key) {
        if let Some(mut f) = self.flows.remove(&k) {
            f.reschedule(None, &mut self.timers);
            self.tokens.remove(&f.id);
        }
    }
    fn input(&mut self, raw: &[u8], now: Instant) {
        let Some(mut ip) = Ip::parse(raw) else {
            let none = SocketAddr::from(([0; 4], 0));
            self.out.observer(
                true,
                Key {
                    local: none,
                    remote: none,
                    protocol: 0,
                },
                0,
                raw.to_vec(),
            );
            self.out.report.malformed += 1;
            return;
        };
        let reassembled;
        if !ip.complete() {
            let (key, body) = self.fragments.add(ip, now);
            if let Some(body) = body {
                reassembled = body;
                ip.body = &reassembled;
            } else {
                let k = key.unwrap_or_else(|| Key {
                    protocol: ip.protocol,
                    local: SocketAddr::new(ip.src, 0),
                    remote: SocketAddr::new(ip.dst, 0),
                });
                self.out.observer(
                    true,
                    k,
                    self.flows.get(&k).map_or(0, |f| f.id),
                    raw.to_vec(),
                );
                return;
            }
        }
        let k = ip.key();
        let valid = ip.valid();
        let seg = if valid && k.protocol == 6 {
            Segment::parse(ip.body)
        } else {
            None
        };
        if let Some(s) = &seg {
            if let Some(Flow {
                transport: Transport::Tcp(t),
                ..
            }) = self.flows.get(&k)
            {
                if t.reuse(s) {
                    self.remove(k)
                }
            }
        }
        let id = self
            .flows
            .get(&k)
            .map(|f| f.id)
            .or_else(|| self.pending.get(&k).map(|p| p.0))
            .unwrap_or(self.next);
        self.out.flow = id;
        let valid = valid && (k.protocol != 6 || seg.is_some());
        let info = self
            .out
            .observer(true, k, if valid { id } else { 0 }, raw.to_vec());
        if !valid {
            self.out.report.malformed += 1;
            return;
        }
        if let Some((_, p)) = self.pending.get_mut(&k) {
            if seg.is_some() && ip.body[13] & 4 != 0 {
                self.pending.remove(&k);
            } else if !p.save(k, ip.body, raw) {
                self.out.report.tun_dropped += 1;
            }
            return;
        }
        if !self.flows.contains_key(&k) {
            self.next += 1;
            if let Some(s) = &seg {
                if !s.syn() {
                    s.reset(k, &mut self.out);
                    return;
                }
            }
            let request = if self.pending.len() >= admit::MAX_PENDING
                || self.tokens.len() + self.pending.len() >= self.admissions.capacity
                || self.flows.len() + self.pending.len() >= MAX_FLOWS * 3
            {
                Err(io::Error::other("the connection or file descriptor budget is full"))
            } else {
                self.admissions
                    .start(info, now, self.options.policy_timeout)
            };
            match request {
                Ok(mut p) => {
                    p.save(k, ip.body, raw);
                    self.pending.insert(k, (id, p));
                }
                Err(e) => self.reject(k, ip.body, raw, e),
            }
            return;
        }
        self.deliver(k, seg, ip.body, raw, now);
    }
    fn reject(&mut self, k: Key, body: &[u8], raw: &[u8], e: io::Error) {
        self.out.report.rejected += 1;
        self.out.report.last_error = Some(e.to_string());
        if k.protocol == 6 {
            if let Some(s) = Segment::parse(body) {
                s.reset(k, &mut self.out)
            }
        } else {
            self.out.unreachable(k, raw, &e)
        }
    }
    fn decision(&mut self, d: admit::Decision, now: Instant) {
        let k = d.key;
        let id = d.id;
        let Some((current, p)) = self.pending.get_mut(&k) else {
            return;
        };
        if *current != id || p.policy.is_none() != d.opening {
            return;
        }
        let mut result = d.result;
        let mut served = false;
        if let Some(question) = p.policy.as_ref().and_then(ask::Registration::question) {
            // A timely policy return transferred the deadline to the question.
            // Even a reply sent before the callback returned is picked up here.
            let Some(route) = question.poll(now) else {
                let until = question.until;
                p.until = until;
                self.question_due = Some(self.question_due.map_or(until, |due| due.min(until)));
                return;
            };
            result = Ok(admit::Approval::Policy(route));
        } else if now >= p.until {
            result = if !d.opening && self.options.allow_on_timeout {
                Ok(admit::Approval::Policy(Route::Forward))
            } else {
                Err(io::ErrorKind::TimedOut.into())
            };
        }
        let result = match result {
            Ok(admit::Approval::Socket(fd)) => Ok(fd),
            Ok(admit::Approval::Policy(Route::Serve(end))) => {
                let seed = self.random.hash_one((k, id));
                end.open(k.protocol).and_then(|(fd, shaper)| {
                    if let Some(shaper) = shaper {
                        p.gate = self.workers.gate(p.info, Route::Shape(shaper), seed)?;
                    }
                    served = true;
                    Ok(fd)
                })
            }
            Ok(admit::Approval::Policy(route)) => {
                let seed = self.random.hash_one((k, id));
                let opened = self.workers.gate(p.info, route, seed).and_then(|gate| {
                    p.gate = gate;
                    self.admissions.open(p, now)
                });
                match opened {
                    Ok(()) => return,
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        };
        let Some((_, mut p)) = self.pending.remove(&k) else {
            return;
        };
        let gate = p.gate.take();
        let Some((body, raw)) = p.packets.first() else {
            return;
        };
        self.out.flow = id;
        let fd = match result {
            Ok(fd) => fd,
            Err(e) => return self.reject(k, body, raw, e),
        };
        let transport = if k.protocol == 6 {
            let Some(s) = Segment::parse(body) else {
                return;
            };
            let isn = self.random.hash_one((id, k)) as u32;
            use super::{set_tcp_keepalive, TcpKeepaliveOption};
            let socket = TcpStream::from(fd);
            for option in [
                TcpKeepaliveOption::Enabled(true),
                TcpKeepaliveOption::Idle(Duration::from_secs(120)),
                TcpKeepaliveOption::Interval(Duration::from_secs(30)),
            ] {
                // Some kernels disallow tuning; that need not break the connection.
                let _ = set_tcp_keepalive(&socket, option);
            }
            let mut tcp = Tcp::new(socket, k, &s, isn, now, self.out.mtu);
            tcp.gate = gate;
            tcp.served = served;
            Transport::Tcp(Box::new(tcp))
        } else {
            Transport::Udp(Datagram {
                socket: UdpSocket::from(fd),
                last: now,
                quote: Vec::new(),
                gate,
                served,
            })
        };
        self.flows.insert(
            k,
            Flow {
                id,
                mask: 0,
                due: None,
                transport,
            },
        );
        self.tokens.insert(id, k);
        self.out.report.peak_flows = self.out.report.peak_flows.max(self.flows.len());
        for (body, raw) in p.packets {
            let seg = if k.protocol == 6 {
                Segment::parse(&body)
            } else {
                None
            };
            self.deliver(k, seg, &body, &raw, now);
        }
    }
    fn deliver(&mut self, k: Key, seg: Option<Segment<'_>>, body: &[u8], raw: &[u8], now: Instant) {
        let Some(f) = self.flows.get_mut(&k) else {
            return;
        };
        let result = match (&mut f.transport, seg) {
            (Transport::Tcp(t), Some(s)) => {
                let listed = t.unsettled;
                let result = t.input(&s, now, &mut self.out);
                if t.unsettled && matches!(result, Ok(true)) {
                    if !listed {
                        self.unsettled.push(f.id);
                    }
                    return;
                }
                result
            }
            (Transport::Udp(d), _) => d.send(k, body, raw, now, &mut self.out).map(|_| true),
            _ => return,
        }
        .and_then(|keep| {
            if keep {
                f.arm(&self.poll)?
            }
            Ok(keep)
        });
        f.schedule(&mut self.timers);
        if matches!(&f.transport,Transport::Tcp(t) if t.socket.is_none()) {
            self.tokens.remove(&f.id);
        }
        match result {
            Ok(true) => (),
            Ok(false) => self.remove(k),
            Err(e) => {
                f.fail(k, e, &mut self.out);
                self.remove(k)
            }
        }
    }
    fn ready(&mut self, id: u64, mask: u32, now: Instant, buf: &mut [u8]) {
        let Some(&k) = self.tokens.get(&id) else {
            return;
        };
        let Some(f) = self.flows.get_mut(&k) else {
            return;
        };
        self.out.flow = id;
        let result = match &mut f.transport {
            Transport::Tcp(t) => t.ready(mask, now, &mut self.out, buf),
            Transport::Udp(d) => d.ready(k, now, &mut self.out, buf),
        }
        .and_then(|_| f.arm(&self.poll));
        f.schedule(&mut self.timers);
        if matches!(&f.transport,Transport::Tcp(t) if t.socket.is_none()) {
            self.tokens.remove(&f.id);
        }
        if let Err(e) = result {
            f.fail(k, e, &mut self.out);
            self.remove(k)
        }
    }
    fn settle(&mut self, now: Instant, buf: &mut [u8]) {
        let mut ids = std::mem::take(&mut self.unsettled);
        for id in ids.drain(..) {
            self.ready(id, 0, now, buf);
        }
        self.unsettled = ids;
    }
    fn check_admissions(&mut self, now: Instant, tick: bool) {
        let questions = self.admissions.questions.changed()
            || self.question_due.is_some_and(|due| now >= due);
        if !tick && !questions {
            return;
        }
        if questions {
            self.question_due = None;
        }
        // Revisit only on a notification or deadline. No per-flow waiters,
        // polling loop, or new entries in the worker queue for user replies.
        let due: Vec<_> = self
            .pending
            .iter()
            .filter_map(|(&key, (id, p))| {
                let prompt = questions && p.policy.as_ref()
                    .and_then(ask::Registration::question)
                    .is_some_and(ask::Question::returned);
                (prompt || (tick && now >= p.until)).then_some((key, *id, p.policy.is_none()))
            })
            .collect();
        for (key, id, opening) in due {
            self.decision(
                admit::Decision {
                    opening,
                    key,
                    id,
                    result: Err(io::ErrorKind::TimedOut.into()),
                },
                now,
            )
        }
    }
    fn tick(&mut self, now: Instant) {
        self.fragments.expire(now);
        self.flows.retain(|k, f| {
            self.out.flow = f.id;
            let keep = match &mut f.transport {
                Transport::Tcp(t) => t.tick(now, &mut self.out),
                Transport::Udp(d) => {
                    if d.gate.as_ref().is_some_and(|g| g.holding()) {
                        d.last = now;
                    }
                    now.duration_since(d.last).as_secs()
                        < if k.protocol != 17 || k.remote.port() == 53 {
                            15
                        } else {
                            180
                        }
                }
            };
            if !keep {
                self.tokens.remove(&f.id);
                f.reschedule(None, &mut self.timers);
            }
            keep
        });
    }
    /// Gated flows whose reply notification was lost to a full wake queue, or
    /// whose output waited for the TUN, are picked up here at the latest.
    fn sweep(&mut self, now: Instant, buf: &mut [u8]) {
        let gated: Vec<u64> = self
            .flows
            .values()
            .filter(|f| f.gate().is_some())
            .map(|f| f.id)
            .collect();
        for id in gated {
            self.ready(id, 0, now, buf);
        }
    }
    fn run(&mut self, stop: &StopSignal) -> io::Result<()> {
        let mut mask = IN;
        self.poll.interest(stop.rx.as_fd(), STOP, 0, IN)?;
        self.poll
            .interest(self.admissions.wake.as_fd(), admit::WAKE, 0, IN)?;
        self.poll.interest(self.out.tun.as_fd(), TUN, 0, mask)?;
        let mut events = [sys::Event::default(); 128];
        let mut buf = vec![0; 65576];
        let mut next = Instant::now() + Duration::from_millis(100);
        let mut down_since = None;
        while !stop.stopped() {
            if let Some(e) = self.out.fatal.take() {
                // Linux returns EIO while a still-owned TUN is administratively
                // down. Keep the fd (closing it destroys a transient interface),
                // but don't spin indefinitely on a permanently revoked device.
                if !matches!(e.raw_os_error(), Some(5 | 100))
                    || down_since.get_or_insert_with(Instant::now).elapsed()
                        > Duration::from_secs(5)
                {
                    return Err(e);
                }
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            let wanted = if self.out.pending.is_empty() {
                IN
            } else {
                IN | OUT
            };
            self.poll
                .interest(self.out.tun.as_fd(), TUN, mask, wanted)?;
            mask = wanted;
            let wake = self.timers.first().map_or(next, |t| t.0.min(next));
            let wake = self.question_due.map_or(wake, |due| due.min(wake));
            let n = match self.poll.wait(
                &mut events,
                wake.saturating_duration_since(Instant::now()).as_millis() as i32 + 1,
            ) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                other => other?,
            };
            let now = Instant::now();
            // TUN is a single queue shared by all clients. Drain it first:
            // processing a full batch of ready upstream sockets before the
            // phone's ACKs can overflow the kernel TUN queue on bursty closes.
            let tun = events[..n]
                .iter()
                .find(|e| e.token == TUN)
                .copied()
                .unwrap_or(sys::Event {
                    token: TUN,
                    mask: IN,
                });
            for event in
                std::iter::once(tun).chain(events[..n].iter().copied().filter(|e| e.token != TUN))
            {
                if stop.stopped() {
                    return Ok(());
                }
                match event.token {
                    STOP => return Ok(()),
                    admit::WAKE => {
                        // One byte: admissions. Eight: the flow whose reply is in.
                        let mut id = [0; 8];
                        while let Ok(n) = self.admissions.wake.recv(&mut id) {
                            if n == 8 {
                                self.ready(u64::from_ne_bytes(id), 0, now, &mut buf);
                            }
                        }
                        while let Some(d) = self.admissions.take() {
                            self.decision(d, now)
                        }
                        self.settle(now, &mut buf);
                    }
                    TUN => {
                        if event.mask & ERROR != 0 {
                            return Err(io::Error::other("the TUN device was disconnected"));
                        }
                        if event.mask & OUT != 0 {
                            self.out.drain()
                        }
                        if event.mask & IN != 0 {
                            for i in 1..=512 {
                                match self.out.tun.read(&mut buf) {
                                    Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                                    Ok(n) => {
                                        down_since = None;
                                        self.input(&buf[..n], now);
                                        if i % 64 == 0 {
                                            self.settle(now, &mut buf);
                                        }
                                    }
                                    Err(e) if matches!(e.raw_os_error(), Some(5 | 100)) => {
                                        self.out.fatal = Some(e);
                                        break;
                                    }
                                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                                    Err(e) => return Err(e),
                                }
                            }
                            self.settle(now, &mut buf);
                        }
                    }
                    id => self.ready(id, event.mask, now, &mut buf),
                }
            }
            while let Some(&(due, id)) = self.timers.first() {
                if due > now {
                    break;
                }
                self.timers.pop_first();
                if let Some(f) = self.tokens.get(&id).and_then(|k| self.flows.get_mut(k)) {
                    f.due = None;
                }
                self.ready(id, 0, now, &mut buf);
                if self.timers.contains(&(due, id)) {
                    break; // blocked elsewhere; the next event or sweep continues
                }
            }
            self.check_admissions(now, now >= next);
            if now >= next {
                self.tick(now);
                self.sweep(now, &mut buf);
                next = now + Duration::from_millis(100);
            }
        }
        Ok(())
    }
}

pub struct TunRelay;
impl TunRelay {
    pub fn run(
        fd: OwnedFd,
        mtu: u16,
        host: Arc<dyn RelayHost>,
        stop: Arc<StopSignal>,
    ) -> io::Result<RelayReport> {
        Self::run_with_options(fd, mtu, host, stop, RelayOptions::default())
    }
    pub fn run_with_options(
        fd: OwnedFd,
        mtu: u16,
        host: Arc<dyn RelayHost>,
        stop: Arc<StopSignal>,
        options: RelayOptions,
    ) -> io::Result<RelayReport> {
        if !(Duration::from_millis(1)..=Duration::from_secs(30)).contains(&options.policy_timeout) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid connection decision timeout",
            ));
        }
        if !(576..=32768).contains(&mtu) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid TUN MTU",
            ));
        }
        sys::nonblocking(fd.as_fd())?;
        let poll = Poll::new()?;
        let (tx, rx) = sync_channel::<Event>((12 * 1024 * 1024 / usize::from(mtu)).min(8192));
        let sink = host.clone();
        // A panicking observer callback skips that one event; the first
        // message and the count go into the report.
        let panics = Arc::new(Mutex::new((0u64, None::<io::Error>)));
        let seen = panics.clone();
        let observer = thread::Builder::new()
            .name("tun-observer".into())
            .spawn(move || {
                let handle = |event| {
                    let result = match event {
                        Event::Packet { out, info, raw } => {
                            guarded("packet", || sink.packet(out, &raw, info))
                        }
                        Event::Modified(m) => guarded("modified", || sink.modified(m)),
                    };
                    if let Err(e) = result {
                        let mut p = seen.lock().unwrap_or_else(|e| e.into_inner());
                        p.0 += 1;
                        p.1.get_or_insert(e);
                    }
                };
                while let Ok(event) = rx.recv() {
                    handle(event);
                    // Waking a blocked receiver costs the relay more than the
                    // packet itself. Let a burst queue up, then take it whole.
                    thread::sleep(Duration::from_millis(1));
                    rx.try_iter().for_each(handle);
                }
            })?;
        let out = Output {
            tun: File::from(fd),
            mtu: mtu.into(),
            tx,
            report: RelayReport::default(),
            pending: VecDeque::new(),
            fragment_id: 0,
            flow: 0,
            fatal: None,
        };
        let admissions = admit::Admissions::new(host.clone(), stop.clone())?;
        let mut relay = Relay {
            options,
            workers: control::Workers::new(host, admissions.poke.clone(), &stop),
            timers: BTreeSet::new(),
            admissions,
            pending: HashMap::new(),
            question_due: None,
            out,
            poll,
            flows: HashMap::new(),
            tokens: HashMap::new(),
            unsettled: Vec::new(),
            next: 4,
            fragments: Fragments::default(),
            random: std::collections::hash_map::RandomState::new(),
        };
        let result = relay.run(&stop);
        stop.stop();
        let mut report = std::mem::take(&mut relay.out.report);
        drop(relay); // release TUN and all upstream sockets before draining observer
        let deadline = Instant::now() + Duration::from_millis(250);
        while !observer.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1))
        }
        if observer.is_finished() && observer.join().is_err() {
            return Err(io::Error::other("the relay observer callback panicked"));
        }
        let mut panics = panics.lock().unwrap_or_else(|e| e.into_inner());
        let (count, first) = std::mem::take(&mut *panics);
        if let Some(first) = first {
            let mut text = format!("{first} ({count} times; those events were skipped)");
            if let Some(earlier) = report.last_error.take() {
                text = format!("{earlier}; {text}");
            }
            report.last_error = Some(text);
        }
        result.map(|()| report)
    }
}
