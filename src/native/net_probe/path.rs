use super::*;

#[derive(Debug, Clone, Copy)]
pub struct PingOptions {
    pub count: u16,
    /// Minimum separation between starts.
    pub interval: Duration,
    pub timeout: Duration,
}
impl Default for PingOptions {
    fn default() -> Self {
        Self {
            count: 4,
            interval: Duration::from_secs(1),
            timeout: Duration::from_secs(1),
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub struct PingSample {
    pub seq: u16,
    pub rtt: Option<Duration>,
    /// None for a reply or silence; errors from the network count as lost.
    pub error: Option<ErrorKind>,
}
/// Round-trip statistics for one ping run. Lost probes have no RTT, not a zero RTT.
#[derive(Debug, Default, Clone, Copy)]
pub struct PingStats {
    pub sent: u16,
    pub received: u16,
    pub min: Option<Duration>,
    pub avg: Option<Duration>,
    pub max: Option<Duration>,
    /// Mean absolute RTT difference between consecutive successful probes.
    /// Loss or a sequence gap breaks a pair. `None` if there are no such pairs.
    pub jitter: Option<Duration>,
}
impl PingStats {
    /// Summarize completed samples from [`Probe::ping`] in callback order, including
    /// a partial run after cancellation or an error. No network access is needed.
    /// `sent` counts only supplied samples; missing sequence numbers are not counted
    /// as losses. An empty slice gives the default stats. More than `u16::MAX`
    /// samples cannot come from one run and return [`ErrorKind::InvalidInput`].
    pub fn from_samples(samples: &[PingSample]) -> io::Result<Self> {
        if samples.len() > usize::from(u16::MAX) {
            return Err(input("单次 Ping 最多 65535 个样本，请按次分别统计"));
        }
        let mut totals = PingTotals::default();
        for &sample in samples {
            totals.push(sample);
        }
        Ok(totals.finish())
    }
}

// Both callers supply at most u16::MAX samples. Wide sums also cover synthetic
// samples with RTTs near Duration::MAX without overflowing or rounding each step.
#[derive(Default)]
struct PingTotals {
    stats: PingStats,
    rtt_ns: u128,
    previous: Option<(u16, Duration)>,
    delta_ns: u128,
    pairs: u16,
}
impl PingTotals {
    fn push(&mut self, sample: PingSample) {
        self.stats.sent += 1;
        let previous = self.previous.take();
        let Some(rtt) = sample.rtt else { return };
        self.stats.received += 1;
        self.stats.min = Some(self.stats.min.unwrap_or(rtt).min(rtt));
        self.stats.max = Some(self.stats.max.unwrap_or(rtt).max(rtt));
        self.rtt_ns += rtt.as_nanos();
        if let Some((seq, last)) = previous {
            if seq.checked_add(1) == Some(sample.seq) {
                self.delta_ns += rtt.abs_diff(last).as_nanos();
                self.pairs += 1;
            }
        }
        self.previous = Some((sample.seq, rtt));
    }
    fn finish(mut self) -> PingStats {
        fn mean(sum: u128, count: u16) -> Option<Duration> {
            let ns = sum.checked_div(u128::from(count))?;
            Some(Duration::new(
                (ns / 1_000_000_000) as u64,
                (ns % 1_000_000_000) as u32,
            ))
        }
        self.stats.avg = mean(self.rtt_ns, self.stats.received);
        self.stats.jitter = mean(self.delta_ns, self.pairs);
        self.stats
    }
}
// Linux ping sockets supply the identifier and checksum (including IPv6 pseudo-header).
pub(super) struct Echo {
    pub socket: UdpSocket,
    packet: [u8; 16],
}
impl Echo {
    pub fn start(p: &Probe<'_>, ip: IpAddr, seq: u16, local: bool) -> io::Result<Self> {
        let socket = sys::echo(p, ip, local)?;
        let mut packet = [0; 16];
        packet[0] = if ip.is_ipv4() { 8 } else { 128 };
        packet[6..8].copy_from_slice(&seq.to_be_bytes());
        packet[8..].copy_from_slice(b"lutinrs!");
        socket.send(&packet)?;
        packet[0] = if ip.is_ipv4() { 0 } else { 129 };
        Ok(Self { socket, packet })
    }
    pub fn received(&self) -> io::Result<bool> {
        let mut b = [0; 64];
        match self.socket.recv(&mut b) {
            Ok(n) => Ok(n == self.packet.len()
                && b[..2] == self.packet[..2]
                && b[6..n] == self.packet[6..]),
            Err(e) if retry(&e) => Ok(false),
            Err(e) => Err(e),
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub struct TraceOptions {
    pub max_hops: u8,
    /// Concurrent UDP probes per TTL (1..=8).
    pub attempts: u8,
    pub timeout: Duration,
}
impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            max_hops: 30,
            attempts: 3,
            timeout: Duration::from_millis(800),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopState {
    TimeExceeded,
    Reached,
    Unreachable { kind: u8, code: u8 },
    Timeout,
}
#[derive(Debug, Clone, Copy)]
pub struct Hop {
    pub ttl: u8,
    pub attempt: u8,
    pub addr: Option<IpAddr>,
    pub rtt: Option<Duration>,
    pub state: HopState,
}
#[derive(Debug, Default, Clone)]
pub struct TraceReport {
    /// Index zero is TTL one; each row is sorted by attempt, including silence.
    pub hops: Vec<Vec<Hop>>,
    pub reached: bool,
}
struct Flight {
    socket: UdpSocket,
    attempt: u8,
    start: Instant,
}
impl Probe<'_> {
    /// Ping a host: is it reachable, and how long does a round trip take. Sends one
    /// ICMP echo at a time. `None` RTT is a lost packet, not zero latency.
    /// ```no_run
    /// use lutin_android_bridge::native::net_probe::{Probe, PingOptions};
    /// let stats = Probe::default().ping([127,0,0,1].into(), PingOptions::default(),
    ///     |reply| println!("{}: {:?}", reply.seq, reply.rtt))?;
    /// # Ok::<(),std::io::Error>(())
    /// ```
    pub fn ping(
        &self,
        ip: IpAddr,
        options: PingOptions,
        mut progress: impl FnMut(PingSample),
    ) -> io::Result<PingStats> {
        target(ip)?;
        if options.count == 0 || options.timeout.is_zero() {
            return Err(input("请指定非零次数和单次等待时间"));
        }
        let mut totals = PingTotals::default();
        for seq in 1..=options.count {
            let next = self.deadline(options.interval)?;
            let until = self.deadline(options.timeout)?;
            let start = Instant::now();
            let echo = Echo::start(self, ip, seq, false)?;
            let mut sample = PingSample {
                seq,
                rtt: None,
                error: None,
            };
            while self.ready(Interest::read(&echo.socket), until)? {
                match echo.received() {
                    Ok(false) => continue,
                    Ok(true) => sample.rtt = Some(start.elapsed()),
                    Err(e) => sample.error = Some(e.kind()),
                }
                break;
            }
            drop(echo);
            totals.push(sample);
            progress(sample);
            self.remaining()?;
            if seq < options.count {
                while Instant::now() < next {
                    self.poll(&mut [], next)?;
                }
            }
        }
        Ok(totals.finish())
    }
    /// Trace the route to a host, hop by hop, with UDP. A port-unreachable reply counts as arrival only from the target.
    /// ```no_run
    /// use lutin_android_bridge::native::net_probe::{Probe, TraceOptions};
    /// let path = Probe::default().trace([127,0,0,1].into(), TraceOptions::default(),
    ///     |hop| println!("{}: {:?}", hop.ttl, hop.addr))?;
    /// # Ok::<(),std::io::Error>(())
    /// ```
    pub fn trace(
        &self,
        ip: IpAddr,
        options: TraceOptions,
        mut progress: impl FnMut(Hop),
    ) -> io::Result<TraceReport> {
        target(ip)?;
        if options.max_hops == 0
            || !(1..=8).contains(&options.attempts)
            || options.timeout.is_zero()
        {
            return Err(input("请指定非零跳数和等待时间，每跳尝试 1 至 8 次"));
        }
        let mut report = TraceReport::default();
        for ttl in 1..=options.max_hops {
            let mut pending = Vec::new();
            let mut row = Vec::new();
            for attempt in 1..=options.attempts {
                let port = 33434
                    + u16::from(ttl - 1) * u16::from(options.attempts)
                    + u16::from(attempt - 1);
                let socket = self.udp(SocketAddr::new(ip, port))?;
                sys::trace_options(&socket, ip.is_ipv4(), ttl)?;
                let start = Instant::now();
                socket.send(&[ttl, attempt])?;
                pending.push(Flight {
                    socket,
                    attempt,
                    start,
                });
            }
            let until = self.deadline(options.timeout)?;
            while !pending.is_empty() {
                let mut interests: Vec<_> =
                    pending.iter().map(|f| Interest::read(&f.socket)).collect();
                self.poll(&mut interests, until)?;
                for i in (0..pending.len()).rev() {
                    let f = &pending[i];
                    let mut hop = Hop {
                        ttl,
                        attempt: f.attempt,
                        addr: None,
                        rtt: None,
                        state: HopState::Timeout,
                    };
                    if interests[i].ready() {
                        if let Some((addr, kind, code)) = sys::offender(&f.socket, ip.is_ipv4())? {
                            hop.addr = Some(addr);
                            hop.state = match (ip.is_ipv4(), kind, code) {
                                (true, 11, 0) | (false, 3, 0) => HopState::TimeExceeded,
                                (true, 3, 3) | (false, 1, 4) if addr == ip => HopState::Reached,
                                _ => HopState::Unreachable { kind, code },
                            };
                        } else {
                            match f.socket.recv(&mut [0; 1]) {
                                Ok(_) => {
                                    hop.addr = Some(ip);
                                    hop.state = HopState::Reached;
                                }
                                Err(e) if retry(&e) => continue,
                                Err(e) => return Err(e),
                            }
                        }
                        hop.rtt = Some(f.start.elapsed());
                    } else if Instant::now() < until {
                        continue;
                    }
                    pending.swap_remove(i);
                    report.reached |= hop.state == HopState::Reached;
                    row.push(hop);
                    progress(hop);
                    self.remaining()?;
                }
            }
            row.sort_by_key(|h| h.attempt);
            let unreachable = row
                .iter()
                .all(|h| matches!(h.state, HopState::Unreachable { .. }));
            report.hops.push(row);
            if report.reached || unreachable {
                break;
            }
        }
        Ok(report)
    }
}
