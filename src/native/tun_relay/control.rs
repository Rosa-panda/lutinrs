//! Per-flow firewall decisions and payload pacing. The relay is the only writer
//! of transport state. Callbacks can settle a ticket but never own a socket.
use super::{FlowInfo, RelayHost, StopSignal};
use std::{
    cell::Cell,
    collections::VecDeque,
    io,
    os::unix::net::UnixDatagram,
    sync::{
        mpsc::{sync_channel, SyncSender},
        Arc, Mutex, Weak,
    },
    thread,
    time::{Duration, Instant},
};

/// What to do with a new connection, returned by `RelayHost::route`.
#[derive(Clone, Debug)]
pub enum Route {
    Reject,
    Forward,
    Shape(Shaper),
    Intercept(InterceptOptions),
    /// Made by [`Route::serve`]: this process is the server.
    Serve(super::serve::Endpoint),
}

/// Simulated network conditions: delay, jitter, loss and bandwidth.
///
/// One setting per flow, applied independently to each direction. Changes
/// affect subsequent content, not an already scheduled release. This simulates
/// payload delivery, not handshake latency or a full network qdisc. At most
/// about 256 KiB (or 256 datagrams) wait per direction, which caps throughput
/// at that much per `delay`; further datagrams are lost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    /// Added to everything without reducing throughput (up to 60 s).
    pub delay: Duration,
    /// Uniform +/- jitter around `delay`, floored at zero (up to 60 s).
    pub jitter: Duration,
    /// 0..=1000. UDP loses whole datagrams. TCP loses attempts at the TUN
    /// endpoint (data segments only, including retries), never stream bytes.
    pub loss_per_mille: u16,
    /// Payload bytes/s per direction, 0 = unlimited, otherwise at least 1024.
    /// Not a promise of minimum throughput.
    pub bytes_per_second: u64,
}
fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
impl Shape {
    fn check(self) -> io::Result<()> {
        if self.delay.max(self.jitter) > Duration::from_secs(60) {
            return Err(invalid("delay and jitter must each be at most 60 s"));
        }
        if self.loss_per_mille > 1000 {
            return Err(invalid("loss per mille must be 0..=1000"));
        }
        if (1..1024).contains(&self.bytes_per_second) {
            return Err(invalid("bytes per second must be at least 1024, or 0 for no limit"));
        }
        Ok(())
    }
}

/// Settings are live: clone to keep a handle. Use a new handle for each independent policy.
#[derive(Clone, Debug, Default)]
pub struct Shaper(Arc<Mutex<Shape>>);
impl Shaper {
    pub fn new(shape: Shape) -> io::Result<Self> {
        shape.check()?;
        Ok(Self(Arc::new(Mutex::new(shape))))
    }
    pub fn set(&self, shape: Shape) -> io::Result<()> {
        shape.check()?;
        *self.0.lock().unwrap() = shape;
        Ok(())
    }
    pub fn get(&self) -> Shape {
        *self.0.lock().unwrap()
    }
}

/// What happens to content nobody decided about in time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Fallback {
    Pass,
    Disconnect,
}
#[derive(Clone, Debug)]
pub struct InterceptOptions {
    /// Per item, including worker queueing time. 1 ms through 24 hours.
    pub timeout: Duration,
    /// Also used if the callback drops its reply or the work queue is full.
    pub on_timeout: Fallback,
    pub shaper: Option<Shaper>,
}
impl Default for InterceptOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            on_timeout: Fallback::Disconnect,
            shaper: None,
        }
    }
}
fn check_timeout(t: Duration) -> io::Result<()> {
    if !(Duration::from_millis(1)..=Duration::from_secs(86400)).contains(&t) {
        return Err(invalid("reply timeout must be 1 ms..=24 h"));
    }
    Ok(())
}
/// Which way data travels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Direction {
    /// App to server.
    Outbound,
    /// Server to app.
    Inbound,
}
use Direction::{Inbound, Outbound};
/// One piece of a connection, waiting for a `Verdict`.
#[derive(Debug, Clone)]
pub struct Content {
    /// `time_ns` is the flow's first TUN timestamp.
    pub flow: FlowInfo,
    pub direction: Direction,
    /// One complete UDP payload or at most 64 KiB of contiguous TCP data.
    /// No TLS decryption. TCP boundaries are not application message boundaries.
    pub bytes: Arc<[u8]>,
    /// TCP FIN, possibly with the last bytes. Never set for empty UDP packets.
    pub end: bool,
}
/// Largest payload accepted by `Replace` or `Respond` on a TCP connection.
pub const MAX_STREAM_PAYLOAD: usize = 32 * 1024 * 1024;
/// Largest UDP payload accepted by `Replace` or `Respond`.
pub const MAX_DATAGRAM_PAYLOAD: usize = 65507;

/// The decision about one piece of intercepted content.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    /// Deliver the content unchanged.
    Pass,
    /// Discard one UDP datagram. For TCP closes the connection like Disconnect:
    /// use `Replace(vec![])` to remove bytes and keep the stream going.
    Drop,
    /// RST for TCP, port unreachable for UDP. Unsent content is discarded.
    Disconnect,
    /// Deliver these bytes in place of the content, in the same direction. A
    /// stream may grow or shrink, and its `end` is kept: to rewrite a message
    /// spanning several items, answer the first ones with an empty replacement
    /// and the last one with the whole new message.
    Replace(Vec<u8>),
    /// Discard the content and send these bytes back to its sender, who sees
    /// them coming from the peer. They follow whatever was already approved in
    /// that direction and are not offered to `intercept` again.
    ///
    /// `true` (TCP only) also ends the stream after the last byte; whatever the
    /// app sends later is discarded. Answering the app this way closes the
    /// connection to the server. Answering the server half-closes it, and the
    /// rest of its response is still offered and delivered.
    ///
    /// Bytes for a direction that already ended are discarded.
    ///
    /// A TCP connection is only accepted once the server was reached, so an
    /// unreachable server cannot be stood in for. UDP has no such condition.
    Respond(Vec<u8>, bool),
    /// `Replace(forward)` and `Respond(back, end)` as one step, for when a
    /// decision frees data for both sides, such as an HTTP upgrade. For UDP an
    /// empty part sends nothing. `forward` must be empty when `end` closes the
    /// connection to the server.
    Both {
        forward: Vec<u8>,
        back: Vec<u8>,
        end: bool,
    },
}
impl Verdict {
    fn check(&self, protocol: u8, direction: Direction) -> io::Result<()> {
        let (bytes, end) = match self {
            Verdict::Replace(b) => (b, false),
            Verdict::Respond(b, end) => (b, *end),
            Verdict::Both { forward, back, end } => {
                if *end && direction == Outbound && !forward.is_empty() {
                    return Err(invalid("ending the app side also disconnects the server, so forward must be empty"));
                }
                (
                    if forward.len() > back.len() {
                        forward
                    } else {
                        back
                    },
                    *end,
                )
            }
            _ => return Ok(()),
        };
        if protocol == 17 && end {
            return Err(invalid(
                "UDP has no end marker; set the second argument of Respond to false",
            ));
        }
        if protocol == 17 && bytes.len() > MAX_DATAGRAM_PAYLOAD {
            return Err(invalid("a UDP datagram has at most 65507 bytes"));
        }
        if bytes.len() > MAX_STREAM_PAYLOAD {
            return Err(invalid("one reply takes at most 32 MiB; answer in several parts"));
        }
        Ok(())
    }
}
/// What `Replace`, `Respond` or `Both` did (one event per direction), for logs
/// and "modified" marks. Reported to `RelayHost::modified`; the packets given to `RelayHost::packet` show the
/// app side of the relay, not what the server received.
#[derive(Clone, Debug)]
pub struct Modification {
    pub original: Content,
    /// Direction `bytes` travel: the original one for `Replace`, the opposite
    /// one for `Respond`.
    pub direction: Direction,
    pub bytes: Arc<[u8]>,
    /// The stream ends after `bytes`.
    pub end: bool,
}
struct Decision {
    until: Instant,
    fallback: Fallback,
    result: Option<(Verdict, Option<Shape>)>,
    closed: bool,
}
impl Decision {
    fn expire(&mut self) {
        self.result = Some((
            match self.fallback {
                Fallback::Pass => Verdict::Pass,
                Fallback::Disconnect => Verdict::Disconnect,
            },
            None,
        ));
    }
}
struct Ticket {
    state: Mutex<Decision>,
    wake: Weak<UnixDatagram>,
    stop: Weak<StopSignal>,
    id: u64,
    protocol: u8,
    direction: Direction,
}
impl Ticket {
    fn notify(&self) {
        if let Some(wake) = self.wake.upgrade() {
            // Full socket: the bounded periodic scan also processes the result.
            let _ = wake.send(&self.id.to_ne_bytes());
        }
    }
    fn open(&self) -> io::Result<std::sync::MutexGuard<'_, Decision>> {
        let state = self.state.lock().unwrap();
        if state.closed || self.stop.upgrade().is_none_or(|s| s.stopped()) {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the connection or forwarding has ended",
            ));
        }
        if state.result.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "this content was already answered",
            ));
        }
        if Instant::now() >= state.until {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the reply came too late"));
        }
        Ok(state)
    }
}
/// A single successful decision, sendable across threads. Dropping an unused
/// reply immediately selects its fallback. Disconnect/stop invalidate it.
/// Success means accepted for processing, not a network delivery receipt.
pub struct Reply(Arc<Ticket>);
impl Reply {
    pub fn deadline(&self) -> Instant {
        self.0.state.lock().unwrap().until
    }
    pub fn set_timeout(&self, timeout: Duration, fallback: Fallback) -> io::Result<()> {
        check_timeout(timeout)?;
        let mut state = self.0.open()?;
        state.until = Instant::now() + timeout;
        state.fallback = fallback;
        drop(state);
        self.0.notify();
        Ok(())
    }
    /// Settle this content once. An invalid verdict leaves the reply usable.
    pub fn respond(&self, verdict: Verdict) -> io::Result<()> {
        self.commit(verdict, None)
    }
    /// Atomically decide and set this flow's shaping. Invalid combinations
    /// consume neither the ticket nor the previous setting. When supplied, the
    /// shared Shaper is updated too; use a distinct handle per independent flow.
    pub fn respond_with_shape(&self, verdict: Verdict, shape: Shape) -> io::Result<()> {
        shape.check()?;
        if verdict == Verdict::Disconnect {
            return Err(invalid("a disconnected flow cannot be shaped; submit only the disconnect"));
        }
        self.commit(verdict, Some(shape))
    }
    fn commit(&self, verdict: Verdict, shape: Option<Shape>) -> io::Result<()> {
        verdict.check(self.0.protocol, self.0.direction)?;
        self.0.open()?.result = Some((verdict, shape));
        self.0.notify();
        Ok(())
    }
}
impl Drop for Reply {
    fn drop(&mut self) {
        // Never panic here: this also runs while a callback unwinds.
        let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        if !state.closed && state.result.is_none() {
            if thread::panicking() {
                // The code deciding this content crashed: fail the flow rather
                // than let a fallback of Pass forward what nobody checked.
                state.result = Some((Verdict::Disconnect, None));
            } else {
                state.expire();
            }
            drop(state);
            self.0.notify();
        }
    }
}

type Work = SyncSender<(Content, Reply)>;
pub(super) struct Workers {
    host: Arc<dyn RelayHost>,
    wake: Arc<UnixDatagram>,
    stop: Weak<StopSignal>,
    tx: Option<Work>,
}
impl Workers {
    pub fn new(host: Arc<dyn RelayHost>, wake: Arc<UnixDatagram>, stop: &Arc<StopSignal>) -> Self {
        Self {
            host,
            wake,
            stop: Arc::downgrade(stop),
            tx: None,
        }
    }
    fn start(&mut self) -> io::Result<Work> {
        if let Some(tx) = &self.tx {
            return Ok(tx.clone());
        }
        // At most 128 queued items (8 MiB of payload), plus four in callbacks.
        let (tx, rx) = sync_channel::<(Content, Reply)>(128);
        let jobs = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let jobs = jobs.clone();
            let host = self.host.clone();
            thread::Builder::new()
                .name("tun-firewall".into())
                .spawn(move || loop {
                    let job = jobs.lock().unwrap().recv();
                    let Ok((item, reply)) = job else { break };
                    if reply.0.open().is_ok() {
                        // On a panic the reply is dropped while unwinding,
                        // which disconnects the flow (see `Reply::drop`).
                        let _ = super::guarded("intercept", || host.intercept(item, reply));
                    }
                })?;
        }
        self.tx = Some(tx.clone());
        Ok(tx)
    }
    pub fn gate(
        &mut self,
        flow: FlowInfo,
        route: Route,
        seed: u64,
    ) -> io::Result<Option<Box<Gate>>> {
        let (shaper, policy) = match route {
            Route::Forward => return Ok(None),
            // `Serve` never reaches this: the relay opens its endpoint first.
            Route::Reject | Route::Serve(_) => return Err(io::Error::from_raw_os_error(13)),
            Route::Shape(s) => (s, None),
            Route::Intercept(o) => {
                check_timeout(o.timeout)?;
                let policy = Policy {
                    timeout: o.timeout,
                    fallback: o.on_timeout,
                    tx: self.start()?,
                    wake: Arc::downgrade(&self.wake),
                    stop: self.stop.clone(),
                };
                (o.shaper.unwrap_or_default(), Some(policy))
            }
        };
        if !matches!(flow.protocol, 6 | 17) {
            return Err(invalid(
                "shaping and holding work only for TCP or UDP; use Forward or Reject for other protocols",
            ));
        }
        Ok(Some(Box::new(Gate {
            flow,
            shaper,
            policy,
            random: Cell::new(seed.max(1)),
            lanes: Default::default(),
            modified: Vec::new(),
            cut: None,
            closed: false,
        })))
    }
}
struct Policy {
    timeout: Duration,
    fallback: Fallback,
    tx: Work,
    wake: Weak<UnixDatagram>,
    stop: Weak<StopSignal>,
}
/// Approved content waiting for its shaped release time.
pub(super) struct Unit {
    pub bytes: Vec<u8>,
    pub end: bool,
    release: Instant,
}
/// One direction of a flow: offered -> decided -> paced, strictly in order.
#[derive(Default)]
struct Lane {
    /// More than one entry only for UDP, whose sender cannot be slowed down.
    waiting: VecDeque<(Arc<[u8]>, bool)>,
    waiting_bytes: usize,
    asked: Option<(Content, Arc<Ticket>)>,
    paced: VecDeque<Unit>,
    paced_bytes: usize,
    /// When the simulated link finishes sending what is already in `paced`.
    free: Option<Instant>,
}
impl Drop for Lane {
    fn drop(&mut self) {
        if let Some((_, ticket)) = &self.asked {
            ticket.state.lock().unwrap().closed = true;
        }
    }
}
const LANE_BYTES: usize = 256 * 1024;
const LANE_DATAGRAMS: usize = 256;
/// Largest piece of a stream shown to `intercept` or read in one go.
pub(super) const CHUNK: usize = 64 * 1024;
pub(super) struct Gate {
    flow: FlowInfo,
    shaper: Shaper,
    policy: Option<Policy>,
    random: Cell<u64>,
    lanes: [Lane; 2],
    /// Drained by the flow after each `advance`.
    pub modified: Vec<Modification>,
    /// Content from this sender was answered with `end`. Either way the app's
    /// later content has nowhere to go; for `Outbound` neither has the server's.
    pub cut: Option<Direction>,
    /// A rule or fallback asked to disconnect.
    pub closed: bool,
}
impl Gate {
    fn sample(&self) -> u64 {
        let mut x = self.random.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.random.set(x);
        x
    }
    pub fn lose(&self) -> bool {
        let loss = self.shaper.get().loss_per_mille;
        loss != 0 && self.sample() % 1000 < u64::from(loss)
    }
    /// Room for another stream piece, or for reading another datagram.
    pub fn idle(&self, d: Direction) -> bool {
        let lane = &self.lanes[d as usize];
        lane.waiting.is_empty()
            && lane.asked.is_none()
            && lane.paced_bytes < LANE_BYTES
            && lane.paced.len() < LANE_DATAGRAMS
    }
    /// Content is held for a decision or a release time.
    pub fn holding(&self) -> bool {
        self.lanes
            .iter()
            .any(|l| l.asked.is_some() || !l.waiting.is_empty() || !l.paced.is_empty())
    }
    /// Next time something changes by itself. A direction whose destination is
    /// full is skipped: it resumes when the destination drains.
    pub fn deadline(&self, blocked: [bool; 2]) -> Option<Instant> {
        self.lanes
            .iter()
            .zip(blocked)
            .flat_map(|(l, blocked)| {
                [
                    l.asked.as_ref().map(|(_, t)| t.state.lock().unwrap().until),
                    l.paced.front().filter(|_| !blocked).map(|u| u.release),
                ]
            })
            .flatten()
            .min()
    }
    /// False if the bounded queue is full; only possible when not `idle`.
    pub fn offer(&mut self, d: Direction, bytes: &[u8], end: bool) -> bool {
        let lane = &mut self.lanes[d as usize];
        if lane.waiting.len() + lane.paced.len() >= LANE_DATAGRAMS
            || lane.waiting_bytes + lane.paced_bytes >= 2 * LANE_BYTES
        {
            return false;
        }
        lane.waiting_bytes += bytes.len();
        lane.waiting.push_back((bytes.into(), end));
        true
    }
    /// Collect decisions and ask for the next ones. Never blocks.
    pub fn advance(&mut self, now: Instant) {
        for d in [Outbound, Inbound] {
            while !self.closed {
                if let Some((_, ticket)) = &self.lanes[d as usize].asked {
                    let mut state = ticket.state.lock().unwrap();
                    if state.result.is_none() && now >= state.until {
                        state.expire();
                    }
                    let Some((verdict, shape)) = state.result.take() else {
                        break;
                    };
                    state.closed = true;
                    drop(state);
                    if let Some(shape) = shape {
                        *self.shaper.0.lock().unwrap() = shape;
                    }
                    if let Some((item, _)) = self.lanes[d as usize].asked.take() {
                        self.settle(item, verdict, now);
                    }
                } else {
                    let lane = &mut self.lanes[d as usize];
                    let Some((bytes, end)) = lane.waiting.pop_front() else {
                        break;
                    };
                    lane.waiting_bytes -= bytes.len();
                    if self.cut.is_some() && (d == Outbound || self.cut == Some(Outbound)) {
                        continue;
                    }
                    let Some(p) = &self.policy else {
                        self.pace(d, &bytes, end, now);
                        continue;
                    };
                    let item = Content {
                        flow: self.flow,
                        direction: d,
                        bytes,
                        end,
                    };
                    let ticket = Arc::new(Ticket {
                        state: Mutex::new(Decision {
                            until: now + p.timeout,
                            fallback: p.fallback,
                            result: None,
                            closed: false,
                        }),
                        wake: p.wake.clone(),
                        stop: p.stop.clone(),
                        id: self.flow.id,
                        protocol: self.flow.protocol,
                        direction: d,
                    });
                    // Failure drops the Reply, which settles the fallback.
                    let _ = p.tx.try_send((item.clone(), Reply(ticket.clone())));
                    self.lanes[d as usize].asked = Some((item, ticket));
                }
            }
        }
    }
    fn settle(&mut self, item: Content, verdict: Verdict, now: Instant) {
        let d = item.direction;
        let udp = self.flow.protocol == 17;
        let (forward, back) = match verdict {
            Verdict::Pass => return self.pace(d, &item.bytes, item.end, now),
            Verdict::Drop if udp => return,
            Verdict::Drop | Verdict::Disconnect => {
                self.closed = true;
                return;
            }
            Verdict::Replace(b) => (Some(b), None),
            Verdict::Respond(b, end) => (None, Some((b, end))),
            Verdict::Both { forward, back, end } => (
                Some(forward).filter(|b| !(udp && b.is_empty())),
                Some((back, end)).filter(|(b, _)| !(udp && b.is_empty())),
            ),
        };
        let other = if d == Outbound { Inbound } else { Outbound };
        let end = back.as_ref().is_some_and(|b| b.1);
        if end {
            self.cut = Some(d);
            // The other sender's undecided content has lost its destination.
            let lane = &mut self.lanes[other as usize];
            lane.waiting.clear();
            lane.waiting_bytes = 0;
            if let Some((_, t)) = lane.asked.take() {
                t.state.lock().unwrap().closed = true;
            }
        }
        // The sender's own end still arrives, unless its destination is gone.
        let item_end = item.end && !(end && d == Outbound);
        if let Some(bytes) = forward {
            self.pace(d, &bytes, item_end, now);
            self.modified.push(Modification {
                original: item.clone(),
                direction: d,
                bytes: bytes.into(),
                end: item_end,
            });
        } else if item_end {
            self.pace(d, &[], true, now);
        }
        if let Some((bytes, end)) = back {
            self.pace(other, &bytes, end, now);
            self.modified.push(Modification {
                original: item,
                direction: other,
                bytes: bytes.into(),
                end,
            });
        }
    }
    /// Serialize at the shaped rate, then add delay without reordering.
    fn pace(&mut self, d: Direction, bytes: &[u8], end: bool, now: Instant) {
        let stream = self.flow.protocol == 6;
        if stream && bytes.is_empty() && !end {
            return;
        }
        let shape = self.shaper.get();
        let rate = shape.bytes_per_second;
        let piece = match (stream, rate) {
            (false, _) => usize::MAX,
            (_, 0) => CHUNK,
            // About ten releases a second instead of one long stall per chunk.
            (_, r) => ((r / 10) as usize).clamp(1400, CHUNK),
        };
        let mut rest = bytes;
        loop {
            let (part, tail) = rest.split_at(rest.len().min(piece));
            rest = tail;
            let jitter = shape.jitter.as_nanos() as u64;
            let delay = (shape.delay.as_nanos() as u64 + self.sample() % (2 * jitter + 1))
                .saturating_sub(jitter);
            let cost = if rate == 0 {
                0
            } else {
                (part.len() as u64 * 1_000_000_000).div_ceil(rate)
            };
            let lane = &mut self.lanes[d as usize];
            let free = lane.free.map_or(now, |f| f.max(now)) + Duration::from_nanos(cost);
            lane.free = Some(free);
            let release = free + Duration::from_nanos(delay);
            let release = lane
                .paced
                .back()
                .map_or(release, |u| u.release.max(release));
            lane.paced_bytes += part.len();
            lane.paced.push_back(Unit {
                bytes: part.to_vec(),
                end: end && rest.is_empty(),
                release,
            });
            if rest.is_empty() {
                break;
            }
        }
    }
    /// The next unit whose time has come.
    pub fn next(&mut self, d: Direction, now: Instant) -> Option<Unit> {
        let lane = &mut self.lanes[d as usize];
        if lane.paced.front()?.release > now {
            return None;
        }
        let unit = lane.paced.pop_front()?;
        lane.paced_bytes -= unit.bytes.len();
        Some(unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticket(stop: &Arc<StopSignal>) -> Arc<Ticket> {
        Arc::new(Ticket {
            state: Mutex::new(Decision {
                until: Instant::now() + Duration::from_secs(10),
                fallback: Fallback::Pass,
                result: None,
                closed: false,
            }),
            wake: Weak::new(),
            stop: Arc::downgrade(stop),
            id: 1,
            protocol: 6,
            direction: Outbound,
        })
    }
    fn result(t: &Ticket) -> Option<Verdict> {
        t.state.lock().unwrap().result.as_ref().map(|r| r.0.clone())
    }

    #[test]
    fn a_reply_lost_in_a_panic_disconnects() {
        let stop = Arc::new(StopSignal::new().unwrap());
        // Dropped normally: the flow's fallback, here Pass.
        let calm = ticket(&stop);
        drop(Reply(calm.clone()));
        assert_eq!(result(&calm), Some(Verdict::Pass));
        // Dropped while the callback unwinds: the flow fails.
        let crashed = ticket(&stop);
        let reply = Reply(crashed.clone());
        let outcome = super::super::guarded("intercept", move || {
            let _held = reply;
            panic!("intercept boom");
        });
        assert!(outcome.unwrap_err().to_string().contains("intercept boom"));
        assert_eq!(result(&crashed), Some(Verdict::Disconnect));
        // A reply answered before the panic keeps its answer.
        let answered = ticket(&stop);
        let reply = Reply(answered.clone());
        let _ = super::super::guarded("intercept", move || {
            reply.respond(Verdict::Replace(b"ok".to_vec())).unwrap();
            panic!("late boom");
        });
        assert_eq!(result(&answered), Some(Verdict::Replace(b"ok".to_vec())));
    }
}
