//! The few DER structures needed to issue a certificate. Signing happens on the
//! platform; this only lays out bytes.
use std::net::IpAddr;

const ECDSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, 2];
const COMMON_NAME: &[u8] = &[0x55, 4, 3];
const ORGANIZATION: &[u8] = &[0x55, 4, 10];
const DAY: i64 = 86400;

fn tlv(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let size: usize = parts.iter().map(|p| p.len()).sum();
    let mut out = vec![tag];
    if size < 128 {
        out.push(size as u8);
    } else {
        let bytes = size.to_be_bytes();
        let skip = size.leading_zeros() as usize / 8;
        out.push(0x80 | (bytes.len() - skip) as u8);
        out.extend_from_slice(&bytes[skip..]);
    }
    parts.iter().for_each(|p| out.extend_from_slice(p));
    out
}
fn sequence(parts: &[&[u8]]) -> Vec<u8> {
    tlv(0x30, parts)
}
fn algorithm() -> Vec<u8> {
    sequence(&[&tlv(6, &[ECDSA_SHA256])])
}
fn name(common: &str) -> Vec<u8> {
    let part = |oid: &[u8], text: &str| {
        tlv(0x31, &[&sequence(&[&tlv(6, &[oid]), &tlv(0x0c, &[text.as_bytes()])])])
    };
    sequence(&[&part(ORGANIZATION, "LutinRS"), &part(COMMON_NAME, common)])
}
/// UTCTime, valid through 2049.
fn time(unix: i64) -> Vec<u8> {
    let days = unix.div_euclid(DAY);
    let second = unix.rem_euclid(DAY);
    // Civil date from days, proleptic Gregorian, era of 400 years.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let text = format!(
        "{:02}{month:02}{day:02}{:02}{:02}{:02}Z",
        year % 100,
        second / 3600,
        second / 60 % 60,
        second % 60
    );
    tlv(0x17, &[text.as_bytes()])
}
fn extension(oid: &[u8], critical: bool, value: &[u8]) -> Vec<u8> {
    let critical: &[u8] = if critical { &[1, 1, 0xff] } else { &[] };
    sequence(&[&tlv(6, &[&[0x55, 0x1d], oid]), critical, &tlv(4, &[value])])
}
/// Any stable, unique value will do: part of the public point.
fn key_id(spki: &[u8]) -> &[u8] {
    let point = &spki[spki.len().saturating_sub(64)..];
    &point[..point.len().min(20)]
}

/// Contents to be signed. `serial` must be random.
fn body(issuer: &[u8], subject: &[u8], spki: &[u8], serial: [u8; 16], from: i64, days: i64, extensions: &[Vec<u8>]) -> Vec<u8> {
    let mut serial = serial;
    // Positive and without a redundant leading zero.
    serial[0] = serial[0] & 0x7f | 0x40;
    let extensions: Vec<&[u8]> = extensions.iter().map(Vec::as_slice).collect();
    sequence(&[
        &tlv(0xa0, &[&tlv(2, &[&[2]])]),
        &tlv(2, &[&serial]),
        &algorithm(),
        issuer,
        &sequence(&[&time(from - DAY), &time(from + days * DAY)]),
        subject,
        spki,
        &tlv(0xa3, &[&sequence(&extensions)]),
    ])
}
pub fn authority(common: &str, spki: &[u8], serial: [u8; 16], now: i64) -> Vec<u8> {
    let who = name(common);
    let extensions = [
        extension(&[19], true, &sequence(&[&[1, 1, 0xff]])),
        extension(&[15], true, &[3, 2, 1, 0x06]),
        extension(&[14], false, &tlv(4, &[key_id(spki)])),
    ];
    body(&who, &who, spki, serial, now, 3650, &extensions)
}
pub fn server(issuer: &Issuer<'_>, host: &str, spki: &[u8], serial: [u8; 16], now: i64) -> Vec<u8> {
    let san = match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => tlv(0x87, &[&ip.octets()]),
        Ok(IpAddr::V6(ip)) => tlv(0x87, &[&ip.octets()]),
        Err(_) => tlv(0x82, &[host.as_bytes()]),
    };
    // Common names are limited to 64 characters; clients read the SAN anyway.
    let subject = name(if host.len() <= 64 { host } else { "server" });
    let extensions = [
        extension(&[19], true, &sequence(&[])),
        extension(&[15], true, &[3, 2, 7, 0x80]),
        extension(&[37], false, &sequence(&[&tlv(6, &[&[0x2b, 6, 1, 5, 5, 7, 3, 1]])])),
        extension(&[17], false, &sequence(&[&san])),
        extension(&[35], false, &sequence(&[&tlv(0x80, &[key_id(issuer.spki)])])),
    ];
    body(issuer.name, &subject, spki, serial, now, 365, &extensions)
}
pub fn signed(body: &[u8], signature: &[u8]) -> Vec<u8> {
    sequence(&[body, &algorithm(), &tlv(3, &[&[0], signature])])
}

/// What a certificate says about its own subject.
pub struct Issuer<'a> {
    pub name: &'a [u8],
    pub spki: &'a [u8],
}
/// One element: the whole of it, its contents and what follows.
fn split(data: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let first = *data.get(1)? as usize;
    let (head, size) = if first < 128 {
        (2, first)
    } else {
        let count = first & 127;
        if count == 0 || count > 4 {
            return None;
        }
        let size = data.get(2..2 + count)?.iter().fold(0usize, |n, b| n << 8 | *b as usize);
        (2 + count, size)
    };
    let end = head.checked_add(size)?;
    Some((data.get(..end)?, data.get(head..end)?, data.get(end..)?))
}
impl<'a> Issuer<'a> {
    pub fn read(certificate: &'a [u8]) -> Option<Self> {
        let (_, inside, _) = split(certificate)?;
        let (_, mut rest, _) = split(inside)?;
        // Version, serial, algorithm, issuer, validity.
        for _ in 0..5 {
            rest = split(rest)?.2;
        }
        let (name, _, rest) = split(rest)?;
        let (spki, ..) = split(rest)?;
        Some(Self { name, spki })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates_and_issuer_round_trip() {
        assert_eq!(&time(951_782_400)[2..], b"000229000000Z");
        assert_eq!(&time(1_798_588_800)[2..], b"261230000000Z");
        let spki = sequence(&[&[7; 91]]);
        let tbs = authority("Test CA", &spki, [9; 16], 1_798_588_800);
        let cert = signed(&tbs, &[1; 70]);
        let issuer = Issuer::read(&cert).unwrap();
        assert_eq!(issuer.name, name("Test CA"));
        assert_eq!(issuer.spki, spki);
    }
}
