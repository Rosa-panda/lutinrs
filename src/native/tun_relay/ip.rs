use super::Key;
use std::{
    collections::{BTreeMap, HashMap},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::{Duration, Instant},
};

pub fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}
pub fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn sum(mut n: u64, b: &[u8]) -> u64 {
    let (words, remainder) = b.as_chunks::<2>();
    for &word in words {
        n += u16::from_be_bytes(word) as u64;
    }
    if let [last] = remainder {
        n += u64::from(*last) << 8;
    }
    n
}
pub fn checksum(mut n: u64, b: &[u8]) -> u16 {
    n = sum(n, b);
    while n >> 16 != 0 {
        n = (n & 65535) + (n >> 16)
    }
    !(n as u16)
}
pub fn pseudo(a: IpAddr, b: IpAddr, p: u8, len: usize) -> u64 {
    let n = len as u64 + p as u64;
    match (a, b) {
        (IpAddr::V4(a), IpAddr::V4(b)) => sum(sum(n, &a.octets()), &b.octets()),
        (IpAddr::V6(a), IpAddr::V6(b)) => sum(sum(n, &a.octets()), &b.octets()),
        _ => 0,
    }
}
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq)]
struct Fragment {
    src: IpAddr,
    dst: IpAddr,
    protocol: u8,
    id: u32,
}
#[derive(Clone, Copy)]
pub struct Ip<'a> {
    pub src: IpAddr,
    pub dst: IpAddr,
    pub protocol: u8,
    pub body: &'a [u8],
    fragment: Option<(u32, usize, bool)>,
}
impl<'a> Ip<'a> {
    pub fn parse(raw: &'a [u8]) -> Option<Self> {
        let (src, dst, mut protocol, mut body, mut fragment) = match raw.first()? >> 4 {
            4 if raw.len() >= 20 => {
                let h = usize::from(raw[0] & 15) * 4;
                let end = u16_at(raw, 2) as usize;
                if h < 20 || end != raw.len() || checksum(0, raw.get(..h)?) != 0 {
                    return None;
                }
                let f = u16_at(raw, 6);
                let fragment = (f & 0x3fff != 0).then_some((
                    u16_at(raw, 4) as u32,
                    (f as usize & 0x1fff) * 8,
                    f & 0x2000 != 0,
                ));
                (
                    IpAddr::V4(Ipv4Addr::from(u32_at(raw, 12))),
                    IpAddr::V4(Ipv4Addr::from(u32_at(raw, 16))),
                    raw[9],
                    &raw[h..],
                    fragment,
                )
            }
            6 if raw.len() >= 40 && raw.len() == 40 + usize::from(u16_at(raw, 4)) => (
                IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(&raw[8..24]).ok()?)),
                IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(&raw[24..40]).ok()?)),
                raw[6],
                &raw[40..],
                None,
            ),
            _ => return None,
        };
        if src.is_unspecified()
            || src.is_multicast()
            || dst.is_unspecified()
            || dst.is_multicast()
            || matches!(dst,IpAddr::V4(a) if a.is_broadcast())
            || matches!(dst,IpAddr::V6(a) if a.to_ipv4_mapped().is_some() || a.is_unicast_link_local())
        {
            return None;
        }
        if src.is_ipv6() {
            for _ in 0..8 {
                match protocol {
                    0 | 43 | 60 => {
                        let len = (usize::from(*body.get(1)?) + 1) * 8;
                        if protocol == 43 && *body.get(3)? != 0 {
                            return None;
                        }
                        protocol = body[0];
                        body = body.get(len..)?;
                    }
                    44 if body.len() >= 8 => {
                        let f = u16_at(body, 2);
                        if f & 6 != 0 {
                            return None;
                        }
                        fragment =
                            (f != 0).then_some((u32_at(body, 4), usize::from(f & !7), f & 1 != 0));
                        protocol = body[0];
                        body = &body[8..];
                        break;
                    }
                    _ => break,
                }
            }
        }
        Some(Self {
            src,
            dst,
            protocol,
            body,
            fragment,
        })
    }
    pub fn key(&self) -> Key {
        let b = self.body;
        let (s, d) = match self.protocol {
            6 | 17 if b.len() >= 4 => (u16_at(b, 0), u16_at(b, 2)),
            1 | 58 if b.len() >= 8 => (u16_at(b, 4), 0),
            _ => (0, 0),
        };
        Key {
            protocol: self.protocol,
            local: SocketAddr::new(self.src, s),
            remote: SocketAddr::new(self.dst, d),
        }
    }
    pub fn complete(&self) -> bool {
        self.fragment.is_none()
    }
    pub fn valid(&self) -> bool {
        let b = self.body;
        match self.protocol {
            6 if b.len() >= 20 => (),
            17 if b.len() >= 8 && u16_at(b, 4) as usize == b.len() => {
                if u16_at(b, 6) == 0 {
                    return self.src.is_ipv4();
                }
            }
            1 if self.src.is_ipv4() && b.len() >= 8 && b[..2] == [8, 0] => {
                return checksum(0, b) == 0
            }
            58 if self.src.is_ipv6() && b.len() >= 8 && b[..2] == [128, 0] => (),
            _ => return false,
        }
        checksum(pseudo(self.src, self.dst, self.protocol, b.len()), b) == 0
    }
}

struct Parts {
    at: Instant,
    chunks: BTreeMap<usize, Vec<u8>>,
    bytes: usize,
    end: Option<usize>,
    key: Option<Key>,
}
#[derive(Default)]
pub struct Fragments(HashMap<Fragment, Parts>);
impl Fragments {
    pub fn expire(&mut self, now: Instant) {
        self.0
            .retain(|_, p| now.duration_since(p.at) < Duration::from_secs(15));
    }
    /// At most 64 x 64 KiB plus bounded fragment descriptors. Any overlap
    /// invalidates the *entire* datagram, including overlaps with the last piece.
    pub fn add(&mut self, ip: Ip<'_>, now: Instant) -> (Option<Key>, Option<Vec<u8>>) {
        let Some((id, offset, more)) = ip.fragment else {
            return (None, None);
        };
        let f = Fragment {
            src: ip.src,
            dst: ip.dst,
            protocol: ip.protocol,
            id,
        };
        if self.0.len() >= 64 && !self.0.contains_key(&f) {
            return (None, None);
        }
        let p = self.0.entry(f).or_insert_with(|| Parts {
            at: now,
            chunks: BTreeMap::new(),
            bytes: 0,
            end: None,
            key: None,
        });
        let end = offset + ip.body.len();
        if ip.body.is_empty()
            || end > 65535 - usize::from(ip.src.is_ipv4()) * 20
            || (more && !ip.body.len().is_multiple_of(8))
            || p.chunks.len() >= 256
            || p.end.is_some_and(|n| end > n || !more)
            || (!more && p.chunks.range(end..).next().is_some())
            || p.chunks
                .range(..end)
                .next_back()
                .is_some_and(|(s, b)| *s + b.len() > offset)
        {
            self.0.remove(&f);
            return (None, None);
        }
        if offset == 0 {
            p.key = Some(ip.key())
        }
        if !more {
            p.end = Some(end)
        }
        p.bytes += ip.body.len();
        p.chunks.insert(offset, ip.body.to_vec());
        let key = p.key;
        if p.end != Some(p.bytes) {
            return (key, None);
        }
        let mut body = Vec::with_capacity(p.bytes);
        for v in p.chunks.values() {
            body.extend_from_slice(v)
        }
        self.0.remove(&f);
        (key, Some(body))
    }
}

/// Build the transport header and data first, then checksum the *whole*
/// datagram once, before splitting it into independently framed IP packets.
pub fn wrap(
    src: IpAddr,
    dst: IpAddr,
    proto: u8,
    body: &[u8],
    id: u32,
    frag: Option<(usize, bool)>,
) -> Vec<u8> {
    let h = if src.is_ipv4() {
        20
    } else if frag.is_some() {
        48
    } else {
        40
    };
    let mut out = Vec::with_capacity(h + body.len());
    out.resize(h, 0);
    let (offset, more) = frag.unwrap_or_default();
    match (src, dst) {
        (IpAddr::V4(a), IpAddr::V4(b)) => {
            out[0] = 0x45;
            out[2..4].copy_from_slice(&((h + body.len()) as u16).to_be_bytes());
            out[4..6].copy_from_slice(&(id as u16).to_be_bytes());
            let flags = if frag.is_none() {
                0x4000
            } else {
                (offset as u16 >> 3) | (u16::from(more) << 13)
            };
            out[6..8].copy_from_slice(&flags.to_be_bytes());
            out[8] = 64;
            out[9] = proto;
            out[12..16].copy_from_slice(&a.octets());
            out[16..20].copy_from_slice(&b.octets());
            let cs = checksum(0, &out);
            out[10..12].copy_from_slice(&cs.to_be_bytes());
        }
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            out[0] = 0x60;
            out[4..6].copy_from_slice(&((body.len() + h - 40) as u16).to_be_bytes());
            out[6] = if frag.is_some() { 44 } else { proto };
            out[7] = 64;
            out[8..24].copy_from_slice(&a.octets());
            out[24..40].copy_from_slice(&b.octets());
            if frag.is_some() {
                out[40] = proto;
                out[42..44].copy_from_slice(&((offset as u16) | u16::from(more)).to_be_bytes());
                out[44..48].copy_from_slice(&id.to_be_bytes())
            }
        }
        _ => return vec![],
    }
    out.extend_from_slice(body);
    out
}
pub fn seal(k: Key, b: &mut [u8]) {
    let pos = match k.protocol {
        6 => 16,
        17 => 6,
        _ => 2,
    };
    b[pos..pos + 2].fill(0);
    let n = if k.protocol == 1 {
        0
    } else {
        pseudo(k.remote.ip(), k.local.ip(), k.protocol, b.len())
    };
    let mut c = checksum(n, b);
    if c == 0 && k.protocol == 17 {
        c = 65535
    }
    b[pos..pos + 2].copy_from_slice(&c.to_be_bytes());
}
pub fn unreachable(k: Key, original: &[u8], err: &std::io::Error, mtu: usize) -> Vec<u8> {
    let v4 = k.local.is_ipv4();
    let (kind, code) = match (v4, err.raw_os_error()) {
        (true, Some(90)) => (3, 4),
        (false, Some(90)) => (2, 0),
        (true, Some(111)) => (3, 3),
        (false, Some(111)) => (1, 4),
        (true, Some(101)) => (3, 0),
        (false, Some(101)) => (1, 0),
        (true, Some(13 | 1)) => (3, 13),
        (false, Some(13 | 1)) => (1, 1),
        (true, _) => (3, 1),
        (false, _) => (1, 3),
    };
    let mut icmp = vec![kind, code, 0, 0, 0, 0, 0, 0];
    if err.raw_os_error() == Some(90) {
        icmp[4..8].copy_from_slice(&(mtu as u32).to_be_bytes())
    }
    let n = mtu
        .min(if v4 { 576 } else { 1280 })
        .saturating_sub(if v4 { 28 } else { 48 });
    icmp.extend_from_slice(&original[..original.len().min(n)]);
    let protocol = if v4 { 1 } else { 58 };
    seal(Key { protocol, ..k }, &mut icmp);
    wrap(k.remote.ip(), k.local.ip(), protocol, &icmp, 0, None)
}
