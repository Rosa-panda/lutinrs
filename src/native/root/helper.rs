//! The root side. A supervisor starts the real worker, so that whichever of
//! the two dies first, the other removes the firewall rules.
use super::{
    queue::Queue, wire::*, Direction, FirewallAction, FirewallRule, IpProtocol, Layer, PacketMatch,
};
use std::{
    ffi::{c_void, CString},
    fmt::Write as _,
    io::{self, Write},
    net::IpAddr,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender},
        Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

// Bionic poll.h uses unsigned int; GNU Linux uses unsigned long.
#[cfg(target_os = "android")]
type Nfds = u32;
#[cfg(target_os = "linux")]
type Nfds = core::ffi::c_ulong;
#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}
/// `struct sockaddr_ll`.
#[repr(C)]
#[derive(Default)]
struct LinkAddress {
    family: u16,
    protocol: u16,
    index: i32,
    hardware: u16,
    kind: u8,
    length: u8,
    addr: [u8; 8],
}
unsafe extern "C" {
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn poll(fds: *mut PollFd, count: Nfds, ms: i32) -> i32;
    fn read(fd: i32, data: *mut c_void, size: usize) -> isize;
    fn recvfrom(
        fd: i32,
        data: *mut c_void,
        size: usize,
        flags: i32,
        address: *mut LinkAddress,
        len: *mut u32,
    ) -> isize;
    fn sendto(
        fd: i32,
        data: *const c_void,
        size: usize,
        flags: i32,
        address: *const c_void,
        len: u32,
    ) -> isize;
    fn setsockopt(fd: i32, level: i32, name: i32, value: *const c_void, size: u32) -> i32;
    fn getsockopt(fd: i32, level: i32, name: i32, value: *mut c_void, size: *mut u32) -> i32;
    fn if_nametoindex(name: *const std::ffi::c_char) -> u32;
    fn getppid() -> i32;
    fn getpid() -> i32;
    fn signal(number: i32, handler: usize) -> usize;
}
pub fn check(rc: i32) -> io::Result<i32> {
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(rc)
    }
}
/// True when readable, closed or failed; false on timeout.
pub fn wait(fd: i32, ms: i32) -> io::Result<bool> {
    let mut p = PollFd {
        fd,
        events: 1,
        revents: 0,
    };
    // SAFETY: one writable pollfd.
    match check(unsafe { poll(&mut p, 1, ms) }) {
        Ok(n) => Ok(n > 0),
        Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(false),
        Err(e) => Err(e),
    }
}
/// None on timeout, Some(0) at end of file.
pub fn read_some(fd: i32, buffer: &mut [u8], ms: i32) -> io::Result<Option<usize>> {
    if !wait(fd, ms)? {
        return Ok(None);
    }
    // SAFETY: buffer is writable for its full length.
    let n = unsafe { read(fd, buffer.as_mut_ptr().cast(), buffer.len()) };
    if n >= 0 {
        return Ok(Some(n as usize));
    }
    let e = io::Error::last_os_error();
    if e.kind() == io::ErrorKind::Interrupted {
        Ok(None)
    } else {
        Err(e)
    }
}

/// Our own packets carry this so that they are not intercepted again. Android
/// uses the low 21 bits of the mark to pick a network; this one is free.
const MARK: u32 = 1 << 30;
const TOOLS: [&str; 2] = ["iptables", "ip6tables"];

/// Entry point of the packaged helper binary (see the `root` module). It does
/// nothing by itself: without an app on the other end of stdin it exits.
pub fn helper_main() -> io::Result<()> {
    // SAFETY: SIGHUP is ignored; the closed pipe is what ends the helper. Some su
    // daemons ignore SIGCHLD and pass that on, which would hide the results of the
    // tools run below, so go back to the default.
    unsafe {
        signal(1, 1);
        signal(17, 0);
    }
    let mut args = std::env::args().skip(1);
    let owner: u32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(0);
    if args.next().as_deref() == Some("worker") {
        // The supervisor's pid names this instance's chains.
        // SAFETY: getppid has no preconditions.
        let instance = (args.next().and_then(|a| a.parse().ok()))
            .unwrap_or_else(|| unsafe { getppid() } as u32);
        let rules = Rules { owner, instance };
        let result = worker(&rules);
        rules.clear();
        return result;
    }
    // SAFETY: getpid has no preconditions.
    let instance = unsafe { getpid() } as u32;
    let rules = Rules { owner, instance };
    // Chains of this app whose helper died with its supervisor (double kill).
    // Live helpers of the same app, from another process of it or a second
    // `Root::open`, keep theirs: every instance has its own chains.
    Rules::sweep(owner);
    let status = Command::new(std::env::current_exe()?)
        .arg(owner.to_string())
        .arg("worker")
        .arg(instance.to_string())
        .process_group(0)
        .status()?;
    if !status.success() {
        rules.clear();
    }
    Ok(())
}

/// One helper instance's chains: `lutinrs{owner}_{instance}_{tag}{side}`,
/// where `instance` is the supervisor's pid. At most 7 + 10 + 1 + 7 + 1 + 2
/// = 28 characters, the iptables limit (pids stay below 2^22).
struct Rules {
    owner: u32,
    instance: u32,
}
#[derive(Clone, Copy)]
struct Table {
    name: &'static str,
    tag: &'static str,
}
const FILTER: Table = Table {
    name: "filter",
    tag: "f",
};
const MANGLE: Table = Table {
    name: "mangle",
    tag: "q",
};
impl Rules {
    fn chain(&self, table: Table, direction: Direction) -> (&'static str, String) {
        let (parent, side) = match direction {
            Direction::Outbound => ("OUTPUT", 'o'),
            Direction::Inbound => ("INPUT", 'i'),
        };
        (
            parent,
            format!(
                "lutinrs{}_{}_{}{side}",
                self.owner, self.instance, table.tag
            ),
        )
    }
    fn run(tool: &str, args: &[&str]) -> bool {
        Command::new(tool)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    fn unhook(tool: &str, table: Table, parent: &str, chain: &str) {
        let base = ["-w", "-t", table.name];
        while Self::run(tool, &[&base[..], &["-D", parent, "-j", chain]].concat()) {}
        if Self::run(tool, &[&base[..], &["-F", chain]].concat()) {
            Self::run(tool, &[&base[..], &["-X", chain]].concat());
        }
    }
    fn remove(&self, table: Table) {
        for tool in TOOLS {
            for direction in [Direction::Outbound, Direction::Inbound] {
                let (parent, chain) = self.chain(table, direction);
                Self::unhook(tool, table, parent, &chain);
            }
        }
    }
    /// Remove the chains of `owner` whose helper is gone.
    fn sweep(owner: u32) {
        for tool in TOOLS {
            for table in [FILTER, MANGLE] {
                let Ok(listing) = Command::new(tool)
                    .args(["-w", "-t", table.name, "-S"])
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output()
                else {
                    continue;
                };
                let listing = String::from_utf8_lossy(&listing.stdout);
                for chain in listing.lines().filter_map(|l| l.strip_prefix("-N ")) {
                    let chain = chain.trim();
                    if let Some((parent, instance)) = ours(owner, table, chain) {
                        if instance.is_none_or(|pid| !supervising(pid, owner)) {
                            Self::unhook(tool, table, parent, chain);
                        }
                    }
                }
            }
        }
    }
    fn clear(&self) {
        self.remove(FILTER);
        self.remove(MANGLE);
    }
    /// Replace the whole content of our chains. `iptables-restore` commits a
    /// table atomically, per address family.
    fn install(&self, table: Table, rules: &[(PacketMatch, String)]) -> io::Result<()> {
        if rules.is_empty() {
            self.remove(table);
            return Ok(());
        }
        for (v6, tool) in TOOLS.into_iter().enumerate() {
            let v6 = v6 == 1;
            let mut text = format!("*{}\n", table.name);
            for d in [Direction::Outbound, Direction::Inbound] {
                let _ = writeln!(text, ":{} - [0:0]", self.chain(table, d).1);
            }
            if table.tag == MANGLE.tag {
                let chain = self.chain(table, Direction::Outbound).1;
                let _ = writeln!(
                    text,
                    "-A {chain} -m mark --mark {MARK:#x}/{MARK:#x} -j RETURN"
                );
            }
            let mut used = false;
            for (m, target) in rules {
                let chain = self.chain(table, m.direction).1;
                used |= rule(&mut text, &chain, m, target, v6);
            }
            text.push_str("COMMIT\n");
            if let Err(e) = Self::restore(tool, &text) {
                if v6 && !used {
                    continue; // a device without IPv6 tables, and no rule needs them
                }
                return Err(e);
            }
            for d in [Direction::Outbound, Direction::Inbound] {
                let (parent, chain) = self.chain(table, d);
                let base = ["-w", "-t", table.name];
                // An NFQUEUE accept ends the rest of the parent chain. Appended
                // last in mangle, netd's own marks (connmark, routectrl, the
                // netId of replies) are already set when a packet is queued.
                // Filter rules only RETURN or DROP, so they keep going first.
                let hook: &[&str] = if table.tag == MANGLE.tag {
                    &["-A", parent]
                } else {
                    &["-I", parent, "1"]
                };
                if !Self::run(tool, &[&base[..], &["-C", parent, "-j", &chain]].concat())
                    && !Self::run(tool, &[&base[..], hook, &["-j", &chain]].concat())
                {
                    return Err(io::Error::other(format!("could not hook {tool} {parent}")));
                }
            }
        }
        Ok(())
    }
    fn restore(tool: &str, text: &str) -> io::Result<()> {
        let missing = |e: io::Error| match e.kind() {
            io::ErrorKind::NotFound => {
                io::Error::new(io::ErrorKind::Unsupported, format!("the system has no {tool}"))
            }
            _ => e,
        };
        let mut child = Command::new(format!("{tool}-restore"))
            .args(["-w", "--noflush"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(missing)?;
        if let Some(mut input) = child.stdin.take() {
            let _ = input.write_all(text.as_bytes()); // stderr explains a failure
        }
        let output = child.wait_with_output()?;
        if output.status.success() {
            return Ok(());
        }
        let why = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(
            if why.contains("NFQUEUE") || why.contains("No chain/target/match") {
                io::Error::new(io::ErrorKind::Unsupported, why)
            } else {
                io::Error::other(format!("{tool}: {why}"))
            },
        )
    }
}
/// If `chain` is one of `owner`'s in `table`: its parent chain, and the
/// instance that made it (None for the names used before instances).
fn ours(owner: u32, table: Table, chain: &str) -> Option<(&'static str, Option<u32>)> {
    let rest = chain.strip_prefix(&format!("lutinrs{owner}_"))?;
    let (instance, suffix) = match rest.split_once('_') {
        Some((pid, suffix)) => (Some(pid.parse().ok()?), suffix),
        None => (None, rest),
    };
    let parent = match suffix.strip_prefix(table.tag)? {
        "o" => "OUTPUT",
        "i" => "INPUT",
        _ => return None,
    };
    Some((parent, instance))
}
/// True while `pid` is a supervisor of this helper binary for `owner`, that
/// is, a process started as `<this exe> <owner>`. A reused pid fails this.
fn supervising(pid: u32, owner: u32) -> bool {
    let Ok(cmdline) = std::fs::read(format!("/proc/{pid}/cmdline")) else {
        return false;
    };
    let args: Vec<&[u8]> = cmdline
        .split(|b| *b == 0)
        .filter(|a| !a.is_empty())
        .collect();
    if args.len() != 2 || args[1] != owner.to_string().as_bytes() {
        return false;
    }
    match (
        std::fs::read_link(format!("/proc/{pid}/exe")),
        std::env::current_exe(),
    ) {
        (Ok(theirs), Ok(mine)) => theirs == mine,
        // Unreadable here: trust the command line rather than cut a live one.
        _ => true,
    }
}
/// Append the iptables lines for one match; false if none concerns this family.
fn rule(text: &mut String, chain: &str, m: &PacketMatch, target: &str, v6: bool) -> bool {
    if m.remote.is_some_and(|(a, _)| a.is_ipv6() != v6) {
        return false;
    }
    let ports = m.remote_ports.is_some() || m.local_ports.is_some();
    let icmp = if v6 { "ipv6-icmp" } else { "icmp" };
    let protocols: &[&str] = match m.protocol {
        Some(IpProtocol::Tcp) => &["tcp"],
        Some(IpProtocol::Udp) => &["udp"],
        Some(IpProtocol::Icmp) => &[icmp],
        None if ports => &["tcp", "udp"],
        // A reset is the only refusal every TCP stack reacts to at once.
        None if target == "REJECT" => &["tcp", ""],
        None => &[""],
    };
    let out = m.direction == Direction::Outbound;
    for p in protocols {
        let _ = write!(text, "-A {chain}");
        if let Some(n) = &m.interface {
            let _ = write!(text, " {} {n}", if out { "-o" } else { "-i" });
        }
        if let Some((a, n)) = m.remote {
            let _ = write!(text, " {} {a}/{n}", if out { "-d" } else { "-s" });
        }
        if !p.is_empty() {
            let _ = write!(text, " -p {p}");
        }
        let (remote, local) = if out {
            ("--dport", "--sport")
        } else {
            ("--sport", "--dport")
        };
        for (option, range) in [(remote, &m.remote_ports), (local, &m.local_ports)] {
            if let Some(r) = range {
                let _ = write!(text, " {option} {}:{}", r.start(), r.end());
            }
        }
        if let Some(uid) = m.uid {
            let _ = write!(text, " -m owner --uid-owner {uid}");
        }
        let reset = target == "REJECT" && *p == "tcp";
        let _ = writeln!(
            text,
            " -j {target}{}",
            if reset {
                " --reject-with tcp-reset"
            } else {
                ""
            }
        );
    }
    true
}

#[derive(Default)]
struct Shared {
    capturing: AtomicU32,
    lost: AtomicU32,
    done: AtomicBool,
    /// Bytes waiting for the writer thread. Events stop at `QUEUE_BYTES`:
    /// frames of up to 64 KiB (GRO) would let 4096 entries reach 256 MiB.
    queued: AtomicUsize,
}
fn writer(rx: Receiver<Vec<u8>>, shared: Arc<Shared>) {
    let mut out = io::BufWriter::with_capacity(256 * 1024, io::stdout());
    let mut run = || -> io::Result<()> {
        out.write_all(HELLO)?;
        out.flush()?;
        while let Ok(m) = rx.recv() {
            shared.queued.fetch_sub(m.len(), Ordering::AcqRel);
            out.write_all(&m)?;
            while let Ok(m) = rx.try_recv() {
                shared.queued.fetch_sub(m.len(), Ordering::AcqRel);
                out.write_all(&m)?;
            }
            out.flush()?;
        }
        Ok(())
    };
    let _ = run();
    shared.done.store(true, Ordering::Release);
}
fn worker(rules: &Rules) -> io::Result<()> {
    // SAFETY: getppid has no preconditions.
    let parent = unsafe { getppid() };
    let shared = Arc::new(Shared::default());
    let (tx, rx) = sync_channel(4096);
    let s = shared.clone();
    thread::spawn(move || writer(rx, s));
    let mut state = Worker {
        rules,
        tx,
        shared: shared.clone(),
        queue: None,
        firewall: Vec::new(),
        raw: [None, None],
        link: None,
    };
    let mut inbox = Inbox::default();
    let mut chunk = vec![0; 256 * 1024];
    // SAFETY: as above.
    while !shared.done.load(Ordering::Acquire) && unsafe { getppid() } == parent {
        match read_some(0, &mut chunk, 250)? {
            None => continue,
            Some(0) => break,
            Some(n) => inbox.extend(&chunk[..n]),
        }
        while let Some(m) = inbox.take()? {
            state.handle(m)?;
        }
    }
    shared.done.store(true, Ordering::Release);
    Ok(())
}
struct Held {
    queue: Arc<Queue>,
    generation: u32,
    stop: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}
struct Worker<'a> {
    rules: &'a Rules,
    tx: SyncSender<Vec<u8>>,
    shared: Arc<Shared>,
    queue: Option<Held>,
    firewall: Vec<(PacketMatch, String)>,
    raw: [Option<OwnedFd>; 2],
    link: Option<OwnedFd>,
}
impl Worker<'_> {
    fn handle(&mut self, message: &[u8]) -> io::Result<()> {
        let mut r = Reader(message);
        let tag = r.u8()?;
        if tag == VERDICT {
            let (generation, id, kind, bytes) = (r.u32()?, r.u32()?, r.u8()?, r.bytes()?);
            if let Some(h) = self.queue.as_ref().filter(|h| h.generation == generation) {
                // A packet the kernel no longer has is not a channel failure.
                let _ = h.queue.decide(id, kind != 1, (kind == 2).then_some(bytes));
            }
            return Ok(());
        }
        let sequence = r.u32()?;
        let result = match tag {
            CAPTURE => self.capture(),
            CAPTURE_STOP => {
                self.shared.capturing.fetch_add(1, Ordering::AcqRel);
                Ok(())
            }
            SEND_IP => r.bytes().and_then(|b| self.send_ip(b)),
            SEND_FRAME => {
                let name = r.text()?.to_owned();
                r.bytes().and_then(|b| self.send_frame(&name, b))
            }
            FIREWALL => self.firewall(&mut r),
            QUEUE => self.intercept(&mut r),
            QUEUE_STOP => {
                self.release();
                Ok(())
            }
            _ => Err(io::ErrorKind::InvalidData.into()),
        };
        let reply = Writer::new(REPLY).u32(sequence);
        let reply = match result {
            Ok(()) => reply.u8(0).u32(0).bytes(&[]),
            Err(e) => {
                let kind = match e.kind() {
                    io::ErrorKind::Unsupported => 1,
                    io::ErrorKind::InvalidInput => 2,
                    _ => 3,
                };
                reply
                    .u8(kind)
                    .u32(e.raw_os_error().unwrap_or(0) as u32)
                    .bytes(e.to_string().as_bytes())
            }
        };
        // Replies are small and never dropped; they only count toward the budget.
        let reply = reply.done();
        self.shared.queued.fetch_add(reply.len(), Ordering::AcqRel);
        self.tx
            .send(reply)
            .map_err(|_| io::ErrorKind::BrokenPipe.into())
    }
    fn firewall(&mut self, r: &mut Reader<'_>) -> io::Result<()> {
        let mut rules = Vec::new();
        for _ in 0..r.u32()? {
            let FirewallRule { matching, action } = r.rule()?;
            let target = match action {
                FirewallAction::Allow => "RETURN",
                FirewallAction::Drop => "DROP",
                FirewallAction::Reject => "REJECT",
            };
            rules.push((matching, target.to_owned()));
        }
        match self.rules.install(FILTER, &rules) {
            Ok(()) => {
                self.firewall = rules;
                Ok(())
            }
            Err(e) => {
                // One address family may have taken the new rules already.
                let _ = self.rules.install(FILTER, &self.firewall);
                Err(e)
            }
        }
    }
    fn intercept(&mut self, r: &mut Reader<'_>) -> io::Result<()> {
        if self.queue.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a packet interception is already running; stop it first",
            ));
        }
        let generation = r.u32()?;
        let timeout = Duration::from_millis(r.u64()?);
        let accept = r.u8()? != 0;
        let mut matches = Vec::new();
        for _ in 0..r.u32()? {
            matches.push(r.matching()?);
        }
        let queue = Arc::new(Queue::open(
            20000 + (self.rules.owner % 20000) as u16,
            timeout,
            accept,
        )?);
        let target = format!(
            "NFQUEUE --queue-num {}{}",
            queue.number,
            if accept { " --queue-bypass" } else { "" }
        );
        let rules: Vec<_> = matches.into_iter().map(|m| (m, target.clone())).collect();
        let stop = Arc::new(AtomicBool::new(false));
        let (q, s, tx, shared) = (
            queue.clone(),
            stop.clone(),
            self.tx.clone(),
            self.shared.clone(),
        );
        let thread = thread::Builder::new()
            .name("nfqueue".into())
            .spawn(move || {
                let mut buffer = vec![0; 128 * 1024];
                while !s.load(Ordering::Acquire) && !shared.done.load(Ordering::Acquire) {
                    let result = q.poll(&mut buffer, |p| {
                        let m = Writer::new(QUEUED)
                            .u32(generation)
                            .u32(p.id)
                            .u8(u8::from(!p.outbound))
                            .u8(p.uid.is_some().into())
                            .u32(p.uid.unwrap_or(0))
                            .u32(p.interface)
                            .bytes(p.bytes);
                        let m = m.done();
                        offer(&tx, &shared.queued, m.len(), m)
                    });
                    if result.is_err() {
                        thread::sleep(Duration::from_millis(20));
                    }
                }
            })?;
        self.queue = Some(Held {
            queue,
            generation,
            stop,
            thread,
        });
        // Only now does traffic reach the queue: somebody is already reading.
        self.rules
            .install(MANGLE, &rules)
            .inspect_err(|_| self.release())
    }
    fn release(&mut self) {
        self.rules.remove(MANGLE);
        if let Some(h) = self.queue.take() {
            // Let the thread hand out what was queued before the rules went.
            thread::sleep(Duration::from_millis(20));
            h.stop.store(true, Ordering::Release);
            let _ = h.thread.join();
        }
    }
    fn send_ip(&mut self, b: &[u8]) -> io::Result<()> {
        let bad = || io::Error::new(io::ErrorKind::InvalidInput, "not a complete IP packet");
        let (v6, address) = match b.first().ok_or_else(bad)? >> 4 {
            4 if b.len() >= 20 => (false, IpAddr::from([b[16], b[17], b[18], b[19]])),
            6 if b.len() >= 40 => (
                true,
                IpAddr::from(<[u8; 16]>::try_from(&b[24..40]).map_err(|_| bad())?),
            ),
            _ => return Err(bad()),
        };
        let slot = &mut self.raw[usize::from(v6)];
        if slot.is_none() {
            // SAFETY: SOCK_RAW | CLOEXEC with IPPROTO_RAW; result checked.
            let raw = check(unsafe { socket(if v6 { 10 } else { 2 }, 3 | 0o2000000, 255) })?;
            // SAFETY: a fresh descriptor owned by nobody else.
            let fd = unsafe { OwnedFd::from_raw_fd(raw) };
            // SAFETY: SO_MARK takes a u32, SO_BROADCAST an int.
            unsafe {
                check(setsockopt(raw, 1, 36, (&MARK as *const u32).cast(), 4))?;
                check(setsockopt(raw, 1, 6, (&1i32 as *const i32).cast(), 4))?;
            }
            *slot = Some(fd);
        }
        let Some(fd) = slot else { return Err(bad()) };
        let mut to = [0u8; 28];
        to[..2].copy_from_slice(&(if v6 { 10u16 } else { 2 }).to_ne_bytes());
        let size = match address {
            IpAddr::V4(a) => {
                to[4..8].copy_from_slice(&a.octets());
                16
            }
            IpAddr::V6(a) => {
                to[8..24].copy_from_slice(&a.octets());
                28
            }
        };
        // SAFETY: both buffers outlive the synchronous call.
        let n = unsafe {
            sendto(
                fd.as_raw_fd(),
                b.as_ptr().cast(),
                b.len(),
                0,
                to.as_ptr().cast(),
                size,
            )
        };
        if n == b.len() as isize {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    fn send_frame(&mut self, name: &str, b: &[u8]) -> io::Result<()> {
        let bad = |m| io::Error::new(io::ErrorKind::InvalidInput, m);
        let name = CString::new(name).map_err(|_| bad("invalid interface name"))?;
        // SAFETY: name is NUL-terminated.
        let index = unsafe { if_nametoindex(name.as_ptr()) };
        if index == 0 {
            return Err(bad("no such interface"));
        }
        let hardware =
            std::fs::read_to_string(format!("/sys/class/net/{}/type", name.to_string_lossy()))
                .ok()
                .and_then(|s| s.trim().parse::<u16>().ok());
        let protocol = match hardware {
            Some(1 | 772) | None => u16::from_be_bytes([
                *b.get(12).ok_or_else(|| bad("an Ethernet frame has at least 14 bytes"))?,
                *b.get(13).ok_or_else(|| bad("an Ethernet frame has at least 14 bytes"))?,
            ]),
            _ => match b.first().ok_or_else(|| bad("empty frame"))? >> 4 {
                4 => 0x0800,
                6 => 0x86dd,
                _ => return Err(bad("this interface has no link-layer header; send an IP packet")),
            },
        };
        if self.link.is_none() {
            // SAFETY: protocol 0 receives nothing; result checked before owning.
            let raw = check(unsafe { socket(17, 3 | 0o2000000, 0) })?;
            // SAFETY: a fresh descriptor owned by nobody else.
            self.link = Some(unsafe { OwnedFd::from_raw_fd(raw) });
        }
        let Some(fd) = &self.link else {
            return Err(bad("empty frame"));
        };
        let to = LinkAddress {
            family: 17,
            protocol: protocol.to_be(),
            index: index as i32,
            ..Default::default()
        };
        // SAFETY: `to` is a complete sockaddr_ll (20 bytes).
        let n = unsafe {
            sendto(
                fd.as_raw_fd(),
                b.as_ptr().cast(),
                b.len(),
                0,
                (&to as *const LinkAddress).cast(),
                20,
            )
        };
        if n == b.len() as isize {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    fn capture(&mut self) -> io::Result<()> {
        const ALL: u16 = 3;
        // SAFETY: AF_PACKET, SOCK_RAW | CLOEXEC | NONBLOCK; result checked.
        let raw = check(unsafe { socket(17, 3 | 0o2000000 | 0o4000, ALL.to_be().into()) })?;
        // SAFETY: a fresh descriptor owned by nobody else.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let size = 8 * 1024 * 1024i32;
        // SAFETY: SO_RCVBUFFORCE takes an int. Best effort.
        unsafe { setsockopt(raw, 1, 33, (&size as *const i32).cast(), 4) };
        let mine = self.shared.capturing.fetch_add(1, Ordering::AcqRel) + 1;
        self.shared.lost.store(0, Ordering::Release);
        let (tx, shared) = (self.tx.clone(), self.shared.clone());
        thread::Builder::new()
            .name("capture".into())
            .spawn(move || {
                let mut data = vec![0u8; 65536];
                let mut checked = Instant::now();
                while shared.capturing.load(Ordering::Acquire) == mine
                    && !shared.done.load(Ordering::Acquire)
                {
                    if checked.elapsed() > Duration::from_millis(500) {
                        checked = Instant::now();
                        let (mut stats, mut n) = ([0u32; 2], 8u32);
                        // SAFETY: PACKET_STATISTICS fills two u32 and resets them.
                        if unsafe {
                            getsockopt(fd.as_raw_fd(), 263, 6, stats.as_mut_ptr().cast(), &mut n)
                        } == 0
                        {
                            shared.lost.fetch_add(stats[1], Ordering::AcqRel);
                        }
                    }
                    if !matches!(wait(fd.as_raw_fd(), 200), Ok(true)) {
                        continue;
                    }
                    let mut from = LinkAddress::default();
                    let mut len = std::mem::size_of::<LinkAddress>() as u32;
                    // SAFETY: both buffers live for this call. MSG_TRUNC reports
                    // the full length, so the slice is capped separately.
                    let n = unsafe {
                        recvfrom(
                            fd.as_raw_fd(),
                            data.as_mut_ptr().cast(),
                            data.len(),
                            0x20,
                            &mut from,
                            &mut len,
                        )
                    };
                    if n <= 0 {
                        continue; // e.g. ENETDOWN for one interface: others go on
                    }
                    let held = (n as usize).min(data.len());
                    let layer = match from.hardware {
                        1 | 772 if held >= 14 => Layer::Ethernet,
                        519 | 65534 | 530 if matches!(data[0] >> 4, 4 | 6) => Layer::Ip,
                        803 => Layer::Radiotap,
                        _ => continue,
                    };
                    let time = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos() as u64;
                    let m = Writer::new(FRAME)
                        .u8(layer as u8)
                        .u8((from.kind == 4).into())
                        .u32(from.index as u32)
                        .u32(n as u32)
                        .u64(time)
                        .u32(shared.lost.load(Ordering::Acquire))
                        .bytes(&data[..held]);
                    let m = m.done();
                    if !offer(&tx, &shared.queued, m.len(), m) {
                        shared.lost.fetch_add(1, Ordering::AcqRel);
                    }
                }
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chains_are_per_instance_and_fit_iptables() {
        let a = Rules {
            owner: 4_294_967_295,
            instance: 4_194_304,
        };
        let b = Rules {
            owner: 4_294_967_295,
            instance: 4_194_303,
        };
        for table in [FILTER, MANGLE] {
            for d in [Direction::Outbound, Direction::Inbound] {
                let (parent, chain) = a.chain(table, d);
                assert!(chain.len() <= 28, "{chain}");
                assert_ne!(chain, b.chain(table, d).1);
                assert_eq!(
                    ours(a.owner, table, &chain),
                    Some((parent, Some(a.instance)))
                );
            }
        }
    }

    #[test]
    fn sweep_recognises_only_this_owners_chains() {
        assert_eq!(
            ours(10123, FILTER, "lutinrs10123_77_fo"),
            Some(("OUTPUT", Some(77)))
        );
        assert_eq!(
            ours(10123, MANGLE, "lutinrs10123_77_qi"),
            Some(("INPUT", Some(77)))
        );
        // Names from before instances existed are always stale.
        assert_eq!(
            ours(10123, FILTER, "lutinrs10123_fo"),
            Some(("OUTPUT", None))
        );
        // Another app, another table, or something else entirely.
        assert_eq!(ours(1012, FILTER, "lutinrs10123_77_fo"), None);
        assert_eq!(ours(10123, MANGLE, "lutinrs10123_77_fo"), None);
        assert_eq!(ours(10123, FILTER, "lutinrs10123_x_fo"), None);
        assert_eq!(ours(10123, FILTER, "lutinrs10123_77_fx"), None);
        assert_eq!(ours(10123, FILTER, "bw_OUTPUT"), None);
    }

    #[test]
    fn a_dead_or_foreign_pid_is_not_a_supervisor() {
        // This test process runs as `<test binary> [args]`, never `<exe> 10123`.
        assert!(!supervising(std::process::id(), 10123));
        assert!(!supervising(u32::MAX, 10123));
        // Right arguments, other program: a reused pid.
        let mut other = Command::new("sleep").arg("10123").spawn().unwrap();
        thread::sleep(Duration::from_millis(50));
        assert!(!supervising(other.id(), 10123));
        let _ = other.kill();
        let _ = other.wait();
    }
}
