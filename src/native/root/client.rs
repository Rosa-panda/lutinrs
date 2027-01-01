//! The app side: one helper process, one reader thread, one thread per
//! subscription so that a slow callback cannot hold up anything else.
use super::{
    helper::read_some, packet::seal_packet, wire::*, FirewallRule, Frame, Layer, PacketVerdict,
    QueueOptions, QueuedPacket, RootError, MAX_REPLACEMENT,
};
use std::{
    collections::HashMap,
    ffi::{c_char, c_int, c_void, CStr},
    io::{self, Read, Write},
    os::fd::AsRawFd,
    path::Path,
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering},
        mpsc::{channel, sync_channel, Sender, SyncSender},
        Arc, Mutex, MutexGuard, Weak,
    },
    thread,
    time::{Duration, Instant},
};

const HELPER: &str = "libroot_helper.so";
#[repr(C)]
struct DlInfo {
    file: *const c_char,
    base: *mut c_void,
    symbol: *const c_char,
    address: *mut c_void,
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dladdr(address: *const c_void, info: *mut DlInfo) -> c_int;
    fn getuid() -> u32;
}
/// What `su` wrote to stderr before closing stdout, at most 4 KiB. Bounded in
/// time too: a su daemon or a grandchild may keep stderr open after stdout
/// closed, and a blocking read would then never return.
fn refusal(errors: Option<ChildStderr>) -> String {
    let Some(errors) = errors else {
        return String::new();
    };
    let until = Instant::now() + Duration::from_secs(1);
    let mut text = Vec::new();
    let mut chunk = [0u8; 1024];
    while text.len() < 4096 {
        let left = until.saturating_duration_since(Instant::now()).as_millis() as i32;
        if left <= 0 {
            break;
        }
        match read_some(errors.as_raw_fd(), &mut chunk, left) {
            Ok(None) => continue,
            Ok(Some(n)) if n > 0 => text.extend_from_slice(&chunk[..n]),
            _ => break,
        }
    }
    text.truncate(4096);
    String::from_utf8_lossy(&text).trim().to_owned()
}
/// The helper lies next to the library this code was loaded from.
fn helper() -> Result<String, RootError> {
    let missing = |s: &str| {
        RootError::MissingHelper(format!(
            "{s}; add \"root_helper\" to helpers in Cargo.toml"
        ))
    };
    let mut info = DlInfo {
        file: std::ptr::null(),
        base: std::ptr::null_mut(),
        symbol: std::ptr::null(),
        address: std::ptr::null_mut(),
    };
    // SAFETY: the function belongs to this loaded object; dladdr fills info.
    if unsafe { dladdr(helper as *const () as *const c_void, &mut info) } == 0
        || info.file.is_null()
    {
        return Err(missing("the app's native library directory was not found"));
    }
    // SAFETY: a NUL-terminated loader string that lives as long as this object.
    let library = unsafe { CStr::from_ptr(info.file) }
        .to_string_lossy()
        .into_owned();
    let path = Path::new(&library).with_file_name(HELPER);
    let name = path.to_string_lossy().into_owned();
    // `su -c` goes through a shell: accept only a canonical path made of
    // characters no shell interprets.
    if !path.is_absolute()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/.-_~=+".contains(&b))
        || !path.is_file()
        || path.canonicalize()? != path
    {
        return Err(missing(&format!("{name} is missing")));
    }
    Ok(name)
}
type Answer = Sender<Result<(), RootError>>;
type Captured = (Layer, bool, u32, u32, i64, Vec<u8>);
type QueueRoute = (
    u32,
    Duration,
    SyncSender<(QueuedPacket, u32, Instant)>,
    Arc<AtomicUsize>,
);
type CaptureRoute = (SyncSender<Captured>, Arc<AtomicU64>, Arc<AtomicUsize>);
#[derive(Default)]
struct Routes {
    answers: HashMap<u32, Answer>,
    capture: Option<CaptureRoute>,
    queue: Option<QueueRoute>,
    closed: bool,
}
struct Channel {
    input: Mutex<Option<ChildStdin>>,
    child: Mutex<Option<Child>>,
    routes: Mutex<Routes>,
    sequence: AtomicU32,
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
impl Channel {
    fn write(&self, message: &[u8]) -> Result<(), RootError> {
        lock(&self.input)
            .as_mut()
            .ok_or(RootError::Closed)?
            .write_all(message)
            .map_err(|_| RootError::Closed)
    }
    fn request(&self, tag: u8, body: impl FnOnce(Writer) -> Writer) -> Result<(), RootError> {
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        let message = body(Writer::new(tag).u32(sequence)).done();
        if message.len() > MAX {
            return Err(
                io::Error::new(io::ErrorKind::InvalidInput, "one submission is larger than 1 MiB").into(),
            );
        }
        let (tx, rx) = channel();
        {
            let mut routes = lock(&self.routes);
            if routes.closed {
                return Err(RootError::Closed);
            }
            routes.answers.insert(sequence, tx);
        }
        self.write(&message)?;
        rx.recv().unwrap_or(Err(RootError::Closed))
    }
    /// Closing stdin is the request to clean up and exit.
    fn close(&self) {
        drop(lock(&self.input).take());
        if let Some(child) = lock(&self.child).take() {
            Self::reap(child);
        }
    }
    fn reap(mut child: Child) {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}
impl Drop for Channel {
    fn drop(&mut self) {
        drop(lock(&self.input).take());
        if let Some(child) = lock(&self.child).take() {
            let _ = thread::Builder::new()
                .name("root-close".into())
                .spawn(move || Self::reap(child));
        }
    }
}
fn receive(mut out: ChildStdout, channel: Weak<Channel>) {
    let mut run = || -> io::Result<()> {
        let mut chunk = vec![0; 256 * 1024];
        let mut inbox = Inbox::default();
        loop {
            let n = out.read(&mut chunk)?;
            if n == 0 {
                return Ok(());
            }
            inbox.extend(&chunk[..n]);
            while let Some(message) = inbox.take()? {
                let Some(channel) = channel.upgrade() else {
                    return Ok(());
                };
                dispatch(&channel, message)?;
            }
        }
    };
    let _ = run();
    if let Some(channel) = channel.upgrade() {
        let mut routes = lock(&channel.routes);
        // Dropping the senders ends every waiting request and subscription.
        *routes = Routes {
            closed: true,
            ..Default::default()
        };
    }
}
fn dispatch(channel: &Channel, message: &[u8]) -> io::Result<()> {
    let mut r = Reader(message);
    match r.u8()? {
        REPLY => {
            let (sequence, kind, code, text) = (r.u32()?, r.u8()?, r.u32()?, r.text()?.to_owned());
            let result = match kind {
                0 => Ok(()),
                1 => Err(RootError::Unsupported(text)),
                2 => Err(io::Error::new(io::ErrorKind::InvalidInput, text).into()),
                _ if code != 0 => Err(io::Error::from_raw_os_error(code as i32).into()),
                _ => Err(io::Error::other(text).into()),
            };
            if let Some(tx) = lock(&channel.routes).answers.remove(&sequence) {
                let _ = tx.send(result);
            }
        }
        FRAME => {
            let layer = match r.u8()? {
                1 => Layer::Ethernet,
                2 => Layer::Ip,
                3 => Layer::Radiotap,
                _ => return Err(io::ErrorKind::InvalidData.into()),
            };
            let outbound = r.u8()? != 0;
            let (interface, original, time, lost) = (r.u32()?, r.u32()?, r.u64()?, r.u32()?);
            let data = r.bytes()?.to_vec();
            if let Some((tx, dropped, queued)) = &lock(&channel.routes).capture {
                // The high half counts losses here, the low half the helper's.
                let here = dropped.load(Ordering::Relaxed) >> 32;
                let n = data.len();
                let frame = (layer, outbound, interface, original, time as i64, data);
                let here = here + u64::from(!offer(tx, queued, n, frame));
                dropped.store(here << 32 | u64::from(lost), Ordering::Relaxed);
            }
        }
        QUEUED => {
            let (generation, id) = (r.u32()?, r.u32()?);
            let direction = direction(r.u8()?)?;
            let known = r.u8()? != 0;
            let uid = r.u32()?;
            let packet = QueuedPacket {
                direction,
                uid: known.then_some(uid),
                interface: r.u32()?,
                bytes: r.bytes()?.to_vec(),
            };
            if let Some((g, timeout, tx, queued)) = &lock(&channel.routes).queue {
                if *g == generation {
                    // If this is full, the helper's timeout settles the packet.
                    let n = packet.bytes.len();
                    let _ = offer(tx, queued, n, (packet, id, Instant::now() + *timeout));
                }
            }
        }
        _ => (),
    }
    Ok(())
}

/// Root abilities of this device through the packaged helper.
///
/// An open channel to the helper. Share it with `Arc`. Dropping it, together
/// with what it returned, removes all rules in the background; `close` waits.
pub struct Root(Arc<Channel>);
impl Root {
    /// Ask `su` for root and start the helper. Blocks until the user answers,
    /// for at most a minute: call it on a worker thread, after the user chose
    /// a root feature. `cancel` is polled ten times a second.
    ///
    /// Every call starts its own helper with its own iptables chains, so two
    /// channels of one app (two calls, or two processes of the app) never
    /// remove each other's rules; the rules of all open channels apply. Use
    /// [`Self::shared`] to ask `su` only once per process.
    pub fn open(cancel: impl Fn() -> bool) -> Result<Self, RootError> {
        let path = helper()?;
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { getuid() };
        if uid == 0 {
            return Self::start(Command::new(&path).arg("0"), &cancel);
        }
        match Self::start(
            Command::new("su")
                .arg("-c")
                .arg(format!("exec {path} {uid}")),
            &cancel,
        ) {
            // AOSP's own su, on emulators and userdebug builds, has no -c.
            Err(RootError::Denied(s)) if s.contains("invalid uid/gid") => Self::start(
                Command::new("su").arg("0").arg(&path).arg(uid.to_string()),
                &cancel,
            ),
            other => other,
        }
    }
    /// The channel every root feature of this app shares, opened like [`Self::open`]
    /// when nobody holds it. Features that start at the same time ask `su` once.
    /// Keep the `Arc` while the feature runs: dropping the last one stops the
    /// helper, which undoes its rules. A lost channel is replaced on the next call.
    pub fn shared(cancel: impl Fn() -> bool) -> Result<Arc<Self>, RootError> {
        static SHARED: Mutex<Weak<Root>> = Mutex::new(Weak::new());
        // Held while the user answers, so that a second caller waits for the same prompt.
        let mut slot = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(root) = slot.upgrade().filter(|r| r.is_open()) {
            return Ok(root);
        }
        let root = Arc::new(Self::open(cancel)?);
        *slot = Arc::downgrade(&root);
        Ok(root)
    }
    fn start(command: &mut Command, cancel: &impl Fn() -> bool) -> Result<Self, RootError> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| match e.kind() {
                io::ErrorKind::NotFound => RootError::NotRooted,
                io::ErrorKind::PermissionDenied => RootError::Denied(e.to_string()),
                _ => e.into(),
            })?;
        let (input, output, errors) = match Self::handshake(&mut child, cancel) {
            Ok(pipes) => pipes,
            Err(e) => {
                // Every way out of the handshake ends here: the pipes are
                // already closed, so kill and reap instead of leaving a zombie.
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };
        // Keep draining: a full stderr pipe would block the helper.
        if let Some(mut e) = errors {
            thread::spawn(move || io::copy(&mut e, &mut io::sink()));
        }
        let channel = Arc::new(Channel {
            input: Mutex::new(Some(input)),
            child: Mutex::new(Some(child)),
            routes: Mutex::default(),
            sequence: AtomicU32::new(1),
        });
        let weak = Arc::downgrade(&channel);
        if let Err(e) = thread::Builder::new()
            .name("root-channel".into())
            .spawn(move || receive(output, weak))
        {
            channel.close(); // closes stdin and reaps the helper
            return Err(e.into());
        }
        Ok(Self(channel))
    }
    /// Wait for the helper's greeting. On error the pipes are dropped and the
    /// caller kills and reaps the child.
    fn handshake(
        child: &mut Child,
        cancel: &impl Fn() -> bool,
    ) -> Result<(ChildStdin, ChildStdout, Option<ChildStderr>), RootError> {
        let (input, output, errors) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(input), Some(output)) = (input, output) else {
            return Err(io::Error::other("could not open the helper pipes").into());
        };
        let mut hello = [0; HELLO.len()];
        let mut have = 0;
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            if cancel() {
                return Err(RootError::Canceled);
            }
            if Instant::now() > until {
                return Err(RootError::Denied("no answer within one minute".into()));
            }
            match read_some(output.as_raw_fd(), &mut hello[have..], 100)? {
                None => continue,
                Some(0) => {
                    let text = refusal(errors);
                    return Err(RootError::Denied(if text.is_empty() {
                        "the request was refused".into()
                    } else {
                        text
                    }));
                }
                Some(n) => have += n,
            }
            if have == hello.len() {
                if &hello == HELLO {
                    return Ok((input, output, errors));
                }
                return Err(RootError::Denied("su returned unrecognized output".into()));
            }
        }
    }
    /// False once the helper is gone; open a new channel then.
    pub fn is_open(&self) -> bool {
        !lock(&self.0.routes).closed
    }
    /// Observe every interface in both directions until the result is dropped.
    /// `on_frame` runs on its own thread. A second call replaces the first.
    pub fn capture(
        &self,
        mut on_frame: impl FnMut(Frame<'_>) + Send + 'static,
    ) -> Result<Capture, RootError> {
        let (tx, rx) = sync_channel::<Captured>(8192);
        let dropped = Arc::new(AtomicU64::new(0));
        let queued = Arc::new(AtomicUsize::new(0));
        let taken = queued.clone();
        thread::Builder::new()
            .name("root-capture".into())
            .spawn(move || {
                for (layer, outbound, interface, original, time_ns, data) in rx {
                    taken.fetch_sub(data.len(), Ordering::AcqRel);
                    on_frame(Frame {
                        layer,
                        outbound,
                        interface,
                        original,
                        time_ns,
                        data: &data,
                    });
                }
            })?;
        lock(&self.0.routes).capture = Some((tx, dropped.clone(), queued));
        if let Err(e) = self.0.request(CAPTURE, |w| w) {
            lock(&self.0.routes).capture = None;
            return Err(e);
        }
        Ok(Capture {
            channel: self.0.clone(),
            dropped,
        })
    }
    /// Send one IPv4 or IPv6 packet, header included, through normal routing.
    /// The source address is yours to choose. The kernel always fills in the
    /// IPv4 length and header checksum (and a zero source or identification);
    /// everything after the IP header goes out unchanged. Use `seal_packet` for
    /// valid checksums. Packets above the MTU are refused, not fragmented.
    pub fn send_ip(&self, packet: &[u8]) -> Result<(), RootError> {
        self.0.request(SEND_IP, |w| w.bytes(packet))
    }
    /// Put exactly these bytes on an interface: an Ethernet frame without FCS,
    /// or a bare IP packet where the interface has no link header.
    pub fn send_frame(&self, interface: &str, frame: &[u8]) -> Result<(), RootError> {
        self.0
            .request(SEND_FRAME, |w| w.bytes(interface.as_bytes()).bytes(frame))
    }
    /// Replace all firewall rules of this app; an empty list removes them. The
    /// first matching rule decides. On error the previous rules stay.
    /// They last until `close`, or until the app or the helper dies.
    pub fn firewall(&self, rules: &[FirewallRule]) -> Result<(), RootError> {
        for r in rules {
            r.matching.check()?;
        }
        self.0.request(FIREWALL, |w| {
            rules.iter().fold(w.u32(rules.len() as u32), Writer::rule)
        })
    }
    /// Hold matching packets until `on_packet` or its `PacketReply` decides.
    /// `on_packet` runs on its own thread; a reply may be moved elsewhere.
    /// Packets sent with `send_ip` are not held. One interception at a time,
    /// until the result is dropped.
    pub fn intercept(
        &self,
        options: QueueOptions,
        mut on_packet: impl FnMut(QueuedPacket, PacketReply) + Send + 'static,
    ) -> Result<Interception, RootError> {
        let bad = |m| Err(io::Error::new(io::ErrorKind::InvalidInput, m).into());
        if options.matches.is_empty() {
            return bad("give at least one match condition");
        }
        if !(Duration::from_millis(1)..=Duration::from_secs(60)).contains(&options.timeout) {
            return bad("reply timeout must be 1 ms..=60 s");
        }
        for m in &options.matches {
            m.check()?;
        }
        let generation = self.0.sequence.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = sync_channel::<(QueuedPacket, u32, Instant)>(4096);
        let queued = Arc::new(AtomicUsize::new(0));
        let taken = queued.clone();
        {
            let mut routes = lock(&self.0.routes);
            if routes.queue.is_some() {
                return bad("a packet interception is already running; stop it first");
            }
            routes.queue = Some((generation, options.timeout, tx, queued));
        }
        let (weak, accept) = (Arc::downgrade(&self.0), options.accept_on_timeout);
        let started = thread::Builder::new()
            .name("root-packets".into())
            .spawn(move || {
                for (packet, id, until) in rx {
                    taken.fetch_sub(packet.bytes.len(), Ordering::AcqRel);
                    let reply = PacketReply {
                        channel: weak.clone(),
                        generation,
                        id,
                        until,
                        accept,
                        open: Mutex::new(true),
                    };
                    on_packet(packet, reply);
                }
            });
        let result = started.map_err(RootError::from).and_then(|_| {
            self.0.request(QUEUE, |w| {
                let w = w
                    .u32(generation)
                    .u64(options.timeout.as_millis() as u64)
                    .u8(accept.into());
                options
                    .matches
                    .iter()
                    .fold(w.u32(options.matches.len() as u32), Writer::matching)
            })
        });
        if let Err(e) = result {
            lock(&self.0.routes).queue = None;
            return Err(e);
        }
        Ok(Interception {
            channel: self.0.clone(),
        })
    }
    /// Stop everything and wait until the helper removed its rules.
    pub fn close(self) {
        self.0.close();
    }
}
/// Keeps `Root::capture` running.
pub struct Capture {
    channel: Arc<Channel>,
    dropped: Arc<AtomicU64>,
}
impl Capture {
    /// Frames that existed but were not delivered, in the kernel or on the way.
    /// Each queue on the way holds at most 32 MiB; a callback slower than the
    /// traffic loses frames here instead of growing memory.
    pub fn dropped(&self) -> u64 {
        let n = self.dropped.load(Ordering::Relaxed);
        (n >> 32) + (n & 0xffff_ffff)
    }
    /// False once the helper is gone.
    pub fn is_running(&self) -> bool {
        lock(&self.channel.routes)
            .capture
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(&c.1, &self.dropped))
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        if self.is_running() {
            lock(&self.channel.routes).capture = None;
            let _ = self.channel.request(CAPTURE_STOP, |w| w);
        }
    }
}
/// Keeps `Root::intercept` running.
pub struct Interception {
    channel: Arc<Channel>,
}
impl Drop for Interception {
    fn drop(&mut self) {
        // Rules first, so that nothing is queued without a reader.
        let _ = self.channel.request(QUEUE_STOP, |w| w);
        lock(&self.channel.routes).queue = None;
    }
}
/// The decision about one held packet. May be moved to another thread; dropping
/// it unanswered applies `QueueOptions::accept_on_timeout`.
pub struct PacketReply {
    channel: Weak<Channel>,
    generation: u32,
    id: u32,
    until: Instant,
    accept: bool,
    open: Mutex<bool>,
}
impl PacketReply {
    pub fn deadline(&self) -> Instant {
        self.until
    }
    /// Decide once. An invalid replacement leaves the reply usable.
    pub fn respond(&self, verdict: PacketVerdict) -> Result<(), RootError> {
        let (kind, bytes) = match verdict {
            PacketVerdict::Accept => (0, vec![]),
            PacketVerdict::Drop => (1, vec![]),
            PacketVerdict::Replace(mut b) => {
                seal_packet(&mut b)?;
                (2, b)
            }
            PacketVerdict::ReplaceRaw(b) => (2, b),
        };
        if kind == 2 && !(1..=MAX_REPLACEMENT).contains(&bytes.len()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a replacement packet must be 1..=65531 bytes (the kernel's netlink attribute limit)",
            )
            .into());
        }
        let mut open = lock(&self.open);
        if !*open {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "this packet was already answered").into());
        }
        if Instant::now() >= self.until {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the reply came too late").into());
        }
        *open = false;
        let message = Writer::new(VERDICT)
            .u32(self.generation)
            .u32(self.id)
            .u8(kind)
            .bytes(&bytes)
            .done();
        self.channel
            .upgrade()
            .ok_or(RootError::Closed)?
            .write(&message)
    }
}
impl Drop for PacketReply {
    fn drop(&mut self) {
        let _ = self.respond(if self.accept {
            PacketVerdict::Accept
        } else {
            PacketVerdict::Drop
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(script: &str) -> (Result<Root, RootError>, Duration) {
        let begun = Instant::now();
        let result = Root::start(Command::new("sh").arg("-c").arg(script), &|| false);
        (result, begun.elapsed())
    }

    #[test]
    fn offer_respects_the_byte_budget_and_the_count() {
        let (tx, rx) = sync_channel::<Vec<u8>>(3);
        let queued = AtomicUsize::new(0);
        let big = QUEUE_BYTES / 2;
        assert!(offer(&tx, &queued, big, vec![]));
        assert!(offer(&tx, &queued, big, vec![]));
        // Over the byte budget although the channel has room.
        assert!(!offer(&tx, &queued, 1, vec![]));
        assert_eq!(queued.load(Ordering::Acquire), QUEUE_BYTES);
        // The consumer gives the bytes back.
        rx.recv().unwrap();
        queued.fetch_sub(big, Ordering::AcqRel);
        assert!(offer(&tx, &queued, 1, vec![]));
        assert!(offer(&tx, &queued, 1, vec![]));
        // Over the entry count although bytes remain.
        assert!(!offer(&tx, &queued, 1, vec![]));
        assert_eq!(queued.load(Ordering::Acquire), big + 2);
    }

    #[test]
    fn refusal_is_read_even_if_stderr_stays_open() {
        // stdout closes when sh exits; a background process keeps stderr open.
        let (result, took) = start("echo denied >&2; sleep 4 >/dev/null </dev/null & exit 1");
        match result {
            Err(RootError::Denied(text)) => assert_eq!(text, "denied"),
            Err(e) => panic!("unexpected error {e}"),
            Ok(_) => panic!("unexpected success"),
        }
        assert!(took < Duration::from_secs(3), "took {took:?}");
    }

    #[test]
    fn unrecognised_greeting_kills_the_child() {
        let (result, took) = start("printf XXXXXXXX; exec sleep 5");
        assert!(matches!(result, Err(RootError::Denied(_))));
        assert!(took < Duration::from_secs(3), "took {took:?}");
    }

    #[test]
    fn cancel_kills_the_child() {
        let begun = Instant::now();
        let result = Root::start(Command::new("sleep").arg("5"), &|| {
            begun.elapsed() > Duration::from_millis(200)
        });
        assert!(matches!(result, Err(RootError::Canceled)));
        assert!(begun.elapsed() < Duration::from_secs(3));
    }
}
