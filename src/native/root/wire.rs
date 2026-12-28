//! App <-> helper framing: little-endian length, tag, fields. Both ends come
//! from the same APK, but every read is still bounds-checked.
use super::{Direction, FirewallAction, FirewallRule, IpProtocol, PacketMatch};
use std::{io, net::IpAddr};

pub const HELLO: &[u8; 8] = b"LRSROOT1";
pub const MAX: usize = 1024 * 1024;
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
    io::Error::new(io::ErrorKind::InvalidData, "root 助手消息格式错误")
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
/// Pop one complete message off the front of `buffer`.
pub fn split(buffer: &mut Vec<u8>) -> io::Result<Option<Vec<u8>>> {
    let Some(head) = buffer.get(..4) else {
        return Ok(None);
    };
    let n = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
    if n == 0 || n > MAX {
        return Err(bad());
    }
    if buffer.len() < 4 + n {
        return Ok(None);
    }
    let rest = buffer.split_off(4 + n);
    let mut message = std::mem::replace(buffer, rest);
    message.drain(..4);
    Ok(Some(message))
}
