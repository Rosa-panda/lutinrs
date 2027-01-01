//! App <-> helper framing: little-endian length, tag, fields. Both ends come
//! from the same APK, but every read is still bounds-checked.
use super::{Direction, FirewallAction, FirewallRule, IpProtocol, PacketMatch};
use std::{
    io,
    net::IpAddr,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::SyncSender,
    },
};

pub const HELLO: &[u8; 8] = b"LRSROOT1";
pub const MAX: usize = 1024 * 1024;
/// Byte budget of each event queue (helper output, app-side capture and
/// interception), next to their entry counts. Past it, frames count as lost
/// and held packets are settled by their timeout default.
pub const QUEUE_BYTES: usize = 32 * 1024 * 1024;
// Requests: sequence number first, answered by REPLY.
pub const CAPTURE: u8 = 1;
pub const CAPTURE_STOP: u8 = 2;
pub const SEND_IP: u8 = 3;
pub const SEND_FRAME: u8 = 4;
pub const FIREWALL: u8 = 5;
pub const QUEUE: u8 = 6;
pub const QUEUE_STOP: u8 = 7;
/// No reply: queue generation, packet id, kind, bytes.
pub const VERDICT: u8 = 8;
// Events.
pub const REPLY: u8 = 100;
pub const FRAME: u8 = 101;
pub const QUEUED: u8 = 102;

pub struct Writer(Vec<u8>);
impl Writer {
    pub fn new(tag: u8) -> Self {
        Self(vec![0, 0, 0, 0, tag])
    }
    pub fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    pub fn u32(mut self, v: u32) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn u64(mut self, v: u64) -> Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub fn bytes(mut self, v: &[u8]) -> Self {
        self = self.u32(v.len() as u32);
        self.0.extend_from_slice(v);
        self
    }
    pub fn matching(mut self, m: &PacketMatch) -> Self {
        let ports = |p: &Option<std::ops::RangeInclusive<u16>>| {
            p.as_ref()
                .map_or(0, |p| u32::from(*p.start()) << 16 | u32::from(*p.end()))
        };
        let flags = u8::from(m.uid.is_some())
            | u8::from(m.remote_ports.is_some()) << 1
            | u8::from(m.local_ports.is_some()) << 2;
        self = self
            .u8(m.direction as u8)
            .u8(flags)
            .u32(m.uid.unwrap_or(0))
            .u8(m.protocol.map_or(0, |p| p as u8))
            .u32(ports(&m.remote_ports))
            .u32(ports(&m.local_ports));
        self = match m.remote {
            None => self.bytes(&[]).u8(0),
            Some((IpAddr::V4(a), n)) => self.bytes(&a.octets()).u8(n),
            Some((IpAddr::V6(a), n)) => self.bytes(&a.octets()).u8(n),
        };
        self.bytes(m.interface.as_deref().unwrap_or("").as_bytes())
    }
    pub fn rule(self, r: &FirewallRule) -> Self {
        self.matching(&r.matching).u8(r.action as u8)
    }
    pub fn done(mut self) -> Vec<u8> {
        let n = (self.0.len() - 4) as u32;
        self.0[..4].copy_from_slice(&n.to_le_bytes());
        self.0
    }
}
pub struct Reader<'a>(pub &'a [u8]);
fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed message from the root helper")
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let v = self.0.get(..n).ok_or_else(bad)?;
        self.0 = &self.0[n..];
        Ok(v)
    }
    pub fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u32(&mut self) -> io::Result<u32> {
        self.take(4)?
            .try_into()
            .map(u32::from_le_bytes)
            .map_err(|_| bad())
    }
    pub fn u64(&mut self) -> io::Result<u64> {
        self.take(8)?
            .try_into()
            .map(u64::from_le_bytes)
            .map_err(|_| bad())
    }
    pub fn bytes(&mut self) -> io::Result<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    pub fn text(&mut self) -> io::Result<&'a str> {
        std::str::from_utf8(self.bytes()?).map_err(|_| bad())
    }
    pub fn matching(&mut self) -> io::Result<PacketMatch> {
        let direction = direction(self.u8()?)?;
        let flags = self.u8()?;
        let uid = self.u32()?;
        let protocol = match self.u8()? {
            0 => None,
            1 => Some(IpProtocol::Tcp),
            2 => Some(IpProtocol::Udp),
            3 => Some(IpProtocol::Icmp),
            _ => return Err(bad()),
        };
        let mut ports = |bit: u8| {
            let v = self.u32()?;
            io::Result::Ok((flags & bit != 0).then_some((v >> 16) as u16..=v as u16))
        };
        let (remote_ports, local_ports) = (ports(2)?, ports(4)?);
        let address = self.bytes()?;
        let prefix = self.u8()?;
        let remote = match address.len() {
            0 => None,
            4 => Some(IpAddr::from(
                <[u8; 4]>::try_from(address).map_err(|_| bad())?,
            )),
            16 => Some(IpAddr::from(
                <[u8; 16]>::try_from(address).map_err(|_| bad())?,
            )),
            _ => return Err(bad()),
        };
        let interface = Some(self.text()?)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let m = PacketMatch {
            direction,
            uid: (flags & 1 != 0).then_some(uid),
            protocol,
            remote: remote.map(|a| (a, prefix)),
            remote_ports,
            local_ports,
            interface,
        };
        // The helper builds iptables input from this; never trust the sender.
        m.check()?;
        Ok(m)
    }
    pub fn rule(&mut self) -> io::Result<FirewallRule> {
        let matching = self.matching()?;
        let action = match self.u8()? {
            1 => FirewallAction::Allow,
            2 => FirewallAction::Drop,
            3 => FirewallAction::Reject,
            _ => return Err(bad()),
        };
        Ok(FirewallRule { matching, action })
    }
}
pub fn direction(v: u8) -> io::Result<Direction> {
    match v {
        0 => Ok(Direction::Outbound),
        1 => Ok(Direction::Inbound),
        _ => Err(bad()),
    }
}
/// Queue `item` of `n` bytes unless the entry count or `QUEUE_BYTES` is used
/// up. The consumer subtracts `n` from `queued` when it takes the item.
pub fn offer<T>(tx: &SyncSender<T>, queued: &AtomicUsize, n: usize, item: T) -> bool {
    if queued.fetch_add(n, Ordering::AcqRel) + n > QUEUE_BYTES {
        queued.fetch_sub(n, Ordering::AcqRel);
        return false;
    }
    if tx.try_send(item).is_err() {
        queued.fetch_sub(n, Ordering::AcqRel);
        return false;
    }
    true
}
/// Bytes read from the pipe, cut into messages. Messages are handed out by
/// moving a cursor; consumed bytes are dropped once per `extend`, so a read
/// holding thousands of small messages costs linear time, not quadratic.
#[derive(Default)]
pub struct Inbox {
    data: Vec<u8>,
    at: usize,
}
impl Inbox {
    pub fn extend(&mut self, bytes: &[u8]) {
        if self.at > 0 {
            self.data.drain(..self.at);
            self.at = 0;
        }
        self.data.extend_from_slice(bytes);
    }
    /// The next complete message without its length prefix, if one is here.
    pub fn take(&mut self) -> io::Result<Option<&[u8]>> {
        let rest = &self.data[self.at..];
        let Some(head) = rest.get(..4) else {
            return Ok(None);
        };
        let n = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if n == 0 || n > MAX {
            return Err(bad());
        }
        if rest.len() < 4 + n {
            return Ok(None);
        }
        let start = self.at + 4;
        self.at = start + n;
        Ok(Some(&self.data[start..start + n]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_cuts_messages_across_reads() {
        let a = Writer::new(REPLY).u32(7).u8(0).u32(0).bytes(&[]).done();
        let b = Writer::new(FRAME).bytes(&[1, 2, 3]).done();
        let mut stream = a.clone();
        stream.extend_from_slice(&b);
        let mut inbox = Inbox::default();
        // Feed byte by byte: no message may appear before it is complete.
        let mut got = Vec::new();
        for byte in &stream {
            inbox.extend(std::slice::from_ref(byte));
            while let Some(m) = inbox.take().unwrap() {
                got.push(m.to_vec());
            }
        }
        assert_eq!(got, vec![a[4..].to_vec(), b[4..].to_vec()]);
        assert!(inbox.take().unwrap().is_none());
    }

    #[test]
    fn inbox_rejects_bad_lengths() {
        let mut inbox = Inbox::default();
        inbox.extend(&0u32.to_le_bytes());
        assert!(inbox.take().is_err());
        let mut inbox = Inbox::default();
        inbox.extend(&((MAX + 1) as u32).to_le_bytes());
        assert!(inbox.take().is_err());
    }

    #[test]
    fn inbox_is_linear_for_many_small_messages() {
        // 64k messages in one read: the old split copied the tail each time.
        let one = Writer::new(VERDICT).u32(1).u32(2).u8(0).bytes(&[]).done();
        let mut stream = Vec::new();
        for _ in 0..65536 {
            stream.extend_from_slice(&one);
        }
        let mut inbox = Inbox::default();
        inbox.extend(&stream);
        let mut count = 0;
        while let Some(m) = inbox.take().unwrap() {
            assert_eq!(m, &one[4..]);
            count += 1;
        }
        assert_eq!(count, 65536);
        // The consumed bytes are released on the next read.
        inbox.extend(&one[..2]);
        assert_eq!(inbox.data.len(), 2);
    }

    #[test]
    fn matching_round_trips_and_is_checked() {
        let m = PacketMatch::outbound()
            .uid(10123)
            .protocol(IpProtocol::Tcp)
            .network("10.0.0.0".parse().unwrap(), 8)
            .remote_ports(443..=443)
            .interface("wlan0");
        let bytes = Writer::new(FIREWALL)
            .rule(&FirewallRule::new(m, FirewallAction::Reject))
            .done();
        let mut r = Reader(&bytes[5..]);
        let rule = r.rule().unwrap();
        assert_eq!(rule.action, FirewallAction::Reject);
        assert_eq!(rule.matching.uid, Some(10123));
        assert_eq!(rule.matching.remote_ports, Some(443..=443));
        assert_eq!(rule.matching.interface.as_deref(), Some("wlan0"));
        // An interface name that could inject iptables options is refused.
        let evil = PacketMatch::outbound().interface("-j ACCEPT");
        let bytes = Writer::new(FIREWALL).matching(&evil).done();
        assert!(Reader(&bytes[5..]).matching().is_err());
    }
}
