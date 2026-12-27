//! Two independent, connected UDP paths to an application-controlled peer.
//! Probe datagrams never share a receive queue with application data.
use std::sync::{Arc, RwLock};
use std::{
    io,
    net::UdpSocket,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UdpRoute {
    Wifi,
    Cellular,
}
impl UdpRoute {
    fn other(self) -> Self {
        match self {
            Self::Wifi => Self::Cellular,
            Self::Cellular => Self::Wifi,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PathQuality {
    pub smoothed_rtt: Option<Duration>,
    pub jitter: Duration,
    /// Missed echoes (including local I/O failures) in the last 16 rounds.
    pub missed: u32,
    pub rounds: u32,
    pub consecutive_misses: u32,
    pub last_error: Option<io::ErrorKind>,
}

/// Provide distinct connected sockets without aliases. The remote probe port
/// must echo exactly the supplied challenge; data uses its own protocol.
pub struct UdpPath {
    data: Arc<UdpSocket>,
    last_reply: Option<Instant>,
    probe: UdpSocket,
    quality: PathQuality,
    history: u16,
}
impl UdpPath {
    pub fn new(data: UdpSocket, probe: UdpSocket) -> io::Result<Self> {
        data.peer_addr()?;
        probe.peer_addr()?;
        if data.local_addr()? == probe.local_addr()? {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "use a separate probe port",
            ));
        }
        probe.set_nonblocking(true)?;
        Ok(Self {
            data: Arc::new(data),
            last_reply: None,
            probe,
            quality: PathQuality::default(),
            history: 0,
        })
    }

    pub fn socket(&self) -> &UdpSocket {
        &self.data
    }
    pub fn quality(&self) -> PathQuality {
        self.quality
    }

    fn record(&mut self, sample: Result<Duration, io::ErrorKind>) {
        self.history = (self.history << 1) | u16::from(sample.is_err());
        let q = &mut self.quality;
        q.rounds = (q.rounds + 1).min(16);
        q.missed = self.history.count_ones();
        q.last_error = sample.err();
        if let Ok(rtt) = sample {
            self.last_reply = Some(Instant::now());
            let old = q.smoothed_rtt.unwrap_or(rtt);
            q.jitter = (q.jitter * 3 + old.abs_diff(rtt)) / 4;
            q.smoothed_rtt = Some((old * 3 + rtt) / 4);
            q.consecutive_misses = 0;
        } else {
            q.consecutive_misses = q.consecutive_misses.saturating_add(1);
            if q.consecutive_misses >= 2 {
                q.smoothed_rtt = None;
                q.jitter = Duration::ZERO;
            }
        }
    }

    fn score(&self) -> Option<Duration> {
        let q = self.quality;
        Some(q.smoothed_rtt? + q.jitter + Duration::from_millis(400) * q.missed / q.rounds)
    }
}

/// A send handle for the media worker. No lock is held over I/O or while the
/// controller waits for echoes. A send already in progress can use the old path.
#[derive(Clone, Default)]
pub struct DualPathSender(Arc<RwLock<Option<Arc<UdpSocket>>>>);
impl DualPathSender {
    pub fn send(&self, packet: &[u8]) -> io::Result<usize> {
        let socket = self
            .0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or(io::ErrorKind::NotConnected)?;
        socket.send(packet)
    }
}

/// Keeps both paths warm; never rebinds a live socket. Call `probe_round` on
/// a worker, not a UI/media callback. Keep receiving on both data sockets
/// during handover. This does not migrate ICE, DTLS, NAT state or TCP.
#[derive(Default)]
pub struct DualPathUdp {
    paths: [Option<UdpPath>; 2],
    active: Option<UdpRoute>,
    sender: DualPathSender,
    wins: u8,
    switched: Option<Instant>,
}
impl DualPathUdp {
    pub fn sender(&self) -> DualPathSender {
        self.sender.clone()
    }

    fn select(&mut self, route: Option<UdpRoute>, now: Instant) {
        self.wins = 0;
        self.active = route;
        self.switched = Some(now);
        let socket = route.and_then(|r| self.path(r)).map(|p| p.data.clone());
        *self.sender.0.write().unwrap_or_else(|e| e.into_inner()) = socket;
    }

    /// Replace a path on a new Network callback; pass None on loss. On loss
    /// promote only a healthy standby with a reply within the last 3 seconds.
    pub fn replace(&mut self, route: UdpRoute, mut path: Option<UdpPath>) -> Option<UdpPath> {
        if let Some(p) = &mut path {
            p.quality = PathQuality::default();
            p.history = 0;
            p.last_reply = None;
        }
        self.wins = 0;
        if self.active == Some(route) {
            let now = Instant::now();
            let other = route.other();
            let ready = self.path(other).is_some_and(|p| {
                p.quality.consecutive_misses == 0
                    && p.last_reply
                        .is_some_and(|t| now.duration_since(t) <= Duration::from_secs(3))
            });
            self.select(ready.then_some(other), now);
        }
        std::mem::replace(&mut self.paths[route as usize], path)
    }
    pub fn path(&self, route: UdpRoute) -> Option<&UdpPath> {
        self.paths[route as usize].as_ref()
    }
    pub fn active(&self) -> Option<UdpRoute> {
        self.active
    }
    pub fn selected_socket(&self) -> Option<&UdpSocket> {
        self.path(self.active?).map(UdpPath::socket)
    }

    /// Send one fresh, unpredictable 16-byte application nonce per path before
    /// waiting. Do not reuse it across rounds. RTT includes worker scheduling;
    /// an echo is not peer authentication or a guarantee of media delivery.
    /// A round waits at most `timeout` plus scheduling delay. Per-path failures
    /// are recorded in `quality`; None means no usable path.
    pub fn probe_round(
        &mut self,
        nonce: [u8; 16],
        timeout: Duration,
    ) -> io::Result<Option<UdpRoute>> {
        if timeout.is_zero() || timeout > Duration::from_secs(5) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "probe timeout must be in (0, 5s]",
            ));
        }
        let mut pending = [None; 2];
        for (index, slot) in self.paths.iter_mut().enumerate() {
            let Some(path) = slot else { continue };
            let sent = Instant::now();
            match path.probe.send(&nonce) {
                Ok(16) => pending[index] = Some(sent),
                Ok(_) => path.record(Err(io::ErrorKind::WriteZero)),
                Err(e) => path.record(Err(e.kind())),
            }
        }
        while pending.iter().any(Option::is_some) {
            let mut wait = Duration::from_millis(1);
            for (slot, start) in self.paths.iter_mut().zip(&mut pending) {
                let (Some(path), Some(sent)) = (slot, *start) else {
                    continue;
                };
                let mut bytes = [0; 17]; // oversized replies cannot match by prefix
                let result = path.probe.recv(&mut bytes);
                let elapsed = sent.elapsed();
                let sample = if elapsed >= timeout {
                    Err(io::ErrorKind::TimedOut)
                } else {
                    match result {
                        Ok(16) if bytes[..16] == nonce => Ok(elapsed),
                        Err(e) if e.kind() != io::ErrorKind::WouldBlock => Err(e.kind()),
                        _ => {
                            wait = wait.min(timeout - elapsed);
                            continue;
                        }
                    }
                };
                path.record(sample);
                *start = None;
            }
            if pending.iter().any(Option::is_some) {
                std::thread::sleep(wait);
            }
        }
        self.choose(Instant::now());
        Ok(self.active)
    }

    fn choose(&mut self, now: Instant) {
        let score = |route| self.path(route)?.score();
        let next = match self.active {
            Some(current) if score(current).is_some() => {
                let other = current.other();
                let better = self
                    .path(other)
                    .is_some_and(|p| p.quality.consecutive_misses == 0)
                    && score(other)
                        .is_some_and(|s| s + Duration::from_millis(12) < score(current).unwrap());
                self.wins = if better {
                    self.wins.saturating_add(1)
                } else {
                    0
                };
                if self.wins < 3
                    || self
                        .switched
                        .is_some_and(|t| now.duration_since(t) < Duration::from_secs(3))
                {
                    return;
                }
                Some(other)
            }
            _ => [UdpRoute::Wifi, UdpRoute::Cellular]
                .into_iter()
                .filter_map(|r| {
                    let path = self.path(r)?;
                    (path.quality.consecutive_misses == 0).then_some((r, path.score()?))
                })
                .min_by_key(|(_, score)| *score)
                .map(|(route, _)| route),
        };
        self.wins = 0;
        if self.active != next {
            self.select(next, now);
        }
    }
}

impl Drop for DualPathUdp {
    fn drop(&mut self) {
        *self.sender.0.write().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
