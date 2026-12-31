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
/// UTCTime for 1950 through 2049, GeneralizedTime otherwise (RFC 5280 4.1.2.5):
/// a two-digit year of 50 or more means 19YY to every reader.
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
    let clock = format!("{month:02}{day:02}{:02}{:02}{:02}Z", second / 3600, second / 60 % 60, second % 60);
    if (1950..2050).contains(&year) {
        tlv(0x17, &[format!("{:02}{clock}", year % 100).as_bytes()])
    } else {
        tlv(0x18, &[format!("{year:04}{clock}").as_bytes()])
    }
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

/// Whether the certificate was issued for this DNS name or IP address. Like
/// browsers, only the subject alternative names count, and `*` stands for the
/// whole leftmost label.
pub fn matches(certificate: &[u8], host: &str) -> bool {
    names(certificate).is_some_and(|names| {
        let host = host.trim_end_matches('.');
        let address = host.parse::<IpAddr>().ok();
        names.iter().any(|(tag, value)| match (tag, address) {
            (0x87, Some(IpAddr::V4(ip))) => *value == ip.octets(),
            (0x87, Some(IpAddr::V6(ip))) => *value == ip.octets(),
            (0x82, None) => std::str::from_utf8(value).is_ok_and(|name| {
                name.eq_ignore_ascii_case(host)
                    || name.strip_prefix("*.").is_some_and(|parent| {
                        parent.contains('.')
                            && host.split_once('.').is_some_and(|(_, rest)| rest.eq_ignore_ascii_case(parent))
                    })
            }),
            _ => false,
        })
    })
}
/// Tag and contents of each subject alternative name.
fn names(certificate: &[u8]) -> Option<Vec<(u8, &[u8])>> {
    let (_, inside, _) = split(certificate)?;
    let (_, mut rest, _) = split(inside)?;
    // The extensions are the last part of the body, tagged [3].
    let extensions = loop {
        let (whole, inside, next) = split(rest)?;
        if whole[0] == 0xa3 {
            break split(inside)?.1;
        }
        rest = next;
    };
    let mut rest = extensions;
    while !rest.is_empty() {
        let (_, extension, next) = split(rest)?;
        rest = next;
        let (_, oid, mut value) = split(extension)?;
        if oid != [0x55, 0x1d, 17] {
            continue;
        }
        if value.first() == Some(&1) {
            value = split(value)?.2;
        }
        let (_, sequence, _) = split(split(value)?.1)?;
        let mut names = Vec::new();
        let mut rest = sequence;
        while !rest.is_empty() {
            let (whole, name, next) = split(rest)?;
            names.push((whole[0], name));
            rest = next;
        }
        return Some(names);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn server_names() {
        let spki = sequence(&[&[7; 91]]);
        let ca = signed(&authority("Test CA", &spki, [9; 16], 1_798_588_800), &[1; 70]);
        let issue = |host| signed(&server(&Issuer::read(&ca).unwrap(), host, &spki, [1; 16], 1_798_588_800), &[1; 70]);
        assert!(matches(&issue("a.example.com"), "A.example.com."));
        assert!(!matches(&issue("a.example.com"), "b.example.com"));
        let wild = issue("*.example.com");
        assert!(matches(&wild, "b.example.com"));
        assert!(!matches(&wild, "example.com") && !matches(&wild, "a.b.example.com"));
        assert!(matches(&issue("192.0.2.1"), "192.0.2.1") && !matches(&issue("192.0.2.1"), "192.0.2.2"));
        assert!(!matches(&ca, "Test CA"));
    }
    #[test]
    fn dates_and_issuer_round_trip() {
        assert_eq!(&time(951_782_400)[2..], b"000229000000Z");
        assert_eq!(&time(1_798_588_800)[2..], b"261230000000Z");
        // The last UTCTime second, then GeneralizedTime from 2050 on.
        assert_eq!(time(2_524_607_999), [&[0x17, 13][..], b"491231235959Z"].concat());
        assert_eq!(time(2_524_608_000), [&[0x18, 15][..], b"20500101000000Z"].concat());
        // A CA made in 2041 for ten years ends in 2050, not 1950.
        let ca = authority("Test CA", &sequence(&[&[7; 91]]), [9; 16], 2_240_611_200);
        let validity = [time(2_240_611_200 - DAY), time(2_240_611_200 + 3650 * DAY)].concat();
        assert!(ca.windows(validity.len()).any(|w| w == validity));
        assert_eq!(&time(2_240_611_200 + 3650 * DAY)[2..], b"20501230000000Z");
        let spki = sequence(&[&[7; 91]]);
        let tbs = authority("Test CA", &spki, [9; 16], 1_798_588_800);
        let cert = signed(&tbs, &[1; 70]);
        let issuer = Issuer::read(&cert).unwrap();
        assert_eq!(issuer.name, name("Test CA"));
        assert_eq!(issuer.spki, spki);
    }
}
