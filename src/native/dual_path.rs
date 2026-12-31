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

    /// Replace a path on a new Network callback; pass None on loss.
    /// Replacing the active route switches to a healthy standby (a reply
    /// within the last 3 seconds) if there is one; otherwise sending moves
    /// straight onto the new socket of the same route instead of stopping.
    /// On loss only such a healthy standby is promoted; without one, sends
    /// fail with NotConnected until a path answers a probe round. When no
    /// route is active, a newly supplied path becomes the send target.
    pub fn replace(&mut self, route: UdpRoute, mut path: Option<UdpPath>) -> Option<UdpPath> {
        if let Some(p) = &mut path {
            p.quality = PathQuality::default();
            p.history = 0;
            p.last_reply = None;
        }
        self.wins = 0;
        let supplied = path.is_some();
        let old = std::mem::replace(&mut self.paths[route as usize], path);
        let now = Instant::now();
        if self.active == Some(route) {
            let other = route.other();
            let ready = self.path(other).is_some_and(|p| {
                p.quality.consecutive_misses == 0
                    && p.last_reply
                        .is_some_and(|t| now.duration_since(t) <= Duration::from_secs(3))
            });
            let next = if ready {
                Some(other)
            } else {
                supplied.then_some(route)
            };
            self.select(next, now);
        } else if self.active.is_none() && supplied {
            self.select(Some(route), now);
        }
        old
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
    /// A round waits at most `timeout` plus scheduling delay, sleeping in
    /// poll on both probe sockets rather than waking every millisecond.
    /// Per-path failures are recorded in `quality`. A route that stops
    /// answering stays selected while no healthier route answers (sending
    /// on a poor path beats not sending); check `quality` to judge it. None
    /// means no path is installed or the active one was lost.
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
            let mut wait = timeout;
            for (slot, start) in self.paths.iter_mut().zip(&mut pending) {
                let (Some(path), Some(sent)) = (slot, *start) else {
                    continue;
                };
                // Drain stale or foreign echoes immediately until the
                // matching reply, an error, an empty queue or the timeout.
                let sample = loop {
                    let mut bytes = [0; 17]; // oversized replies cannot match by prefix
                    let result = path.probe.recv(&mut bytes);
                    let elapsed = sent.elapsed();
                    if elapsed >= timeout {
                        break Some(Err(io::ErrorKind::TimedOut));
                    }
                    match result {
                        Ok(16) if bytes[..16] == nonce => break Some(Ok(elapsed)),
                        Ok(_) => continue,
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            wait = wait.min(timeout - elapsed);
                            break None;
                        }
                        Err(e) => break Some(Err(e.kind())),
                    }
                };
                if let Some(sample) = sample {
                    path.record(sample);
                    *start = None;
                }
            }
            if pending.iter().any(Option::is_some) {
                self.wait_for_echo(&pending, wait)?;
            }
        }
        self.choose(Instant::now());
        Ok(self.active)
    }

    /// Sleep until a pending probe socket is readable (or reports an error)
    /// or `wait` passes. Spurious or partial wakes are fine: the caller
    /// re-reads every pending socket and re-checks its deadline.
    fn wait_for_echo(&self, pending: &[Option<Instant>; 2], wait: Duration) -> io::Result<()> {
        #[cfg(any(target_os = "android", all(test, target_os = "linux")))]
        {
            use std::os::fd::AsFd;
            let mut inputs = [None, None];
            for ((input, slot), start) in inputs.iter_mut().zip(&self.paths).zip(pending) {
                if let (Some(path), Some(_)) = (slot, start) {
                    *input = Some(path.probe.as_fd());
                }
            }
            match super::fence_wait::read_many_once(&inputs, super::fence_wait::poll_millis(wait)) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(()),
                other => other.map(|_| ()),
            }
        }
        // Builds for other hosts keep a coarse sleep; Android never uses it.
        #[cfg(not(any(target_os = "android", all(test, target_os = "linux"))))]
        {
            let _ = pending;
            std::thread::sleep(wait.min(Duration::from_millis(1)));
            Ok(())
        }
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
                .map(|(route, _)| route)
                // No healthy candidate: keep sending on the current path
                // (it may only be the probe that is failing) rather than
                // cutting media off with NotConnected.
                .or(self.active.filter(|&route| self.path(route).is_some())),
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// One path whose probe peer is a socket the test controls. Returns the
    /// path, the data peer and the probe peer.
    fn path() -> (UdpPath, UdpSocket, UdpSocket) {
        let data = UdpSocket::bind("127.0.0.1:0").unwrap();
        let data_peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        data.connect(data_peer.local_addr().unwrap()).unwrap();
        let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
        let probe_peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        probe.connect(probe_peer.local_addr().unwrap()).unwrap();
        probe_peer.connect(probe.local_addr().unwrap()).unwrap();
        data_peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        probe_peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        (UdpPath::new(data, probe).unwrap(), data_peer, probe_peer)
    }

    fn echo(peer: &UdpSocket) {
        let mut nonce = [0; 16];
        assert_eq!(peer.recv(&mut nonce).unwrap(), 16);
        peer.send(&nonce).unwrap();
    }

    #[test]
    fn replacing_the_only_active_path_keeps_sending_on_the_new_socket() {
        let mut dual = DualPathUdp::default();
        let (first, _first_peer, _first_probe) = path();
        assert!(dual.replace(UdpRoute::Wifi, Some(first)).is_none());
        assert_eq!(dual.active(), Some(UdpRoute::Wifi));
        let (second, second_peer, _second_probe) = path();
        assert!(dual.replace(UdpRoute::Wifi, Some(second)).is_some());
        assert_eq!(dual.active(), Some(UdpRoute::Wifi));
        assert_eq!(dual.sender().send(b"media").unwrap(), 5);
        let mut bytes = [0; 8];
        assert_eq!(second_peer.recv(&mut bytes).unwrap(), 5);
        // Explicit loss with no healthy standby still stops sending.
        assert!(dual.replace(UdpRoute::Wifi, None).is_some());
        assert_eq!(dual.active(), None);
        assert_eq!(dual.sender().send(b"x").unwrap_err().kind(), io::ErrorKind::NotConnected);
    }

    #[test]
    fn missed_probe_rounds_do_not_drop_the_only_path() {
        let mut dual = DualPathUdp::default();
        let (only, data_peer, probe_peer) = path();
        dual.replace(UdpRoute::Cellular, Some(only));
        std::thread::scope(|scope| {
            scope.spawn(|| echo(&probe_peer));
            assert_eq!(dual.probe_round([7; 16], Duration::from_secs(2)).unwrap(), Some(UdpRoute::Cellular));
        });
        for round in 0..3 {
            // Nobody answers: two misses clear the score.
            assert_eq!(dual.probe_round([round; 16], Duration::from_millis(20)).unwrap(), Some(UdpRoute::Cellular));
        }
        assert!(dual.path(UdpRoute::Cellular).unwrap().quality().consecutive_misses >= 2);
        assert_eq!(dual.sender().send(b"still").unwrap(), 5);
        let mut bytes = [0; 8];
        assert_eq!(data_peer.recv(&mut bytes).unwrap(), 5);
    }

    #[test]
    fn probe_round_drains_stale_echoes_without_per_packet_sleeps() {
        let mut dual = DualPathUdp::default();
        let (only, _data_peer, probe_peer) = path();
        dual.replace(UdpRoute::Wifi, Some(only));
        let probe_addr = dual.path(UdpRoute::Wifi).unwrap().probe.local_addr().unwrap();
        // Stale echoes of earlier rounds already wait in the probe queue.
        // Stay well under the default receive buffer (256 of these 16-byte
        // datagrams on Linux 6.x): a full queue drops the round's own echo
        // and the round then waits its whole timeout.
        for _ in 0..200 {
            probe_peer.send_to(&[1; 16], probe_addr).unwrap();
        }
        let nonce = [9; 16];
        let started = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut bytes = [0; 16];
                // Skip nothing: the round's own nonce is what the peer reads.
                assert_eq!(probe_peer.recv(&mut bytes).unwrap(), 16);
                assert_eq!(bytes, nonce);
                probe_peer.send(&bytes).unwrap();
            });
            assert_eq!(dual.probe_round(nonce, Duration::from_secs(2)).unwrap(), Some(UdpRoute::Wifi));
        });
        // The old loop slept 1 ms per stale datagram (>= 200 ms here).
        assert!(started.elapsed() < Duration::from_millis(150), "{:?}", started.elapsed());
        let quality = dual.path(UdpRoute::Wifi).unwrap().quality();
        assert_eq!(quality.consecutive_misses, 0);
        assert!(quality.smoothed_rtt.is_some());
    }

    #[test]
    fn unanswered_round_ends_at_its_timeout() {
        let mut dual = DualPathUdp::default();
        let (only, _data_peer, _probe_peer) = path();
        dual.replace(UdpRoute::Wifi, Some(only));
        let started = Instant::now();
        dual.probe_round([3; 16], Duration::from_millis(60)).unwrap();
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(60) && elapsed < Duration::from_millis(500), "{elapsed:?}");
        assert_eq!(
            dual.path(UdpRoute::Wifi).unwrap().quality().last_error,
            Some(io::ErrorKind::TimedOut)
        );
    }
}
