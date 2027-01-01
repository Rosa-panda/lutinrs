//! NFQUEUE over raw netlink. Attribute payloads are big-endian, headers native.
use super::helper::{check, wait};
use std::{
    collections::HashMap,
    ffi::c_void,
    io,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    sync::Mutex,
    time::{Duration, Instant},
};

unsafe extern "C" {
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn bind(fd: i32, address: *const c_void, size: u32) -> i32;
    fn setsockopt(fd: i32, level: i32, name: i32, value: *const c_void, size: u32) -> i32;
    fn send(fd: i32, data: *const c_void, size: usize, flags: i32) -> isize;
    fn recv(fd: i32, data: *mut c_void, size: usize, flags: i32) -> isize;
}
const CONFIG: u16 = 0x0302;
const VERDICT: u16 = 0x0301;
const PACKET: u16 = 0x0300;

pub struct Packet<'a> {
    pub id: u32,
    pub outbound: bool,
    pub uid: Option<u32>,
    pub interface: u32,
    pub bytes: &'a [u8],
}
pub struct Queue {
    fd: OwnedFd,
    pub number: u16,
    timeout: Duration,
    accept: bool,
    pending: Mutex<HashMap<u32, Instant>>,
}
/// Largest attribute value: its 16-bit length also counts the 4-byte header.
/// A longer one would wrap around, and the kernel would refuse the whole
/// message asynchronously while `send` reports success.
const MAX_ATTRIBUTE: usize = u16::MAX as usize - 4;
/// nlmsghdr + nfgenmsg + NFQA_VERDICT_HDR: a verdict without payload.
const PLAIN_VERDICT: usize = 32;
const NLMSG_ERROR: u16 = 2;
fn message(
    kind: u16,
    flags: u16,
    queue: u16,
    sequence: u32,
    attributes: &[(u16, &[u8])],
) -> io::Result<Vec<u8>> {
    let mut b = vec![0; 20];
    b[4..6].copy_from_slice(&kind.to_ne_bytes());
    b[6..8].copy_from_slice(&(flags | 1).to_ne_bytes()); // NLM_F_REQUEST
    b[8..12].copy_from_slice(&sequence.to_ne_bytes());
    b[18..20].copy_from_slice(&queue.to_be_bytes());
    for (kind, value) in attributes {
        if value.len() > MAX_ATTRIBUTE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("a netlink attribute has at most {MAX_ATTRIBUTE} bytes"),
            ));
        }
        b.extend_from_slice(&((value.len() + 4) as u16).to_ne_bytes());
        b.extend_from_slice(&kind.to_ne_bytes());
        b.extend_from_slice(value);
        b.resize(b.len().next_multiple_of(4), 0);
    }
    let n = b.len() as u32;
    b[..4].copy_from_slice(&n.to_ne_bytes());
    Ok(b)
}
fn u16_ne(b: &[u8], at: usize) -> usize {
    u16::from_ne_bytes([b[at], b[at + 1]]).into()
}
fn u32_ne(b: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn u32_be(b: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(..4)?.try_into().ok()?))
}
impl Queue {
    fn send(&self, b: &[u8]) -> io::Result<()> {
        // SAFETY: the kernel copies the complete buffer synchronously.
        let n = unsafe { send(self.fd.as_raw_fd(), b.as_ptr().cast(), b.len(), 0) };
        if n == b.len() as isize {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    fn configure(&self, number: u16, attribute: u16, value: &[u8]) -> io::Result<()> {
        self.send(&message(CONFIG, 4, number, 0, &[(attribute, value)])?)?; // NLM_F_ACK
        let mut b = [0u8; 4096];
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if !wait(self.fd.as_raw_fd(), 100)? {
                continue;
            }
            // Only the acknowledgement can arrive before a rule feeds the queue.
            // SAFETY: b is writable for its full length.
            let n = unsafe { recv(self.fd.as_raw_fd(), b.as_mut_ptr().cast(), b.len(), 0) };
            if n >= 20 && u16_ne(&b, 4) == 2 {
                return match -(u32_ne(&b, 16) as i32) {
                    0 => Ok(()),
                    e => Err(io::Error::from_raw_os_error(e)),
                };
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }
    /// Err(Unsupported) when the kernel was built without NFQUEUE.
    pub fn open(first: u16, timeout: Duration, accept: bool) -> io::Result<Self> {
        let unsupported = |e: io::Error| match e.raw_os_error() {
            // EPROTONOSUPPORT, EINVAL (no subsystem), EOPNOTSUPP
            Some(93 | 22 | 95) => io::Error::new(io::ErrorKind::Unsupported, "NFQUEUE (per-packet interception)"),
            _ => e,
        };
        // SAFETY: AF_NETLINK, SOCK_RAW | CLOEXEC, NETLINK_NETFILTER; result checked.
        let raw = check(unsafe { socket(16, 3 | 0o2000000, 12) }).map_err(unsupported)?;
        // SAFETY: a fresh descriptor owned by nobody else.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let mut address = [0u8; 12];
        address[..2].copy_from_slice(&16u16.to_ne_bytes());
        // SAFETY: sockaddr_nl is 12 bytes; option values are plain integers.
        unsafe {
            check(bind(raw, address.as_ptr().cast(), 12))?;
            let (size, on) = (8 * 1024 * 1024i32, 1i32);
            setsockopt(raw, 1, 33, (&size as *const i32).cast(), 4); // SO_RCVBUFFORCE
            setsockopt(raw, 270, 5, (&on as *const i32).cast(), 4); // NETLINK_NO_ENOBUFS
                                                                    // Errors quote only the header of a refused verdict, not its packet.
            setsockopt(raw, 270, 10, (&on as *const i32).cast(), 4); // NETLINK_CAP_ACK
        }
        let mut q = Self {
            fd,
            number: first,
            timeout,
            accept,
            pending: Mutex::default(),
        };
        let mut tried = 0;
        loop {
            match q.configure(q.number, 1, &[1, 0, 0, 0]) {
                Ok(()) => break,
                // Another program owns this number.
                Err(e) if matches!(e.raw_os_error(), Some(1 | 16)) && tried < 32 => {
                    tried += 1;
                    q.number = q.number.wrapping_add(1);
                }
                Err(e) => return Err(unsupported(e)),
            }
        }
        q.configure(q.number, 2, &[0, 0, 255, 255, 2])?; // copy whole packets
        q.configure(q.number, 3, &4096u32.to_be_bytes())?;
        // Report UIDs (8); let packets through a full queue when accepting (1).
        // Old kernels lack either flag: do without.
        let flags = (8 | u32::from(accept)).to_be_bytes();
        let _ = q.send(&message(
            CONFIG,
            0,
            q.number,
            0,
            &[(4, &9u32.to_be_bytes()), (5, &flags)],
        )?);
        Ok(q)
    }
    /// Read what is queued, at most 200 ms. False from `on_packet` means nobody
    /// can take the packet now, which settles it like a timeout.
    pub fn poll(
        &self,
        buffer: &mut [u8],
        mut on_packet: impl FnMut(Packet<'_>) -> bool,
    ) -> io::Result<()> {
        // A failed send must not stop the packets after it from being settled:
        // each one is already out of `pending`, and the kernel holds it until
        // it gets a verdict. Report the first error after all were tried.
        let mut failed = None;
        let mut keep = |r: io::Result<()>| {
            if let Err(e) = r {
                failed.get_or_insert(e);
            }
        };
        let now = Instant::now();
        let mut late = Vec::new();
        self.lock().retain(|&id, until| {
            let keep = *until > now;
            if !keep {
                late.push(id);
            }
            keep
        });
        for id in late {
            keep(self.settle(id, self.accept, None));
        }
        let next = self.lock().values().min().copied();
        let ms = next.map_or(200, |t| {
            t.saturating_duration_since(now).as_millis().min(199) as i32 + 1
        });
        if !wait(self.fd.as_raw_fd(), ms)? {
            return failed.map_or(Ok(()), Err);
        }
        // SAFETY: buffer is writable for its full length.
        let n = unsafe {
            recv(
                self.fd.as_raw_fd(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0x40,
            )
        };
        if n < 0 {
            let e = io::Error::last_os_error();
            // EAGAIN, EINTR, ENOBUFS
            return match failed {
                Some(first) => Err(first),
                None if matches!(e.raw_os_error(), Some(11 | 4 | 105)) => Ok(()),
                None => Err(e),
            };
        }
        let mut rest = &buffer[..n as usize];
        while rest.len() >= 20 {
            let len = u32_ne(rest, 0) as usize;
            if len < 16 || len > rest.len() {
                break;
            }
            let (one, tail) = rest.split_at(len);
            rest = &tail[(len.next_multiple_of(4) - len).min(tail.len())..];
            if let Some(id) = refused_replacement(one) {
                // The kernel still holds the packet: fall back to the default.
                keep(self.settle(id, self.accept, None));
                continue;
            }
            if u16_ne(one, 4) != PACKET.into() || one.len() < 20 {
                continue;
            }
            let Some(p) = parse(&one[20..]) else {
                // Not understood, but held all the same: never leave it there.
                if let Some(id) = packet_id(&one[20..]) {
                    keep(self.settle(id, self.accept, None));
                }
                continue;
            };
            let id = p.id;
            self.lock().insert(id, Instant::now() + self.timeout);
            if !on_packet(p) && self.lock().remove(&id).is_some() {
                keep(self.settle(id, self.accept, None));
            }
        }
        failed.map_or(Ok(()), Err)
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Instant>> {
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The app's decision. Ignored if the timeout was faster.
    pub fn decide(&self, id: u32, accept: bool, bytes: Option<&[u8]>) -> io::Result<()> {
        if self.lock().remove(&id).is_none() {
            return Ok(());
        }
        self.settle(id, accept, bytes).or_else(|e| {
            // Never leave the kernel waiting because an edit was unacceptable.
            self.settle(id, self.accept, None)?;
            Err(e)
        })
    }
    fn settle(&self, id: u32, accept: bool, bytes: Option<&[u8]>) -> io::Result<()> {
        self.send(&verdict(self.number, id, accept, bytes)?)
    }
}
/// The packet id travels as the sequence number too, so that a refusal,
/// which quotes the header, says which packet is still held.
fn verdict(queue: u16, id: u32, accept: bool, bytes: Option<&[u8]>) -> io::Result<Vec<u8>> {
    let mut head = [0; 8];
    head[..4].copy_from_slice(&u32::from(accept).to_be_bytes());
    head[4..].copy_from_slice(&id.to_be_bytes());
    let mut attributes: Vec<(u16, &[u8])> = vec![(2, &head)];
    attributes.extend(bytes.map(|b| (10, b)));
    message(VERDICT, 0, queue, id, &attributes)
}
/// The id of a verdict with a replacement payload that the kernel refused.
/// Netlink reports errors even without NLM_F_ACK, quoting our header. Plain
/// verdicts are not retried: they cannot fail for a packet still held.
fn refused_replacement(one: &[u8]) -> Option<u32> {
    if u16_ne(one, 4) != NLMSG_ERROR.into() || one.len() < 36 {
        return None;
    }
    let error = u32_ne(one, 16) as i32;
    let quoted = (u32_ne(one, 20) as usize, u16_ne(one, 24), u32_ne(one, 28));
    match quoted {
        (len, kind, id) if error != 0 && kind == VERDICT.into() && len > PLAIN_VERDICT => Some(id),
        _ => None,
    }
}
/// The packet id of a message `parse` refused, if it can be read at all.
fn packet_id(mut b: &[u8]) -> Option<u32> {
    while b.len() >= 4 {
        let len = u16_ne(b, 0);
        if len < 4 {
            return None;
        }
        let value = &b[4..len.min(b.len())];
        if u16_ne(b, 2) & 0x3fff == 1 {
            return u32_be(value);
        }
        b = b.get(len.next_multiple_of(4)..).unwrap_or(&[]);
    }
    None
}
fn parse(mut b: &[u8]) -> Option<Packet<'_>> {
    let mut p = Packet {
        id: 0,
        outbound: false,
        uid: None,
        interface: 0,
        bytes: &[],
    };
    let mut known = false;
    while b.len() >= 4 {
        let len = u16_ne(b, 0);
        let value = b.get(4..len)?;
        match u16_ne(b, 2) & 0x3fff {
            1 => {
                p.id = u32_be(value)?;
                p.outbound = *value.get(6)? == 3; // NF_INET_LOCAL_OUT
                known = true;
            }
            5 | 6 => p.interface = u32_be(value)?,
            10 => p.bytes = value,
            16 => p.uid = u32_be(value),
            _ => (),
        }
        b = b.get(len.next_multiple_of(4)..).unwrap_or(&[]);
    }
    known.then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attribute(kind: u16, value: &[u8]) -> Vec<u8> {
        let mut b = ((value.len() + 4) as u16).to_ne_bytes().to_vec();
        b.extend_from_slice(&kind.to_ne_bytes());
        b.extend_from_slice(value);
        b.resize(b.len().next_multiple_of(4), 0);
        b
    }

    #[test]
    fn replacement_lengths_never_wrap() {
        assert_eq!(MAX_ATTRIBUTE, crate::native::root::MAX_REPLACEMENT);
        let fits = verdict(7, 1, true, Some(&vec![0x45; MAX_ATTRIBUTE])).unwrap();
        // NFQA_PAYLOAD starts after the header and the 12-byte verdict attribute.
        assert_eq!(u16_ne(&fits, 32), MAX_ATTRIBUTE + 4);
        assert_eq!(u32_ne(&fits, 0) as usize, fits.len());
        for n in MAX_ATTRIBUTE + 1..=65535 {
            assert!(verdict(7, 1, true, Some(&vec![0; n])).is_err(), "{n}");
        }
        let plain = verdict(7, 9, false, None).unwrap();
        assert_eq!(plain.len(), PLAIN_VERDICT);
        assert_eq!(u32_ne(&plain, 8), 9); // the id is the sequence number
    }

    /// NLMSG_ERROR quoting `request` (header only, as with NETLINK_CAP_ACK).
    fn refusal(error: i32, request: &[u8]) -> Vec<u8> {
        let mut b = vec![0; 16];
        b[0..4].copy_from_slice(&36u32.to_ne_bytes());
        b[4..6].copy_from_slice(&NLMSG_ERROR.to_ne_bytes());
        b.extend_from_slice(&error.to_ne_bytes());
        b.extend_from_slice(&request[..16]);
        b
    }

    #[test]
    fn a_refused_replacement_falls_back() {
        let replaced = verdict(7, 42, true, Some(&[0x45; 40])).unwrap();
        assert_eq!(refused_replacement(&refusal(-22, &replaced)), Some(42));
        // An acknowledgement is not a refusal.
        assert_eq!(refused_replacement(&refusal(0, &replaced)), None);
        // A refused plain verdict is not retried: no loop on ENOENT.
        let plain = verdict(7, 42, true, None).unwrap();
        assert_eq!(refused_replacement(&refusal(-2, &plain)), None);
        // Refused configuration is someone else's business.
        let config = message(CONFIG, 0, 7, 0, &[(5, &[0; 40])]).unwrap();
        assert_eq!(refused_replacement(&refusal(-95, &config)), None);
        // A packet message is not an error.
        assert_eq!(refused_replacement(&replaced), None);
    }

    #[test]
    fn malformed_packets_still_yield_their_id() {
        // A packet header shorter than the 7 bytes parse needs for the hook.
        let mut short = attribute(1, &[0, 0, 0, 5, 8, 0]);
        short.extend(attribute(10, &[0x45; 20]));
        assert!(parse(&short).is_none());
        assert_eq!(packet_id(&short), Some(5));
        // An attribute running past the end after the id.
        let mut cut = attribute(1, &[0, 0, 0, 6, 8, 0, 3]);
        cut.extend_from_slice(&200u16.to_ne_bytes());
        cut.extend_from_slice(&10u16.to_ne_bytes());
        assert!(parse(&cut).is_none());
        assert_eq!(packet_id(&cut), Some(6));
        // No id at all: nothing to settle.
        assert_eq!(packet_id(&attribute(10, &[0x45; 20])), None);
        assert_eq!(packet_id(&[3, 0, 1, 0]), None);
        // A well-formed packet parses.
        let mut good = attribute(1, &[0, 0, 0, 7, 8, 0, 3]);
        good.extend(attribute(10, &[0x45; 20]));
        let p = parse(&good).unwrap();
        assert_eq!((p.id, p.outbound, p.bytes.len()), (7, true, 20));
    }
}
