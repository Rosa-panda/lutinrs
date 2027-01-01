use super::*;
use std::{
    collections::BTreeMap,
    hash::{BuildHasher, RandomState},
    io::{Read, Write},
    net::ToSocketAddrs,
    sync::{mpsc, Mutex},
};

/// Build the reverse DNS name for a [`RecordType::PTR`] query with [`Probe::dns`].
/// For example, `192.0.2.8` becomes `8.2.0.192.in-addr.arpa`. IPv6 reverses
/// all 32 hexadecimal digits, including zeros. No network access is involved.
pub fn ptr_name(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, d] = ip.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa")
        }
        IpAddr::V6(ip) => {
            use std::fmt::Write as _;
            let mut name = String::with_capacity(72);
            for byte in ip.octets().into_iter().rev() {
                let _ = write!(name, "{:x}.{:x}.", byte & 15, byte >> 4);
            }
            name.push_str("ip6.arpa");
            name
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum RecordType {
    A = 1,
    NS = 2,
    CNAME = 5,
    SOA = 6,
    PTR = 12,
    MX = 15,
    TXT = 16,
    AAAA = 28,
    SRV = 33,
    HTTPS = 65,
    CAA = 257,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvcParam {
    pub key: u16,
    pub value: Vec<u8>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RecordData {
    A(Ipv4Addr),
    AAAA(Ipv6Addr),
    NS(String),
    CNAME(String),
    /// Zone authority. `rname` is the administrator mailbox in DNS name form.
    SOA {
        mname: String,
        rname: String,
        serial: u32,
        refresh: u32,
        retry: u32,
        expire: u32,
        minimum: u32,
    },
    PTR(String),
    MX {
        preference: u16,
        exchange: String,
    },
    TXT(Vec<Vec<u8>>),
    SRV {
        priority: u16,
        weight: u16,
        port: u16,
        target: String,
    },
    HTTPS {
        priority: u16,
        target: String,
        params: Vec<SvcParam>,
    },
    /// Certification authority authorization. Unknown tags can carry binary values.
    CAA {
        flags: u8,
        tag: String,
        value: Vec<u8>,
    },
    Other {
        kind: u16,
        data: Vec<u8>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DnsRecord {
    pub name: String,
    pub ttl: u32,
    pub data: RecordData,
}
#[derive(Clone, Debug)]
pub struct DnsAnswer {
    pub rcode: u8,
    /// Internet-class records from the answer section, in wire order.
    pub records: Vec<DnsRecord>,
    pub elapsed: Duration,
    pub tcp: bool,
}

#[test]
fn compressed_answer_respects_record_end_and_rejects_loops() {
    let q = question(7, "example.test.", RecordType::CNAME).unwrap();
    let mut msg = q.clone();
    msg[2] = 0x81;
    msg[7] = 1;
    let rr = msg.len();
    msg.extend([192, 12, 0, 5, 0, 1, 0, 0, 0, 60, 0, 4, 1, b'a', 192, 12]);
    let parse = |bytes: &[u8]| header(bytes, &q)?.0.record();
    assert_eq!(
        parse(&msg).unwrap().data,
        RecordData::CNAME("a.example.test".into())
    );
    for n in 0..msg.len() {
        assert!(parse(&msg[..n]).is_err());
    }
    msg[rr + 11] = 3;
    assert!(parse(&msg).is_err());
    msg[rr + 11] = 4;
    msg[rr + 1] = rr as u8;
    assert!(parse(&msg).is_err());
}

fn malformed() -> io::Error {
    invalid("DNS answer has a malformed name, length or record")
}
struct Cursor<'a> {
    msg: &'a [u8],
    pos: usize,
    end: usize,
}
impl<'a> Cursor<'a> {
    fn new(msg: &'a [u8]) -> Self {
        Self {
            msg,
            pos: 0,
            end: msg.len(),
        }
    }
    fn take(&mut self, len: usize) -> io::Result<&'a [u8]> {
        if len > self.end - self.pos {
            return Err(malformed());
        }
        let b = &self.msg[self.pos..self.pos + len];
        self.pos += len;
        Ok(b)
    }
    fn word(&mut self) -> io::Result<u16> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn dword(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn name(&mut self) -> io::Result<String> {
        let mut pos = self.pos;
        let mut end = self.end;
        let mut jumped = false;
        let mut out = String::new();
        let mut size = 1;
        // Each pointer must refer to earlier bytes. Bound pointer chains as well
        // as the expanded wire name, independently of the record's own extent.
        for _ in 0..160 {
            if pos >= end {
                return Err(malformed());
            }
            let n = usize::from(self.msg[pos]);
            if n >= 192 {
                if pos + 2 > end {
                    return Err(malformed());
                }
                let offset = ((n & 63) << 8) | usize::from(self.msg[pos + 1]);
                if offset >= pos || offset < 12 {
                    return Err(malformed());
                }
                if !jumped {
                    self.pos = pos + 2;
                    jumped = true;
                }
                end = pos;
                pos = offset;
            } else if n == 0 {
                if !jumped {
                    self.pos = pos + 1;
                }
                if out.is_empty() {
                    out.push('.')
                }
                return Ok(out);
            } else {
                size += n + 1;
                if n > 63 || size > 255 || pos + 1 + n > end {
                    return Err(malformed());
                }
                if !out.is_empty() {
                    out.push('.')
                }
                for &c in &self.msg[pos + 1..pos + 1 + n] {
                    if c.is_ascii_graphic() && !matches!(c, b'.' | b'\\') {
                        out.push(char::from(c))
                    } else {
                        use std::fmt::Write;
                        let _ = write!(out, "\\{c:03}");
                    }
                }
                pos += 1 + n;
            }
        }
        Err(malformed())
    }
    fn record(&mut self) -> io::Result<DnsRecord> {
        let name = self.name()?;
        let kind = self.word()?;
        if self.word()? != 1 {
            return Err(malformed());
        }
        let ttl = self.dword()?;
        let len = self.word()? as usize;
        let pos = self.pos;
        self.take(len)?;
        let mut r = Cursor {
            msg: self.msg,
            pos,
            end: self.pos,
        };
        let data = match kind {
            1 => RecordData::A(Ipv4Addr::from(<[u8; 4]>::try_from(r.take(4)?).unwrap())),
            28 => RecordData::AAAA(Ipv6Addr::from(<[u8; 16]>::try_from(r.take(16)?).unwrap())),
            2 => RecordData::NS(r.name()?),
            5 => RecordData::CNAME(r.name()?),
            6 => RecordData::SOA {
                mname: r.name()?,
                rname: r.name()?,
                serial: r.dword()?,
                refresh: r.dword()?,
                retry: r.dword()?,
                expire: r.dword()?,
                minimum: r.dword()?,
            },
            12 => RecordData::PTR(r.name()?),
            15 => RecordData::MX {
                preference: r.word()?,
                exchange: r.name()?,
            },
            16 => {
                let mut strings = Vec::new();
                while r.pos < r.end {
                    let n = r.take(1)?[0];
                    strings.push(r.take(n.into())?.to_vec());
                }
                RecordData::TXT(strings)
            }
            33 => RecordData::SRV {
                priority: r.word()?,
                weight: r.word()?,
                port: r.word()?,
                target: r.name()?,
            },
            65 => {
                let priority = r.word()?;
                let target = r.name()?;
                let mut params: Vec<SvcParam> = Vec::new();
                while r.pos < r.end {
                    let key = r.word()?;
                    if key == 65535 || params.last().is_some_and(|p| p.key >= key) {
                        return Err(malformed());
                    }
                    let n = r.word()?;
                    params.push(SvcParam {
                        key,
                        value: r.take(n.into())?.to_vec(),
                    });
                }
                RecordData::HTTPS {
                    priority,
                    target,
                    params,
                }
            }
            257 => {
                let flags = r.take(1)?[0];
                let size = r.take(1)?[0];
                let tag = r.take(size.into())?;
                if tag.is_empty() || !tag.iter().all(u8::is_ascii_alphanumeric) {
                    return Err(malformed());
                }
                RecordData::CAA {
                    flags,
                    tag: std::str::from_utf8(tag).map_err(|_| malformed())?.to_owned(),
                    value: r.take(r.end - r.pos)?.to_vec(),
                }
            }
            _ => RecordData::Other {
                kind,
                data: r.take(len)?.to_vec(),
            },
        };
        if r.pos != r.end {
            return Err(malformed());
        }
        Ok(DnsRecord { name, ttl, data })
    }
}
pub(super) fn question(id: u16, name: &str, kind: RecordType) -> io::Result<Vec<u8>> {
    let mut q = Vec::with_capacity(272);
    for n in [id, 0x100, 1, 0, 0, 0] {
        q.extend(n.to_be_bytes())
    }
    if name != "." {
        for label in name.strip_suffix('.').unwrap_or(name).split('.') {
            if label.is_empty()
                || label.len() > 63
                || !label.bytes().all(|c| c.is_ascii_graphic() && c != b'\\')
                || q.len() + label.len() + 2 > 267
            {
                return Err(input(
                    "give a valid DNS name: ASCII or Punycode for international names, each label at most 63 bytes",
                ));
            }
            q.push(label.len() as u8);
            q.extend(label.as_bytes());
        }
    }
    q.push(0);
    q.extend((kind as u16).to_be_bytes());
    q.extend(1u16.to_be_bytes());
    Ok(q)
}
fn header<'a>(msg: &'a [u8], q: &[u8]) -> io::Result<(Cursor<'a>, u16, u16)> {
    let mut c = Cursor::new(msg);
    if c.take(2)? != &q[..2] {
        return Err(invalid("DNS answer id does not match the query"));
    }
    let flags = c.word()?;
    if flags & 0xf800 != 0x8000 || c.word()? != 1 {
        return Err(malformed());
    }
    let count = c.word()?;
    c.take(4)?;
    let mut query = Cursor::new(q);
    query.pos = 12;
    if !c.name()?.eq_ignore_ascii_case(&query.name()?) || c.take(4)? != query.take(4)? {
        return Err(invalid("DNS answer question does not match the query"));
    }
    Ok((c, flags, count))
}
impl Probe<'_> {
    fn dns_tcp(&self, server: SocketAddr, q: &[u8]) -> io::Result<Vec<u8>> {
        let mut s = self.connect(server)?;
        for mut data in [&(q.len() as u16).to_be_bytes()[..], q] {
            while !data.is_empty() {
                let n = self.transfer_io(&mut s, true, |s| s.write(data))?;
                data = &data[n..];
            }
        }
        let mut read = |mut buf: &mut [u8]| -> io::Result<()> {
            while !buf.is_empty() {
                let n = self.transfer_io(&mut s, false, |s| s.read(buf))?;
                buf = &mut buf[n..];
            }
            Ok(())
        };
        let mut len = [0; 2];
        read(&mut len)?;
        let mut msg = vec![0; usize::from(u16::from_be_bytes(len))];
        read(&mut msg)?;
        Ok(msg)
    }
    /// Query the specified server directly. Use [`ptr_name`] for an IP address lookup with PTR.
    /// A truncated UDP answer is retried over TCP within the same budget.
    /// Negative answers such as NXDOMAIN return a nonzero `rcode`, not an I/O error.
    /// ```no_run
    /// use lutin_android_bridge::native::net_probe::{Probe, RecordType};
    /// let answer = Probe::default().dns(([127,0,0,1], 53).into(), "example.test",
    ///     RecordType::A, |rr| println!("{:?}", rr.data))?;
    /// # Ok::<(),std::io::Error>(())
    /// ```
    pub fn dns(
        &self,
        server: SocketAddr,
        name: &str,
        kind: RecordType,
        mut progress: impl FnMut(&DnsRecord),
    ) -> io::Result<DnsAnswer> {
        target(server.ip())?;
        if server.port() == 0 {
            return Err(input("give a nonzero DNS port, usually 53"));
        }
        let start = Instant::now();
        let id = RandomState::new().hash_one(start) as u16;
        let q = question(id, name, kind)?;
        let s = self.udp(server)?;
        s.send(&q)?;
        let mut msg = vec![0; 65535];
        let until = self.deadline(self.remaining()?)?;
        loop {
            if !self.ready(Interest::read(&s), until)? {
                return Err(ErrorKind::TimedOut.into());
            }
            match s.recv(&mut msg) {
                Ok(n) if n >= 4 && msg[..2] == q[..2] && msg[2] & 0xf8 == 0x80 => {
                    msg.truncate(n);
                    break;
                }
                Ok(_) => continue,
                Err(e) if retry(&e) => continue,
                Err(e) => return Err(e),
            }
        }
        drop(s);
        let tcp = msg[2] & 2 != 0;
        if tcp {
            msg = self.dns_tcp(server, &q)?;
        }
        let elapsed = start.elapsed();
        let (mut c, flags, count) = header(&msg, &q)?;
        if flags & 512 != 0 {
            return Err(invalid("DNS answer over TCP is still truncated"));
        }
        let mut records = Vec::new();
        for _ in 0..count {
            self.remaining()?;
            records.push(c.record()?);
        }
        for rr in &records {
            self.remaining()?;
            progress(rr);
        }
        self.remaining()?;
        Ok(DnsAnswer {
            rcode: (flags & 15) as u8,
            records,
            elapsed,
            tcp,
        })
    }
    /// Resolve through the OS (hosts, cache, VPN and private DNS policy). **The
    /// system resolver's sockets cannot be passed to `on_socket` or VPN protect.**
    /// Canceling stops the wait, not the OS lookup, which retains no probe, callback
    /// or app socket. Call it from as many threads as needed: simultaneous calls for
    /// one name share a single lookup, and a stuck name does not hold up others.
    /// ```no_run
    /// use lutin_android_bridge::native::net_probe::Probe;
    /// let ips = Probe::default().resolve("localhost", |ip| println!("{ip}"))?;
    /// # Ok::<(),std::io::Error>(())
    /// ```
    pub fn resolve(&self, name: &str, mut progress: impl FnMut(IpAddr)) -> io::Result<Vec<IpAddr>> {
        // io::Error cannot be cloned for everyone who waits.
        type Found = Result<Vec<IpAddr>, (ErrorKind, String)>;
        type Lookups = BTreeMap<String, Vec<mpsc::Sender<Found>>>;
        static ACTIVE: Mutex<Lookups> = Mutex::new(BTreeMap::new());
        /// Different names looked up at once. Only a dead network with a flood of
        /// names gets there; it keeps the threads the OS cannot cancel in bounds.
        const MOST: usize = 32;
        let active = || ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        self.remaining()?;
        if name.is_empty() || name.len() > 254 || name.contains('\0') {
            return Err(input("give a valid host name without a port or path"));
        }
        if let Ok(ip) = name.parse::<IpAddr>() {
            progress(ip);
            self.remaining()?;
            return Ok(vec![ip]);
        }
        let (tx, rx) = mpsc::channel();
        loop {
            let mut lookups = active();
            if let Some(waiting) = lookups.get_mut(name) {
                waiting.push(tx);
                break;
            }
            if lookups.len() < MOST {
                lookups.insert(name.to_owned(), vec![tx]);
                drop(lookups);
                let owned = name.to_owned();
                let spawned = std::thread::Builder::new().name("system-resolve".into()).spawn(move || {
                    let found = (owned.as_str(), 0).to_socket_addrs().map(|answers| {
                        let mut out = Vec::new();
                        for a in answers {
                            if !out.contains(&a.ip()) {
                                out.push(a.ip())
                            }
                        }
                        out
                    });
                    let found: Found = found.map_err(|e| (e.kind(), e.to_string()));
                    let waiting = active().remove(&owned).unwrap_or_default();
                    waiting.into_iter().for_each(|tx| drop(tx.send(found.clone())));
                });
                if let Err(e) = spawned {
                    active().remove(name);
                    return Err(e);
                }
                break;
            }
            drop(lookups);
            std::thread::sleep(self.remaining()?.min(SLICE));
        }
        let out = loop {
            match rx.recv_timeout(self.remaining()?.min(SLICE)) {
                Ok(r) => break r.map_err(|(kind, text)| io::Error::new(kind, text))?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(io::Error::other("system resolver thread ended abnormally")),
            }
        };
        for &ip in &out {
            self.remaining()?;
            progress(ip);
        }
        self.remaining()?;
        Ok(out)
    }
}
