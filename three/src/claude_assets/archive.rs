//! Shared byte-container helpers for the Claude asset slice: raw DEFLATE,
//! zlib and gzip inflate, CRC-32/Adler-32, a bounded ZIP reader (stored and
//! deflated entries) and a stored-only ZIP writer. These replace the
//! r188 `fflate` calls (`unzipSync`, `gunzipSync`, `unzlibSync`, `zipSync`
//! with level 0) used by 3MFLoader, AMFLoader, KMZLoader, NRRDLoader,
//! VTKLoader, USDZLoader and USDZExporter. No third-party dependency.
use std::collections::BTreeMap;
use std::fmt;

/// Upper bound on any single inflated payload (256 MiB).
pub const MAX_INFLATED: usize = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 65_535;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveError {
    Truncated,
    Malformed(&'static str),
    Limit,
    Unsupported(&'static str),
    Checksum,
}
impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "archive error: {self:?}")
    }
}
impl std::error::Error for ArchiveError {}

struct Bits<'a> {
    bytes: &'a [u8],
    pos: usize,
    bit: u32,
    nbits: u32,
}
impl<'a> Bits<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pos: 0,
            bit: 0,
            nbits: 0,
        }
    }
    fn need(&mut self, n: u32) -> Result<(), ArchiveError> {
        while self.nbits < n {
            let b = *self.bytes.get(self.pos).ok_or(ArchiveError::Truncated)?;
            self.pos += 1;
            self.bit |= u32::from(b) << self.nbits;
            self.nbits += 8;
        }
        Ok(())
    }
    fn read(&mut self, n: u32) -> Result<u32, ArchiveError> {
        if n == 0 {
            return Ok(0);
        }
        self.need(n)?;
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.nbits -= n;
        Ok(v)
    }
    fn align(&mut self) {
        let drop = self.nbits % 8;
        self.bit >>= drop;
        self.nbits -= drop;
    }
    /// Byte offset of the first byte not yet consumed (after alignment).
    fn byte_pos(&self) -> usize {
        self.pos - (self.nbits / 8) as usize
    }
}

struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}
impl Huffman {
    fn new(lengths: &[u8]) -> Result<Self, ArchiveError> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut left: i32 = 1;
        for &c in &counts[1..] {
            left <<= 1;
            left -= i32::from(c);
            if left < 0 {
                return Err(ArchiveError::Malformed("over-subscribed Huffman code"));
            }
        }
        let mut offs = [0u16; 16];
        for i in 1..15 {
            offs[i + 1] = offs[i] + counts[i];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }
    fn decode(&self, bits: &mut Bits<'_>) -> Result<u16, ArchiveError> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.read(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                return self
                    .symbols
                    .get((index + code - first) as usize)
                    .copied()
                    .ok_or(ArchiveError::Malformed("Huffman symbol"));
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err(ArchiveError::Malformed("Huffman code"))
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn fixed() -> Result<(Huffman, Huffman), ArchiveError> {
    let mut l = [0u8; 288];
    l[..144].fill(8);
    l[144..256].fill(9);
    l[256..280].fill(7);
    l[280..].fill(8);
    Ok((Huffman::new(&l)?, Huffman::new(&[5u8; 30])?))
}

fn dynamic(bits: &mut Bits<'_>) -> Result<(Huffman, Huffman), ArchiveError> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let hlit = bits.read(5)? as usize + 257;
    let hdist = bits.read(5)? as usize + 1;
    let hclen = bits.read(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err(ArchiveError::Malformed("dynamic table size"));
    }
    let mut cl = [0u8; 19];
    for &o in ORDER.iter().take(hclen) {
        cl[o] = bits.read(3)? as u8;
    }
    let ch = Huffman::new(&cl)?;
    let mut lens = Vec::with_capacity(hlit + hdist);
    while lens.len() < hlit + hdist {
        let sym = ch.decode(bits)?;
        match sym {
            0..=15 => lens.push(sym as u8),
            16 => {
                let prev = *lens
                    .last()
                    .ok_or(ArchiveError::Malformed("repeat without length"))?;
                let n = bits.read(2)? as usize + 3;
                lens.extend(std::iter::repeat_n(prev, n));
            }
            17 => {
                let n = bits.read(3)? as usize + 3;
                lens.extend(std::iter::repeat_n(0, n));
            }
            18 => {
                let n = bits.read(7)? as usize + 11;
                lens.extend(std::iter::repeat_n(0, n));
            }
            _ => return Err(ArchiveError::Malformed("code length symbol")),
        }
    }
    if lens.len() != hlit + hdist || lens[256] == 0 {
        return Err(ArchiveError::Malformed("code lengths"));
    }
    Ok((Huffman::new(&lens[..hlit])?, Huffman::new(&lens[hlit..])?))
}

/// Inflate a raw DEFLATE stream (RFC 1951). Returns the output and the
/// number of input bytes consumed.
pub fn inflate_raw(input: &[u8], limit: usize) -> Result<(Vec<u8>, usize), ArchiveError> {
    let limit = limit.min(MAX_INFLATED);
    let mut bits = Bits::new(input);
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.read(1)? == 1;
        match bits.read(2)? {
            0 => {
                bits.align();
                let len = bits.read(16)? as usize;
                let nlen = bits.read(16)? as usize;
                if len ^ 0xffff != nlen {
                    return Err(ArchiveError::Malformed("stored block length"));
                }
                if out.len() + len > limit {
                    return Err(ArchiveError::Limit);
                }
                let start = bits.byte_pos();
                let chunk = input
                    .get(start..start + len)
                    .ok_or(ArchiveError::Truncated)?;
                out.extend_from_slice(chunk);
                bits = Bits {
                    bytes: input,
                    pos: start + len,
                    bit: 0,
                    nbits: 0,
                };
            }
            t @ (1 | 2) => {
                let (lit, dist) = if t == 1 {
                    fixed()?
                } else {
                    dynamic(&mut bits)?
                };
                loop {
                    let sym = lit.decode(&mut bits)? as usize;
                    if sym < 256 {
                        if out.len() >= limit {
                            return Err(ArchiveError::Limit);
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let i = sym - 257;
                        if i >= 29 {
                            return Err(ArchiveError::Malformed("length symbol"));
                        }
                        let len =
                            LEN_BASE[i] as usize + bits.read(u32::from(LEN_EXTRA[i]))? as usize;
                        let d = dist.decode(&mut bits)? as usize;
                        if d >= 30 {
                            return Err(ArchiveError::Malformed("distance symbol"));
                        }
                        let distance =
                            DIST_BASE[d] as usize + bits.read(u32::from(DIST_EXTRA[d]))? as usize;
                        if distance > out.len() {
                            return Err(ArchiveError::Malformed("distance too far back"));
                        }
                        if out.len() + len > limit {
                            return Err(ArchiveError::Limit);
                        }
                        let start = out.len() - distance;
                        for k in 0..len {
                            let b = out[start + k];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err(ArchiveError::Malformed("block type")),
        }
        if last {
            break;
        }
    }
    bits.align();
    Ok((out, bits.byte_pos()))
}

pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += u32::from(x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (i, v) in t.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *v = c;
    }
    t
}

pub fn crc32(data: &[u8]) -> u32 {
    let t = crc_table();
    let mut c = 0xffff_ffffu32;
    for &b in data {
        c = t[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8);
    }
    c ^ 0xffff_ffff
}

/// `fflate.unzlibSync`: zlib wrapper (RFC 1950) with Adler-32 check.
pub fn unzlib(input: &[u8], limit: usize) -> Result<Vec<u8>, ArchiveError> {
    if input.len() < 6 {
        return Err(ArchiveError::Truncated);
    }
    let (cmf, flg) = (input[0], input[1]);
    if cmf & 0x0f != 8 || (u16::from(cmf) << 8 | u16::from(flg)) % 31 != 0 {
        return Err(ArchiveError::Malformed("zlib header"));
    }
    if flg & 0x20 != 0 {
        return Err(ArchiveError::Unsupported("zlib preset dictionary"));
    }
    let (out, used) = inflate_raw(&input[2..], limit)?;
    let at = 2 + used;
    let tail = input.get(at..at + 4).ok_or(ArchiveError::Truncated)?;
    if u32::from_be_bytes([tail[0], tail[1], tail[2], tail[3]]) != adler32(&out) {
        return Err(ArchiveError::Checksum);
    }
    Ok(out)
}

/// `fflate.gunzipSync`: single-member gzip (RFC 1952) with CRC-32 check.
pub fn gunzip(input: &[u8], limit: usize) -> Result<Vec<u8>, ArchiveError> {
    if input.len() < 18 || input[0] != 0x1f || input[1] != 0x8b || input[2] != 8 {
        return Err(ArchiveError::Malformed("gzip header"));
    }
    let flags = input[3];
    let mut at = 10usize;
    if flags & 4 != 0 {
        let x = input.get(at..at + 2).ok_or(ArchiveError::Truncated)?;
        at += 2 + usize::from(u16::from_le_bytes([x[0], x[1]]));
    }
    for bit in [8u8, 16] {
        if flags & bit != 0 {
            let n = input
                .get(at..)
                .ok_or(ArchiveError::Truncated)?
                .iter()
                .position(|&b| b == 0)
                .ok_or(ArchiveError::Truncated)?;
            at += n + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let body = input.get(at..).ok_or(ArchiveError::Truncated)?;
    let (out, used) = inflate_raw(body, limit)?;
    let tail = body.get(used..used + 8).ok_or(ArchiveError::Truncated)?;
    let crc = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]);
    let size = u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]);
    if crc != crc32(&out) || size != out.len() as u32 {
        return Err(ArchiveError::Checksum);
    }
    Ok(out)
}

fn le16(b: &[u8], at: usize) -> Result<u16, ArchiveError> {
    let s = b.get(at..at + 2).ok_or(ArchiveError::Truncated)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}
fn le32(b: &[u8], at: usize) -> Result<u32, ArchiveError> {
    let s = b.get(at..at + 4).ok_or(ArchiveError::Truncated)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Result of `fflate.unzipSync`: entry name to uncompressed bytes, in
/// archive order of names (sorted map, as JS object key order does not
/// matter to any r188 caller).
pub type ZipEntries = BTreeMap<String, Vec<u8>>;

/// `fflate.unzipSync` for stored (0) and deflated (8) entries, read from
/// the central directory. Directory entries are skipped. Zip64, encrypted
/// and multi-disk archives are unsupported.
pub fn unzip(input: &[u8], limit: usize) -> Result<ZipEntries, ArchiveError> {
    let limit = limit.min(MAX_INFLATED);
    if input.len() < 22 {
        return Err(ArchiveError::Truncated);
    }
    let search_start = input.len().saturating_sub(22 + 65_535);
    let eocd = (search_start..=input.len() - 22)
        .rev()
        .find(|&i| input[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or(ArchiveError::Malformed("no end of central directory"))?;
    let count = usize::from(le16(input, eocd + 10)?);
    let mut at = le32(input, eocd + 16)? as usize;
    if count > MAX_ENTRIES {
        return Err(ArchiveError::Limit);
    }
    let mut total = 0usize;
    let mut out = ZipEntries::new();
    for _ in 0..count {
        if le32(input, at)? != 0x0201_4b50 {
            return Err(ArchiveError::Malformed("central directory entry"));
        }
        let flags = le16(input, at + 8)?;
        let method = le16(input, at + 10)?;
        let crc = le32(input, at + 16)?;
        let csize = le32(input, at + 20)? as usize;
        let usize_ = le32(input, at + 24)? as usize;
        let nlen = usize::from(le16(input, at + 28)?);
        let elen = usize::from(le16(input, at + 30)?);
        let clen = usize::from(le16(input, at + 32)?);
        let local = le32(input, at + 42)? as usize;
        let name_bytes = input
            .get(at + 46..at + 46 + nlen)
            .ok_or(ArchiveError::Truncated)?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        at += 46 + nlen + elen + clen;
        if flags & 1 != 0 {
            return Err(ArchiveError::Unsupported("encrypted zip entry"));
        }
        if csize == 0xffff_ffff || usize_ == 0xffff_ffff || local == 0xffff_ffff {
            return Err(ArchiveError::Unsupported("zip64"));
        }
        if name.ends_with('/') {
            continue;
        }
        if le32(input, local)? != 0x0403_4b50 {
            return Err(ArchiveError::Malformed("local header"));
        }
        let lnlen = usize::from(le16(input, local + 26)?);
        let lelen = usize::from(le16(input, local + 28)?);
        let data_at = local + 30 + lnlen + lelen;
        let data = input
            .get(data_at..data_at + csize)
            .ok_or(ArchiveError::Truncated)?;
        total = total.checked_add(usize_).ok_or(ArchiveError::Limit)?;
        if total > limit {
            return Err(ArchiveError::Limit);
        }
        let bytes = match method {
            0 => data.to_vec(),
            8 => inflate_raw(data, usize_.max(1))?.0,
            _ => return Err(ArchiveError::Unsupported("zip compression method")),
        };
        if bytes.len() != usize_ || crc32(&bytes) != crc {
            return Err(ArchiveError::Checksum);
        }
        out.insert(name, bytes);
    }
    Ok(out)
}

/// One stored entry for [`zip_store`]. `align` pads the local extra field
/// so the payload starts on that byte boundary (USDZ requires 64).
pub struct ZipWriteEntry<'a> {
    pub name: &'a str,
    pub data: &'a [u8],
}

/// `fflate.zipSync(files, { level: 0 })` as used by USDZExporter, with
/// each entry's data offset padded to `align` bytes (0 or 1 = no padding).
pub fn zip_store(entries: &[ZipWriteEntry<'_>], align: usize) -> Result<Vec<u8>, ArchiveError> {
    if entries.len() > MAX_ENTRIES {
        return Err(ArchiveError::Limit);
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in entries {
        let name = e.name.as_bytes();
        if name.len() > 0xffff || e.data.len() > 0xffff_fffe || out.len() > 0xffff_fffe {
            return Err(ArchiveError::Limit);
        }
        let crc = crc32(e.data);
        let offset = out.len() as u32;
        let mut pad = 0usize;
        if align > 1 {
            let data_at = out.len() + 30 + name.len();
            let rem = data_at % align;
            if rem != 0 {
                pad = align - rem;
                if pad < 4 {
                    pad += align;
                }
            }
        }
        let mut extra = Vec::new();
        if pad > 0 {
            extra.extend_from_slice(&0xcafeu16.to_le_bytes());
            extra.extend_from_slice(&((pad - 4) as u16).to_le_bytes());
            extra.resize(pad, 0);
        }
        let header = |sig: u32, v: &mut Vec<u8>, central: bool| {
            v.extend_from_slice(&sig.to_le_bytes());
            if central {
                v.extend_from_slice(&20u16.to_le_bytes());
            }
            v.extend_from_slice(&20u16.to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
            v.extend_from_slice(&0x21u16.to_le_bytes());
            v.extend_from_slice(&crc.to_le_bytes());
            v.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
            v.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
            v.extend_from_slice(&(name.len() as u16).to_le_bytes());
        };
        header(0x0403_4b50, &mut out, false);
        out.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(&extra);
        out.extend_from_slice(e.data);
        header(0x0201_4b50, &mut central, true);
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// `LoaderUtils.decodeText` equivalent for byte payloads that may carry a
/// UTF-8 BOM; invalid sequences are replaced, as TextDecoder does.
pub fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}
