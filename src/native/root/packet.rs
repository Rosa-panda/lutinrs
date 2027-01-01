use super::super::tun_relay::{checksum, pseudo, u16_at};
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

/// Recompute the lengths and checksums of an edited IPv4 or IPv6 packet: IP
/// header, TCP, UDP, ICMP and ICMPv6. Other protocols keep their payload as is,
/// and so do fragments, whose checksum covers bytes that are not here.
pub fn seal_packet(b: &mut [u8]) -> io::Result<()> {
    let bad = || io::Error::new(io::ErrorKind::InvalidInput, "not a complete IP packet");
    if b.len() > 65535 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the packet is larger than 65535 bytes",
        ));
    }
    let total = b.len();
    let (src, dst, protocol, at): (IpAddr, IpAddr, u8, usize) =
        match b.first().ok_or_else(bad)? >> 4 {
            4 if total >= 20 => {
                let h = usize::from(b[0] & 15) * 4;
                if h < 20 || h > total {
                    return Err(bad());
                }
                b[2..4].copy_from_slice(&(total as u16).to_be_bytes());
                b[10..12].fill(0);
                let sum = checksum(0, &b[..h]);
                b[10..12].copy_from_slice(&sum.to_be_bytes());
                if u16_at(b, 6) & 0x3fff != 0 {
                    return Ok(());
                }
                let ip = |at: usize| Ipv4Addr::new(b[at], b[at + 1], b[at + 2], b[at + 3]).into();
                (ip(12), ip(16), b[9], h)
            }
            6 if total >= 40 => {
                b[4..6].copy_from_slice(&((total - 40) as u16).to_be_bytes());
                let (mut next, mut at) = (b[6], 40);
                while matches!(next, 0 | 43 | 60) {
                    let head = b.get(at..at + 8).ok_or_else(bad)?;
                    if next == 43 && head[3] != 0 {
                        return Ok(()); // the checksum uses the final destination
                    }
                    next = head[0];
                    at += (usize::from(head[1]) + 1) * 8;
                }
                let ip = |at: usize| {
                    let mut a = [0; 16];
                    a.copy_from_slice(&b[at..at + 16]);
                    Ipv6Addr::from(a).into()
                };
                (ip(8), ip(24), next, at)
            }
            _ => return Err(bad()),
        };
    let body = b.get_mut(at..).ok_or_else(bad)?;
    let (pos, min) = match protocol {
        6 => (16, 20),
        17 => (6, 8),
        1 | 58 => (2, 4),
        _ => return Ok(()),
    };
    if body.len() < min {
        return Err(bad());
    }
    if protocol == 17 {
        let n = body.len() as u16;
        body[4..6].copy_from_slice(&n.to_be_bytes());
    }
    body[pos..pos + 2].fill(0);
    let start = if protocol == 1 {
        0
    } else {
        pseudo(src, dst, protocol, body.len())
    };
    let mut sum = checksum(start, body);
    if sum == 0 && protocol == 17 {
        sum = 0xffff;
    }
    body[pos..pos + 2].copy_from_slice(&sum.to_be_bytes());
    Ok(())
}
