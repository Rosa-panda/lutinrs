//! Nonblocking, dual-stack relay for an authorized local TUN (IFF_NO_PI,
//! no offload headers). The caller owns routing and granting VPN access.
//! Observer callbacks run in order on a separate bounded queue; if overloaded,
//! forwarding takes priority and `RelayReport` records the gap.
mod admit;
mod ip;
mod sys;
mod tcp;
#[cfg(test)]
mod tests;
use ip::{Fragments, Ip};
use std::{
    collections::{HashMap, VecDeque},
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
        Arc,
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
pub trait RelayHost: Send + Sync + 'static {
    /// Called once per socket before connect. Must not defer protection.
    fn protect(&self, fd: BorrowedFd<'_>) -> bool;
    /// On a bounded worker pool, once per new flow before opening a socket.
    /// False rejects with RST or ICMP. Policy timeout defaults to allow;
    /// firewalls should select fail-closed via `TunRelay::run_with_options`.
    /// Socket protection, unlike policy, is never bypassed.
    fn allow(&self, _flow: FlowInfo) -> bool {
        true
    }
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
const TUN: u64 = 1;
const STOP: u64 = 2;
const MAX_FLOWS: usize = 4096;
struct Packet {
    out: bool,
    info: FlowInfo,
    raw: Vec<u8>,
}
struct Output {
    tun: File,
    mtu: usize,
    report: RelayReport,
    tx: SyncSender<Packet>,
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
        if self.tx.try_send(Packet { out, info, raw }).is_err() {
            self.report.observer_dropped += 1;
        }
        info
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
}
impl Datagram {
    fn send(&mut self, k: Key, body: &[u8], raw: &[u8], now: Instant) -> io::Result<()> {
        self.last = now;
        self.quote.clear();
        self.quote.extend_from_slice(&raw[..raw.len().min(1232)]);
        let b = if k.protocol == 17 { &body[8..] } else { body };
        if self.socket.send(b)? != b.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(())
    }
    fn ready(&mut self, k: Key, now: Instant, out: &mut Output, buf: &mut [u8]) -> io::Result<()> {
        if let Some(e) = self.socket.take_error()? {
            return Err(e);
        }
        for _ in 0..32 {
            if out.busy() {
                break;
            }
            let n = match self.socket.recv(buf) {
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
                let mut b = Vec::with_capacity(n + 8);
                b.extend_from_slice(&k.remote.port().to_be_bytes());
                b.extend_from_slice(&k.local.port().to_be_bytes());
                b.extend_from_slice(&((n + 8) as u16).to_be_bytes());
                b.extend_from_slice(&[0, 0]);
                b.extend_from_slice(&buf[..n]);
                out.send(k, b);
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
    transport: Transport,
}
impl Flow {
    fn arm(&mut self, poll: &Poll) -> io::Result<()> {
        let (fd, mask) = match &self.transport {
            Transport::Tcp(t) => match &t.socket {
                Some(socket) => (socket.as_fd(), t.interest()),
                None => {
                    self.mask = 0;
                    return Ok(());
                }
            },
            Transport::Udp(d) => (d.socket.as_fd(), IN),
        };
        poll.interest(fd, self.id, self.mask, mask)?;
        self.mask = mask;
        Ok(())
    }
    fn fail(&self, k: Key, e: io::Error, out: &mut Output) {
        out.error(&e);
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
    /// 1 ms to 30 s. Timer precision is at most 100 ms.
    pub policy_timeout: Duration,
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
    pending: HashMap<Key, (u64, admit::Pending)>,
    capacity: usize,
    out: Output,
    poll: Poll,
    flows: HashMap<Key, Flow>,
    tokens: HashMap<u64, Key>,
    next: u64,
    fragments: Fragments,
    random: std::collections::hash_map::RandomState,
}
impl Relay {
    fn remove(&mut self, k: Key) {
        if let Some(f) = self.flows.remove(&k) {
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
                || self.tokens.len() + self.pending.len() >= self.capacity
                || self.flows.len() + self.pending.len() >= MAX_FLOWS * 3
            {
                Err(io::Error::other("连接或文件描述符预算已满"))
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
        if *current != id || p.opening != d.opening {
            return;
        }
        let mut result = d.result;
        if now >= p.until {
            result = if !p.opening && self.options.allow_on_timeout {
                Ok(None)
            } else {
                Err(io::ErrorKind::TimedOut.into())
            };
        }
        if matches!(result, Ok(None)) {
            match self.admissions.open(p, now) {
                Ok(()) => return,
                Err(e) => result = Err(e),
            }
        }
        let Some((_, p)) = self.pending.remove(&k) else {
            return;
        };
        let Some((body, raw)) = p.packets.first() else {
            return;
        };
        self.out.flow = id;
        let fd = match result {
            Ok(Some(fd)) => fd,
            Ok(None) => return,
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
            Transport::Tcp(Box::new(Tcp::new(socket, k, &s, isn, now, self.out.mtu)))
        } else {
            Transport::Udp(Datagram {
                socket: UdpSocket::from(fd),
                last: now,
                quote: Vec::new(),
            })
        };
        self.flows.insert(
            k,
            Flow {
                id,
                mask: 0,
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
            (Transport::Tcp(t), Some(s)) => t.input(&s, now, &mut self.out),
            (Transport::Udp(d), _) => d.send(k, body, raw, now).map(|_| true),
            _ => return,
        }
        .and_then(|keep| {
            if keep {
                f.arm(&self.poll)?
            }
            Ok(keep)
        });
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
        if matches!(&f.transport,Transport::Tcp(t) if t.socket.is_none()) {
            self.tokens.remove(&f.id);
        }
        if let Err(e) = result {
            f.fail(k, e, &mut self.out);
            self.remove(k)
        }
    }
    fn tick(&mut self, now: Instant) {
        self.fragments.expire(now);
        let expired: Vec<_> = self
            .pending
            .iter()
            .filter_map(|(&key, (id, p))| (now >= p.until).then_some((key, *id, p.opening)))
            .collect();
        for (key, id, opening) in expired {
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
        self.flows.retain(|k, f| {
            self.out.flow = f.id;
            let keep = match &mut f.transport {
                Transport::Tcp(t) => t.tick(now, &mut self.out),
                Transport::Udp(d) => {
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
            }
            keep
        });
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
            let n = match self.poll.wait(
                &mut events,
                next.saturating_duration_since(Instant::now()).as_millis() as i32 + 1,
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
                        self.admissions.drain();
                        while let Some(d) = self.admissions.take() {
                            self.decision(d, now)
                        }
                    }
                    TUN => {
                        if event.mask & ERROR != 0 {
                            return Err(io::Error::other("虚拟网卡已断开"));
                        }
                        if event.mask & OUT != 0 {
                            self.out.drain()
                        }
                        if event.mask & IN != 0 {
                            for _ in 0..512 {
                                match self.out.tun.read(&mut buf) {
                                    Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                                    Ok(n) => {
                                        down_since = None;
                                        self.input(&buf[..n], now)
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
                        }
                    }
                    id => self.ready(id, event.mask, now, &mut buf),
                }
            }
            if now >= next {
                self.tick(now);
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
                "无效的连接判定超时",
            ));
        }
        if !(576..=32768).contains(&mtu) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "无效虚拟网卡 MTU",
            ));
        }
        sys::nonblocking(fd.as_fd())?;
        let poll = Poll::new()?;
        let (tx, rx) = sync_channel::<Packet>((12 * 1024 * 1024 / usize::from(mtu)).min(8192));
        let sink = host.clone();
        let observer = thread::Builder::new()
            .name("tun-observer".into())
            .spawn(move || {
                for p in rx {
                    sink.packet(p.out, &p.raw, p.info);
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
        let mut relay = Relay {
            options,
            admissions: admit::Admissions::new(host, stop.clone())?,
            pending: HashMap::new(),
            capacity: admit::capacity(),
            out,
            poll,
            flows: HashMap::new(),
            tokens: HashMap::new(),
            next: 4,
            fragments: Fragments::default(),
            random: std::collections::hash_map::RandomState::new(),
        };
        let result = relay.run(&stop);
        stop.stop();
        let report = std::mem::take(&mut relay.out.report);
        drop(relay); // release TUN and all upstream sockets before draining observer
        let deadline = Instant::now() + Duration::from_millis(250);
        while !observer.is_finished() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1))
        }
        if observer.is_finished() && observer.join().is_err() {
            return Err(io::Error::other("转发观察回调异常退出"));
        }
        result.map(|()| report)
    }
}
