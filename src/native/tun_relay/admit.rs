//! Bounded admission: expensive per-flow policy and VPN protection must never
//! run on the epoll thread. Only a nonblocking socket connect follows approval.
use super::{ask, sys, FlowInfo, Key, RelayHost, Route, StopSignal};
use std::{
    io,
    os::{fd::OwnedFd, unix::net::UnixDatagram},
    sync::{
        mpsc::{sync_channel, Receiver, SyncSender},
        Arc, Mutex, Weak,
    },
    thread,
    time::{Duration, Instant},
};

pub const WAKE: u64 = 3;
pub const MAX_PENDING: usize = 256;
const TIMEOUT: Duration = Duration::from_secs(2);
struct Request {
    info: FlowInfo,
    until: Instant,
    policy: Weak<ask::Link>,
}
pub enum Approval {
    Policy(Route),
    Socket(OwnedFd),
}
pub struct Decision {
    pub key: Key,
    pub id: u64,
    pub result: io::Result<Approval>,
    pub opening: bool,
}
pub struct Admissions {
    pub wake: UnixDatagram,
    pub poke: Arc<UnixDatagram>,
    pub capacity: usize,
    pub questions: Arc<ask::Pool>,
    tx: SyncSender<Request>,
    open: SyncSender<Request>,
    rx: Receiver<Decision>,
}
impl Admissions {
    pub fn new(host: Arc<dyn RelayHost>, stop: Arc<StopSignal>) -> io::Result<Self> {
        let (wake, poke) = UnixDatagram::pair()?;
        wake.set_nonblocking(true)?;
        poke.set_nonblocking(true)?;
        let poke = Arc::new(poke);
        let (tx, jobs) = sync_channel::<Request>(MAX_PENDING);
        let jobs = Arc::new(Mutex::new(jobs));
        let (reply, rx) = sync_channel(MAX_PENDING);
        let (open, sockets) = sync_channel::<Request>(MAX_PENDING);
        let sockets = Arc::new(Mutex::new(sockets));
        // Independent workers: hung policy callbacks cannot starve protection
        // when the caller requests fail-open admission on timeout.
        for i in 0..6 {
            let opening = i >= 4;
            let jobs = if opening { &sockets } else { &jobs };
            let (host, jobs, stop, poke, reply) = (
                host.clone(),
                jobs.clone(),
                stop.clone(),
                poke.clone(),
                reply.clone(),
            );
            thread::Builder::new()
                .name("tun-admission".into())
                .spawn(move || loop {
                    let request = jobs.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok(Request { info, until, policy }) = request else {
                        break;
                    };
                    if stop.stopped() {
                        break;
                    }
                    if Instant::now() >= until {
                        continue;
                    }
                    let key = Key {
                        local: info.local,
                        remote: info.remote,
                        protocol: info.protocol,
                    };
                    let result = if opening {
                        super::guarded("connect_to", || host.connect_to(info))
                            .and_then(|to| sys::open(&*host, to, key.protocol, until, &stop))
                            .map(Approval::Socket)
                    } else {
                        match ask::policy(&*host, info, policy) {
                            Ok(None) => continue,
                            Ok(Some(route)) => Ok(Approval::Policy(route)),
                            Err(e) => Err(e),
                        }
                    };
                    if reply
                        .send(Decision {
                            opening,
                            key,
                            id: info.id,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                    // EAGAIN means an earlier notification is already queued.
                    let _ = poke.send(&[1]);
                })?;
        }
        let capacity = capacity();
        Ok(Self {
            questions: ask::Pool::new(capacity, &stop, &poke),
            capacity,
            wake,
            poke,
            tx,
            rx,
            open,
        })
    }
    pub fn open(&self, p: &mut Pending, now: Instant) -> io::Result<()> {
        p.policy = None;
        p.until = now + TIMEOUT;
        self.open
            .try_send(Request {
                info: p.info,
                until: p.until,
                policy: Weak::new(),
            })
            .map_err(|_| io::Error::other("the socket protection queue is full"))
    }
    pub fn start(&self, info: FlowInfo, now: Instant, timeout: Duration) -> io::Result<Pending> {
        let until = now + timeout;
        let policy = ask::Registration::new(&self.questions, info.protocol, until);
        self.tx
            .try_send(Request {
                info,
                until,
                policy: policy.callback(),
            })
            .map_err(|_| io::Error::other("the connection decision queue is full"))?;
        Ok(Pending {
            info,
            gate: None,
            policy: Some(policy),
            until,
            packets: Vec::new(),
            bytes: 0,
        })
    }
    pub fn take(&self) -> Option<Decision> {
        self.rx.try_recv().ok()
    }
}
pub struct Pending {
    pub info: FlowInfo,
    pub gate: Option<Box<super::control::Gate>>,
    /// Present only until policy (including any user consent) is settled.
    pub policy: Option<ask::Registration>,
    pub until: Instant,
    pub packets: Vec<(Vec<u8>, Vec<u8>)>,
    bytes: usize,
}
impl Pending {
    pub fn save(&mut self, k: Key, body: &[u8], raw: &[u8]) -> bool {
        if k.protocol == 6 && !self.packets.is_empty() {
            return true;
        }
        if self.packets.len() >= 16 || self.bytes + body.len() > 65535 {
            return false;
        }
        self.bytes += body.len();
        self.packets
            .push((body.to_vec(), raw[..raw.len().min(1232)].to_vec()));
        true
    }
}
/// Snapshot before starting, leaving 64 slots for the UI, logging and Binder.
/// Kernel EMFILE on a concurrent allocation still fails only that new flow.
#[cfg(any(target_os = "android", target_env = "gnu"))]
pub fn capacity() -> usize {
    use super::super::{ProcessFdLimit, ProcessFdPressure};
    let Ok(p) = ProcessFdPressure::snapshot(65536) else {
        return 0;
    };
    match p.limits.soft {
        ProcessFdLimit::Unlimited => super::MAX_FLOWS,
        ProcessFdLimit::Finite(n) => n
            .saturating_sub(p.open_below_soft_limit.unwrap_or(p.open_descriptors) as u64 + 64)
            .min(super::MAX_FLOWS as u64) as usize,
    }
}
#[cfg(all(target_os = "linux", not(target_env = "gnu")))]
pub fn capacity() -> usize {
    let soft = std::fs::read_to_string("/proc/self/limits")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                l.strip_prefix("Max open files")?
                    .split_whitespace()
                    .next()?
                    .parse::<usize>()
                    .ok()
            })
        });
    let used = std::fs::read_dir("/proc/self/fd")
        .map(|r| r.count())
        .unwrap_or(0);
    soft.unwrap_or(usize::MAX)
        .saturating_sub(used + 64)
        .min(super::MAX_FLOWS)
}
