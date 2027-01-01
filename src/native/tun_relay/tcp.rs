//! The phone-side TCP endpoint. The Internet-facing leg is a normal kernel
//! TcpStream. Never acknowledge data merely because it was present in a packet:
//! it must have reached the socket or have a reserved place in `up`.
use super::{
    control::{Gate, CHUNK},
    ip::{u16_at, u32_at},
    sys::{ERROR, IN, OUT},
    Direction::{Inbound, Outbound},
    Key, Output,
};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    time::{Duration, Instant},
};

const FIN: u8 = 1;
const SYN: u8 = 2;
const RST: u8 = 4;
const PSH: u8 = 8;
const ACK: u8 = 16;
const CREDIT: usize = 128 * 1024;
const SCALE: u8 = 2;
const RTO: Duration = Duration::from_millis(500);
fn before(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) < 0
}

pub struct Segment<'a> {
    seq: u32,
    ack: u32,
    flags: u8,
    window: u16,
    options: &'a [u8],
    data: &'a [u8],
}
impl<'a> Segment<'a> {
    pub fn parse(b: &'a [u8]) -> Option<Self> {
        if b.len() < 20 {
            return None;
        }
        let h = usize::from(b[12] >> 4) * 4;
        Some(Self {
            seq: u32_at(b, 4),
            ack: u32_at(b, 8),
            flags: b[13],
            window: u16_at(b, 14),
            options: b.get(20..h)?,
            data: b.get(h..)?,
        })
    }
    pub fn syn(&self) -> bool {
        self.flags & (SYN | RST | ACK | FIN) == SYN
    }
    pub fn reset(&self, k: Key, out: &mut Output) {
        if self.flags & RST != 0 {
            return;
        }
        let (seq, ack, flags) = if self.flags & ACK != 0 {
            (self.ack, 0, RST)
        } else {
            let n = self.data.len() as u32
                + u32::from(self.flags & SYN != 0)
                + u32::from(self.flags & FIN != 0);
            (0, self.seq.wrapping_add(n), RST | ACK)
        };
        out.send(k, segment(k, seq, ack, flags, 0, &[], &[]));
    }
    fn negotiate(&self, v4: bool, mtu: usize) -> (u16, usize, Option<u8>) {
        let local = mtu - if v4 { 40 } else { 60 };
        let mut mss = if v4 { 536 } else { 1220 };
        let mut scale = None;
        let mut opt = self.options;
        while let Some(&kind) = opt.first() {
            match kind {
                0 => break,
                1 => {
                    opt = &opt[1..];
                    continue;
                }
                _ => (),
            }
            let n = usize::from(*opt.get(1).unwrap_or(&0));
            if n < 2 || n > opt.len() {
                break;
            }
            match (kind, n) {
                (2, 4) => mss = usize::from(u16_at(opt, 2)).max(1),
                (3, 3) => scale = Some(opt[2].min(14)),
                _ => (),
            }
            opt = &opt[n..];
        }
        (local as u16, mss.min(local), scale)
    }
}
fn segment(
    k: Key,
    seq: u32,
    ack: u32,
    flags: u8,
    window: u16,
    opts: &[u8],
    data: &[u8],
) -> Vec<u8> {
    let mut b = Vec::with_capacity(20 + opts.len() + data.len());
    b.extend_from_slice(&k.remote.port().to_be_bytes());
    b.extend_from_slice(&k.local.port().to_be_bytes());
    b.extend_from_slice(&seq.to_be_bytes());
    b.extend_from_slice(&ack.to_be_bytes());
    b.extend_from_slice(&[((20 + opts.len()) as u8) << 2, flags]);
    b.extend_from_slice(&window.to_be_bytes());
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(opts);
    b.extend_from_slice(data);
    b
}
struct Hole {
    seq: u32,
    data: Vec<u8>,
    fin: bool,
}
struct Flight {
    seq: u32,
    flags: u8,
    data: Vec<u8>,
}
#[derive(PartialEq)]
enum Phase {
    Connecting,
    SynReceived,
    Open,
    TimeWait,
}

pub struct Tcp {
    pub socket: Option<TcpStream>,
    k: Key,
    phase: Phase,
    client_isn: u32,
    rcv: u32,
    nxt: u32,
    una: u32,
    local_mss: u16,
    mss: usize,
    scale: Option<u8>,
    peer_window: u32,
    wl: (u32, u32),
    last_window: u32,
    up: VecDeque<u8>,
    holes: Vec<Hole>,
    hole_bytes: usize,
    flight: VecDeque<Flight>,
    peer_fin: bool,
    shutdown: bool,
    our_fin: bool,
    active: Instant,
    timer: Instant,
    retries: u8,
    probe: Instant,
    dupacks: u8,
    /// Set for shaped or intercepted connections. Content then goes
    /// up -> gate -> send -> socket and socket -> gate -> down -> flight.
    pub gate: Option<Box<Gate>>,
    send: VecDeque<u8>,
    send_fin: bool,
    down: VecDeque<u8>,
    down_fin: bool,
    /// The app's FIN was handed to the gate.
    offered_fin: bool,
    /// The upstream has nothing more to say, or nobody listens to it.
    eof: bool,
    /// Acknowledge and forget further app data.
    discard: bool,
    /// In-order input was accepted but not yet passed on; see `settle`.
    pub unsettled: bool,
    ack_due: bool,
    /// `socket` is one end of a socket pair, see `serve`.
    pub served: bool,
}
impl Tcp {
    pub fn new(
        socket: TcpStream,
        k: Key,
        s: &Segment<'_>,
        isn: u32,
        now: Instant,
        mtu: usize,
    ) -> Self {
        let (local_mss, mss, scale) = s.negotiate(k.local.is_ipv4(), mtu);
        let _ = socket.set_nodelay(true);
        Self {
            socket: Some(socket),
            k,
            phase: Phase::Connecting,
            client_isn: s.seq,
            rcv: s.seq.wrapping_add(1),
            nxt: isn,
            una: isn,
            local_mss,
            mss,
            scale,
            peer_window: s.window.into(),
            wl: (s.seq, 0),
            last_window: 0,
            up: VecDeque::new(),
            holes: vec![],
            hole_bytes: 0,
            flight: VecDeque::new(),
            peer_fin: false,
            shutdown: false,
            our_fin: false,
            active: now,
            timer: now,
            retries: 0,
            probe: now,
            dupacks: 0,
            gate: None,
            send: VecDeque::new(),
            send_fin: false,
            down: VecDeque::new(),
            down_fin: false,
            offered_fin: false,
            eof: false,
            discard: false,
            unsettled: false,
            ack_due: false,
            served: false,
        }
    }
    pub fn reuse(&self, s: &Segment<'_>) -> bool {
        self.phase == Phase::TimeWait && s.syn() && s.seq != self.client_isn
    }
    fn room(&self) -> usize {
        let outstanding = self.nxt.wrapping_sub(self.una) as usize;
        if self.our_fin || self.flight.len() >= 512 {
            return 0;
        }
        CREDIT
            .min(self.peer_window as usize)
            .saturating_sub(outstanding)
    }
    pub fn interest(&self) -> u32 {
        match self.phase {
            Phase::Connecting if self.served => IN,
            Phase::Connecting => IN | OUT,
            Phase::Open if self.gate.is_some() => {
                (if self.send.is_empty() { 0 } else { OUT })
                    | (if self.wants_read() { IN } else { 0 })
            }
            Phase::Open => {
                (if self.up.is_empty() { 0 } else { OUT }) | (if self.room() > 0 { IN } else { 0 })
            }
            _ => 0,
        }
    }
    fn emit(&self, seq: u32, flags: u8, data: &[u8], out: &mut Output) -> u32 {
        let mut opts = [2, 4, 0, 0, 1, 3, 3, SCALE];
        opts[2..4].copy_from_slice(&self.local_mss.to_be_bytes());
        let syn = flags & SYN != 0;
        let n = if !syn {
            0
        } else if self.scale.is_some() {
            8
        } else {
            4
        };
        let scale = if syn || self.scale.is_none() {
            0
        } else {
            SCALE
        };
        let win = ((CREDIT - self.up.len()) >> scale).min(65535) as u16;
        // Simulated loss: the segment stays in `flight` and is sent again later.
        if data.is_empty() || !self.gate.as_ref().is_some_and(|g| g.lose()) {
            out.send(
                self.k,
                segment(self.k, seq, self.rcv, flags, win, &opts[..n], data),
            );
        }
        u32::from(win) << scale
    }
    fn ack(&mut self, out: &mut Output) {
        self.ack_due = false;
        self.last_window = self.emit(self.nxt, ACK, &[], out)
    }
    fn transmit(&mut self, flags: u8, data: &[u8], now: Instant, out: &mut Output) {
        if self.flight.is_empty() {
            self.timer = now;
            self.retries = 0;
        }
        self.ack_due = false;
        self.last_window = self.emit(self.nxt, flags, data, out);
        self.flight.push_back(Flight {
            seq: self.nxt,
            flags,
            data: data.to_vec(),
        });
        self.nxt = self
            .nxt
            .wrapping_add(data.len() as u32 + u32::from(flags & (SYN | FIN) != 0));
    }
    fn resend(&mut self, now: Instant, out: &mut Output) {
        if let Some(f) = self.flight.front() {
            self.last_window = self.emit(f.seq, f.flags, &f.data, out);
            self.timer = now;
        }
    }
    pub fn abort(&self, out: &mut Output) {
        if self.phase != Phase::TimeWait {
            self.emit(
                if self.phase == Phase::Connecting {
                    0
                } else {
                    self.nxt
                },
                RST | ACK,
                &[],
                out,
            );
        }
    }
    fn acknowledge(&mut self, ack: u32, now: Instant) {
        self.una = ack;
        self.timer = now;
        self.retries = 0;
        self.dupacks = 0;
        while let Some(f) = self.flight.front_mut() {
            if !before(f.seq, ack) {
                break;
            }
            let n = ack.wrapping_sub(f.seq) as usize;
            if n < f.data.len() {
                f.data.drain(..n);
                f.seq = ack;
                break;
            }
            self.flight.pop_front();
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        let socket = self.socket.as_mut().ok_or(io::ErrorKind::NotConnected)?;
        let (queue, fin) = if self.gate.is_some() {
            (&mut self.send, self.send_fin)
        } else {
            (&mut self.up, self.peer_fin)
        };
        while !queue.is_empty() {
            match socket.write(queue.as_slices().0) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    queue.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        if queue.is_empty() && fin && !self.shutdown {
            self.shutdown = true;
            if let Err(e) = socket.shutdown(Shutdown::Write) {
                if e.kind() != io::ErrorKind::NotConnected {
                    return Err(e);
                }
            }
        }
        Ok(())
    }
    fn wants_read(&self) -> bool {
        !self.eof && self.down.len() < CHUNK && self.gate.as_ref().is_some_and(|g| g.idle(Inbound))
    }
    /// When a gated connection must be pumped without any packet arriving.
    pub fn deadline(&self) -> Option<Instant> {
        if self.phase != Phase::Open {
            return None;
        }
        let blocked = [self.send.len() >= CREDIT, self.down.len() >= CREDIT];
        self.gate.as_ref()?.deadline(blocked)
    }
    /// Move content through the gate as far as decisions, pacing and both
    /// destinations allow. Every queue on the way is bounded, so a paused
    /// connection ends up as a closed TCP window on either side.
    fn pump(&mut self, now: Instant, out: &mut Output) -> io::Result<()> {
        if self.phase != Phase::Open {
            return Ok(());
        }
        let Some(mut gate) = self.gate.take() else {
            return Ok(());
        };
        let mut drained = false;
        loop {
            let mut moved = false;
            if self.discard {
                self.up.clear();
            } else if gate.idle(Outbound)
                && !self.offered_fin
                && (!self.up.is_empty() || self.peer_fin)
            {
                let n = self.up.len().min(CHUNK);
                let bytes: Vec<u8> = self.up.drain(..n).collect();
                let end = self.peer_fin && self.up.is_empty();
                gate.offer(Outbound, &bytes, end);
                self.offered_fin = end;
                (moved, drained) = (true, true);
            }
            gate.advance(now);
            for m in gate.modified.drain(..) {
                out.modified(m);
            }
            if gate.closed {
                self.gate = Some(gate);
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "connection closed by a rule",
                ));
            }
            if gate.cut == Some(Outbound) && !self.eof {
                // Answered in the server's place: it is no longer involved.
                (self.eof, self.shutdown, self.send_fin) = (true, true, true);
                self.send.clear();
                if let Some(socket) = &self.socket {
                    let _ = socket.shutdown(Shutdown::Both);
                }
            }
            self.discard |= gate.cut.is_some();
            while self.send.len() < CREDIT {
                let Some(unit) = gate.next(Outbound, now) else {
                    break;
                };
                moved = true;
                if !self.send_fin {
                    self.send.extend(unit.bytes);
                    self.send_fin = unit.end;
                }
            }
            while self.down.len() < CREDIT {
                let Some(unit) = gate.next(Inbound, now) else {
                    break;
                };
                moved = true;
                if !self.down_fin {
                    self.down.extend(unit.bytes);
                    self.down_fin = unit.end;
                }
            }
            if !moved {
                break;
            }
        }
        self.gate = Some(gate);
        self.flush()?;
        while self.room() > 0 && !self.down.is_empty() && !out.busy() {
            let n = self.room().min(self.mss).min(self.down.len());
            let data: Vec<u8> = self.down.drain(..n).collect();
            self.active = now;
            self.transmit(PSH | ACK, &data, now, out);
        }
        if self.down.is_empty() && self.down_fin && !self.our_fin && self.flight.len() < 512 {
            self.our_fin = true;
            self.transmit(FIN | ACK, &[], now, out);
        }
        // Everything just taken out of `up` reopened the receive window.
        if drained && (self.last_window as usize) < CREDIT / 4 {
            self.ack(out);
        }
        Ok(())
    }
    fn contiguous(&mut self, seq: u32, data: &[u8], fin: bool) {
        let skip = self.rcv.wrapping_sub(seq) as usize;
        if skip > data.len() || self.peer_fin {
            return;
        }
        let n = (data.len() - skip).min(CREDIT - self.up.len());
        self.up.extend(&data[skip..skip + n]);
        self.rcv = self.rcv.wrapping_add(n as u32);
        if fin && skip + n == data.len() && self.up.len() < CREDIT {
            self.peer_fin = true;
            self.rcv = self.rcv.wrapping_add(1)
        }
    }
    fn receive(&mut self, s: &Segment<'_>) {
        if self.peer_fin {
            return;
        }
        let fin = s.flags & FIN != 0;
        if before(self.rcv, s.seq) {
            let end = s.seq.wrapping_sub(self.rcv) as usize + s.data.len() + usize::from(fin);
            if end <= CREDIT - self.up.len()
                && self.holes.len() < 64
                && self.hole_bytes + s.data.len() <= CREDIT
                && !self
                    .holes
                    .iter()
                    .any(|h| h.seq == s.seq && h.data.len() >= s.data.len())
            {
                self.hole_bytes += s.data.len();
                self.holes.push(Hole {
                    seq: s.seq,
                    data: s.data.to_vec(),
                    fin,
                });
            }
            return;
        }
        self.contiguous(s.seq, s.data, fin);
        while let Some(i) = self.holes.iter().position(|h| !before(self.rcv, h.seq)) {
            let h = self.holes.swap_remove(i);
            self.hole_bytes -= h.data.len();
            self.contiguous(h.seq, &h.data, h.fin);
        }
    }
    fn finish(&mut self, now: Instant) {
        if self.shutdown && self.peer_fin && self.our_fin && self.flight.is_empty() {
            // Only the sequence state survives TIME_WAIT. The upstream kernel
            // handles its own FIN lifetime after close; don't pin an fd per URL.
            self.socket = None;
            self.holes = Vec::new();
            self.up = VecDeque::new();
            self.flight = VecDeque::new();
            self.gate = None;
            self.send = VecDeque::new();
            self.down = VecDeque::new();
            self.phase = Phase::TimeWait;
            self.active = now;
        }
    }
    /// Pass on what a run of segments brought: one upstream write and one ACK
    /// for all of them rather than for each. The caller does this as soon as the
    /// TUN has nothing more to read, so a lone segment isn't delayed.
    fn settle(&mut self, now: Instant, out: &mut Output) -> io::Result<()> {
        self.unsettled = false;
        if self.gate.is_some() {
            self.pump(now, out)?;
        } else {
            self.flush()?;
        }
        if self.ack_due {
            self.ack(out)
        }
        self.finish(now);
        Ok(())
    }
    /// If this leaves `unsettled` set, call `ready` once the TUN is drained.
    pub fn input(&mut self, s: &Segment<'_>, now: Instant, out: &mut Output) -> io::Result<bool> {
        if s.flags & RST != 0 {
            if self.phase != Phase::TimeWait && s.seq == self.rcv {
                if self.unsettled {
                    let _ = self.settle(now, out); // sent before the RST
                }
                return Ok(false);
            }
            if self.phase == Phase::Open {
                self.ack(out)
            }
            return Ok(true);
        }
        if self.phase == Phase::Connecting {
            return Ok(true);
        }
        if s.flags & SYN != 0 {
            if s.syn() && self.phase == Phase::SynReceived && s.seq == self.client_isn {
                self.resend(now, out)
            } else {
                self.ack(out)
            }
            return Ok(true);
        }
        if self.phase == Phase::TimeWait {
            if s.flags & FIN != 0 {
                self.ack(out);
                self.active = now;
            }
            return Ok(true);
        }
        if s.flags & ACK == 0
            || (!s.data.is_empty() && self.gate.as_ref().is_some_and(|g| g.lose()))
        {
            return Ok(true);
        }
        let end = s
            .seq
            .wrapping_add(s.data.len() as u32 + u32::from(s.flags & FIN != 0));
        let gap = s.seq.wrapping_sub(self.rcv) as i32;
        if before(end, self.rcv)
            || (gap > 0 && gap as usize >= CREDIT - self.up.len())
            || before(self.nxt, s.ack)
        {
            self.ack(out);
            return Ok(true);
        }
        if self.phase == Phase::SynReceived {
            if s.ack != self.nxt || s.seq != self.rcv {
                return Ok(true);
            }
            self.phase = Phase::Open;
        }
        self.active = now;
        if !before(s.ack, self.una) {
            let window = u32::from(s.window) << self.scale.unwrap_or(0);
            if before(self.una, s.ack) {
                self.acknowledge(s.ack, now)
            } else if self.peer_window == window
                && !self.flight.is_empty()
                && s.data.is_empty()
                && s.flags == ACK
            {
                self.dupacks = self.dupacks.saturating_add(1);
                if self.dupacks == 3 {
                    self.resend(now, out)
                }
            }
            if before(self.wl.0, s.seq) || (self.wl.0 == s.seq && !before(s.ack, self.wl.1)) {
                self.peer_window = window;
                self.wl = (s.seq, s.ack);
            }
        }
        if s.flags & FIN != 0 || !s.data.is_empty() {
            // The app needs to hear about each gap and repetition at once.
            let in_order = s.seq == self.rcv && self.holes.is_empty();
            self.receive(s);
            if self.discard {
                self.up.clear();
            }
            self.ack_due = true;
            self.unsettled = true;
            if !in_order || self.peer_fin || self.up.len() >= CREDIT / 2 {
                self.settle(now, out)?;
            }
        } else if self.gate.is_some() {
            self.unsettled = true;
        } else {
            self.finish(now);
        }
        Ok(true)
    }
    /// `mask` 0 means a decision or a timer rather than a socket event.
    pub fn ready(
        &mut self,
        mask: u32,
        now: Instant,
        out: &mut Output,
        buf: &mut [u8],
    ) -> io::Result<()> {
        let Some(socket) = self.socket.as_ref() else {
            return Ok(());
        };
        if self.phase == Phase::Connecting || mask & ERROR != 0 {
            if let Some(e) = socket.take_error()? {
                return Err(e);
            }
        }
        if self.phase == Phase::Connecting {
            if mask == 0 {
                return Ok(());
            }
            if self.served {
                let mut socket = socket;
                match socket.read(&mut [0]) {
                    Ok(0) => return Err(io::ErrorKind::ConnectionRefused.into()),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                    other => other?,
                };
            } else {
                socket.peer_addr()?;
            }
            self.phase = Phase::SynReceived;
            self.active = now;
            self.transmit(SYN | ACK, &[], now, out);
            return Ok(());
        }
        if self.phase != Phase::Open {
            return Ok(());
        }
        if self.unsettled {
            self.settle(now, out)?;
            if mask == 0 {
                return Ok(());
            }
        }
        if self.gate.is_some() {
            let mut budget = 256 * 1024;
            while mask & (IN | ERROR) != 0 && budget > 0 && self.wants_read() {
                let Some(socket) = self.socket.as_mut() else {
                    break;
                };
                let n = budget.min(CHUNK).min(buf.len());
                match socket.read(&mut buf[..n]) {
                    Ok(n) => {
                        self.active = now;
                        self.eof = n == 0;
                        budget -= n;
                        if let Some(gate) = &mut self.gate {
                            gate.offer(Inbound, &buf[..n], n == 0);
                        }
                        self.pump(now, out)?;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
            self.pump(now, out)?;
            self.finish(now);
            return Ok(());
        }
        if !self.up.is_empty() && mask & (OUT | ERROR) != 0 {
            self.flush()?;
            if CREDIT - self.up.len() >= self.last_window as usize + self.local_mss as usize
                || self.last_window == 0
            {
                self.ack(out)
            }
        }
        let mut budget = 64 * 1024;
        while mask & (IN | ERROR) != 0 && budget > 0 && self.room() > 0 && !out.busy() {
            let n = self
                .room()
                .min(budget)
                .min(buf.len())
                .min((512 - self.flight.len()) * self.mss);
            let Some(socket) = self.socket.as_mut() else {
                break;
            };
            match socket.read(&mut buf[..n]) {
                Ok(0) => {
                    self.our_fin = true;
                    self.transmit(FIN | ACK, &[], now, out);
                    break;
                }
                Ok(n) => {
                    self.active = now;
                    budget -= n;
                    for data in buf[..n].chunks(self.mss) {
                        self.transmit(PSH | ACK, data, now, out);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        self.finish(now);
        Ok(())
    }
    pub fn tick(&mut self, now: Instant, out: &mut Output) -> bool {
        if self.gate.as_ref().is_some_and(|g| g.holding()) {
            self.active = now; // waiting for a person or a timer, not for a peer
        }
        let idle = now.duration_since(self.active);
        let limit = match self.phase {
            Phase::Connecting if self.served => 90,
            Phase::Connecting => 20,
            Phase::SynReceived => 30,
            Phase::TimeWait => 60,
            Phase::Open if self.peer_fin || self.our_fin => 300,
            Phase::Open => 7200,
        };
        if idle.as_secs() >= limit {
            self.abort(out);
            return false;
        }
        if !self.flight.is_empty()
            && now.duration_since(self.timer) >= RTO * (1 << self.retries.min(4))
        {
            if self.retries >= 9 {
                self.abort(out);
                return false;
            }
            self.retries += 1;
            self.resend(now, out);
        } else if self.phase == Phase::Open
            && self.flight.is_empty()
            && !self.our_fin
            && now.duration_since(self.probe).as_secs()
                >= if self.peer_window == 0 { 2 } else { 60 }
            && (self.peer_window == 0 || idle.as_secs() >= 60)
        {
            self.probe = now;
            self.emit(self.nxt.wrapping_sub(1), ACK, &[], out);
        }
        true
    }
}
