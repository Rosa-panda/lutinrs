//! Streaming `Content-Encoding` decoding: gzip (RFC 1952), zlib (RFC 1950)
//! and raw deflate (RFC 1951, which some servers send as `deflate`). Input
//! arrives in pieces. Each step (a header, one symbol with its extra bits)
//! either completes or rewinds to its checkpoint and waits for more input,
//! so the decoder never holds more than one step of unread input. Pure, so
//! tested on the host.
use super::{Error as WebError, Result as WebResult};

const WINDOW: usize = 1 << 15;
const MASK: usize = WINDOW - 1;
const FAST: u32 = 10;
const FLUSH: usize = 16 << 10;
const CORRUPT: WebError = WebError::InvalidResponse("corrupt gzip or deflate body");

/// A content coding this library decodes itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Coding {
    Gzip,
    Deflate,
}

impl Coding {
    /// One coding name from `Content-Encoding`; a list of several is not decoded.
    pub(crate) fn parse(value: &str) -> Option<Self> {
        let value = value.trim_matches([' ', '\t']);
        if value.eq_ignore_ascii_case("gzip") || value.eq_ignore_ascii_case("x-gzip") {
            Some(Self::Gzip)
        } else if value.eq_ignore_ascii_case("deflate") {
            Some(Self::Deflate)
        } else {
            None
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Gzip => "gzip",
            Self::Deflate => "deflate",
        }
    }
}

struct Huffman {
    /// Indexed by the next `FAST` stream bits: `symbol << 4 | length`, or 0.
    fast: Vec<u16>,
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    /// Canonical code from code lengths. Over-subscribed sets are corrupt;
    /// an incomplete set is allowed, and its unused codes fail when read.
    fn new(lengths: &[u8]) -> WebResult<Self> {
        let mut count = [0u16; 16];
        for &len in lengths {
            count[usize::from(len)] += 1;
        }
        count[0] = 0;
        let mut left: i32 = 1;
        for &n in &count[1..] {
            left = (left << 1) - i32::from(n);
            if left < 0 {
                return Err(CORRUPT);
            }
        }
        let mut offsets = [0u16; 16];
        for len in 1..15 {
            offsets[len + 1] = offsets[len] + count[len];
        }
        let mut symbol = vec![0u16; lengths.len()];
        let mut next = [0u32; 16];
        let mut code = 0u32;
        for len in 1..16 {
            code = (code + u32::from(count[len - 1])) << 1;
            next[len] = code;
        }
        let mut fast = vec![0u16; 1 << FAST];
        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let len = usize::from(len);
            symbol[usize::from(offsets[len])] = sym as u16;
            offsets[len] += 1;
            let code = next[len];
            next[len] += 1;
            if len as u32 <= FAST {
                let reversed = (code.reverse_bits() >> (32 - len)) as usize;
                for slot in (reversed..1 << FAST).step_by(1 << len) {
                    fast[slot] = (sym as u16) << 4 | len as u16;
                }
            }
        }
        Ok(Self { fast, count, symbol })
    }
}

enum Codes {
    End,
    Partial,
    Starved,
}

enum State {
    Header,
    Block,
    Stored(u32),
    Codes(Box<(Huffman, Huffman)>),
    Trailer,
    Done,
}

/// One streaming decoder for one response body.
pub(crate) struct Decoder {
    coding: Coding,
    zlib: bool,
    input: Vec<u8>,
    pos: usize,
    bits: u64,
    nbits: u32,
    last: bool,
    state: State,
    window: Vec<u8>,
    written: u64,
    member: u64,
    pending: Vec<u8>,
    folded: usize,
    check: u32,
    adler: (u32, u32),
    started: bool,
}

const LBASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DEXT: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

const CRC: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn crc32(crc: u32, data: &[u8]) -> u32 {
    !data.iter().fold(!crc, |c, &b| CRC[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8))
}

/// Outcome of one atomic step: done, or rewind and wait for more input.
type Step = WebResult<bool>;

impl Decoder {
    pub(crate) fn new(coding: Coding) -> Self {
        Self {
            coding,
            zlib: false,
            input: Vec::new(),
            pos: 0,
            bits: 0,
            nbits: 0,
            last: false,
            state: State::Header,
            window: vec![0; WINDOW],
            written: 0,
            member: 0,
            pending: Vec::with_capacity(FLUSH),
            folded: 0,
            check: 0,
            adler: (1, 0),
            started: false,
        }
    }

    /// Decode `data` and pass every decoded piece to `emit`.
    pub(crate) fn push(&mut self, data: &[u8], emit: &mut dyn FnMut(&[u8]) -> WebResult<()>) -> WebResult<()> {
        if data.is_empty() {
            return Ok(());
        }
        self.started = true;
        self.input.drain(..self.pos);
        self.pos = 0;
        self.input.extend_from_slice(data);
        loop {
            let saved = (self.pos, self.bits, self.nbits);
            let progressed = self.step()?;
            if self.pending.len() >= FLUSH {
                self.flush(emit)?;
            }
            if !progressed {
                (self.pos, self.bits, self.nbits) = saved;
                break;
            }
            if matches!(self.state, State::Done) && self.pos == self.input.len() && self.nbits < 8 {
                break;
            }
        }
        self.flush(emit)
    }

    /// The body ended: it must end exactly at the end of a compressed stream.
    pub(crate) fn finish(&mut self) -> WebResult<()> {
        let rest = self.input.len() - self.pos;
        if !self.started || (matches!(self.state, State::Done) && rest == 0 && self.nbits < 8) {
            Ok(())
        } else {
            Err(WebError::InvalidResponse("gzip or deflate body ended early"))
        }
    }

    /// Add output not yet covered to the running CRC-32 or Adler-32.
    fn fold(&mut self) {
        let fresh = &self.pending[self.folded..];
        if self.coding == Coding::Gzip {
            self.check = crc32(self.check, fresh);
        } else if self.zlib {
            let (mut a, mut b) = self.adler;
            for part in fresh.chunks(5552) {
                for &byte in part {
                    a += u32::from(byte);
                    b += a;
                }
                a %= 65521;
                b %= 65521;
            }
            self.adler = (a, b);
        }
        self.folded = self.pending.len();
    }

    fn flush(&mut self, emit: &mut dyn FnMut(&[u8]) -> WebResult<()>) -> WebResult<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        self.fold();
        let result = emit(&self.pending);
        self.pending.clear();
        self.folded = 0;
        result
    }

    fn need(&mut self, n: u32) -> bool {
        while self.nbits < n && self.pos < self.input.len() {
            self.bits |= u64::from(self.input[self.pos]) << self.nbits;
            self.pos += 1;
            self.nbits += 8;
        }
        self.nbits >= n
    }

    fn take(&mut self, n: u32) -> Option<u32> {
        if !self.need(n) {
            return None;
        }
        let value = (self.bits & ((1u64 << n) - 1)) as u32;
        self.bits >>= n;
        self.nbits -= n;
        Some(value)
    }

    fn align(&mut self) {
        let drop = self.nbits % 8;
        self.bits >>= drop;
        self.nbits -= drop;
    }

    fn out(&mut self, byte: u8) {
        self.window[self.written as usize & MASK] = byte;
        self.written += 1;
        self.pending.push(byte);
    }

    fn step(&mut self) -> Step {
        match &self.state {
            State::Header => self.header(),
            State::Block => self.block(),
            State::Stored(left) => {
                let (mut left, start) = (*left, *left);
                while left > 0 {
                    let Some(byte) = self.take(8) else {
                        self.state = State::Stored(left);
                        // Copied bytes stay copied: never rewind past them.
                        return Ok(left != start);
                    };
                    self.out(byte as u8);
                    left -= 1;
                    if self.pending.len() >= FLUSH {
                        self.state = State::Stored(left);
                        return Ok(true);
                    }
                }
                self.state = if self.last { State::Trailer } else { State::Block };
                Ok(true)
            }
            State::Codes(_) => self.codes(),
            State::Trailer => self.trailer(),
            State::Done => {
                // Only another gzip member may follow a complete stream.
                if self.coding == Coding::Gzip && self.need(8) {
                    self.state = State::Header;
                    self.last = false;
                    return Ok(true);
                }
                if self.pos < self.input.len() || self.nbits >= 8 {
                    return Err(WebError::InvalidResponse("data after the end of a gzip or deflate body"));
                }
                Ok(false)
            }
        }
    }

    fn header(&mut self) -> Step {
        match self.coding {
            Coding::Gzip => {
                let mut fixed = [0u8; 10];
                for byte in &mut fixed {
                    let Some(b) = self.take(8) else { return Ok(false) };
                    *byte = b as u8;
                }
                if fixed[..3] != [0x1f, 0x8b, 8] || fixed[3] & 0xe0 != 0 {
                    return Err(CORRUPT);
                }
                let flags = fixed[3];
                let mut seen = 10usize;
                if flags & 4 != 0 {
                    let (Some(lo), Some(hi)) = (self.take(8), self.take(8)) else { return Ok(false) };
                    let extra = (lo | hi << 8) as usize;
                    if (0..extra).any(|_| self.take(8).is_none()) {
                        return Ok(false);
                    }
                    seen += extra + 2;
                }
                for flag in [8, 16] {
                    if flags & flag != 0 {
                        loop {
                            let Some(b) = self.take(8) else { return Ok(false) };
                            seen += 1;
                            if seen > 64 << 10 {
                                return Err(WebError::Limit("gzip header (64 KiB)"));
                            }
                            if b == 0 {
                                break;
                            }
                        }
                    }
                }
                if flags & 2 != 0 && (self.take(8).is_none() || self.take(8).is_none()) {
                    return Ok(false);
                }
                self.check = 0;
                // ISIZE counts this member only; copies may reach earlier output.
                self.member = self.written;
            }
            Coding::Deflate => {
                // Every zlib or raw stream is at least two bytes long.
                if !self.need(16) {
                    return Ok(false);
                }
                let cmf = (self.bits & 0xff) as u32;
                let flg = ((self.bits >> 8) & 0xff) as u32;
                self.zlib = cmf & 0x0f == 8 && cmf >> 4 <= 7 && (cmf << 8 | flg).is_multiple_of(31);
                if self.zlib {
                    if flg & 0x20 != 0 {
                        return Err(WebError::InvalidResponse("zlib body needs a preset dictionary"));
                    }
                    self.take(16);
                }
            }
        }
        self.state = State::Block;
        Ok(true)
    }

    fn block(&mut self) -> Step {
        let Some(head) = self.take(3) else { return Ok(false) };
        self.last = head & 1 != 0;
        match head >> 1 {
            0 => {
                self.align();
                let (Some(len), Some(nlen)) = (self.take(16), self.take(16)) else { return Ok(false) };
                if len != !nlen & 0xffff {
                    return Err(CORRUPT);
                }
                self.state = State::Stored(len);
            }
            1 => {
                let mut lengths = [0u8; 288];
                lengths[..144].fill(8);
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                lengths[280..].fill(8);
                let tables = (Huffman::new(&lengths)?, Huffman::new(&[5; 30])?);
                self.state = State::Codes(Box::new(tables));
            }
            2 => {
                let Some(tables) = self.dynamic()? else { return Ok(false) };
                self.state = State::Codes(Box::new(tables));
            }
            _ => return Err(CORRUPT),
        }
        Ok(true)
    }

    fn dynamic(&mut self) -> WebResult<Option<(Huffman, Huffman)>> {
        let (Some(hlit), Some(hdist), Some(hclen)) = (self.take(5), self.take(5), self.take(4)) else {
            return Ok(None);
        };
        let (nlen, ndist) = (hlit as usize + 257, hdist as usize + 1);
        if nlen > 286 || ndist > 30 {
            return Err(CORRUPT);
        }
        let mut code_lengths = [0u8; 19];
        for &slot in &ORDER[..hclen as usize + 4] {
            let Some(len) = self.take(3) else { return Ok(None) };
            code_lengths[slot] = len as u8;
        }
        let code = Huffman::new(&code_lengths)?;
        let mut lengths = [0u8; 316];
        let mut at = 0;
        while at < nlen + ndist {
            let Some(sym) = self.symbol(&code)? else { return Ok(None) };
            let (value, repeat) = match sym {
                0..=15 => (sym as u8, 1),
                16 => {
                    let Some(extra) = self.take(2) else { return Ok(None) };
                    let previous = *lengths[..at].last().ok_or(CORRUPT)?;
                    (previous, 3 + extra as usize)
                }
                17 => {
                    let Some(extra) = self.take(3) else { return Ok(None) };
                    (0, 3 + extra as usize)
                }
                _ => {
                    let Some(extra) = self.take(7) else { return Ok(None) };
                    (0, 11 + extra as usize)
                }
            };
            if at + repeat > nlen + ndist {
                return Err(CORRUPT);
            }
            lengths[at..at + repeat].fill(value);
            at += repeat;
        }
        if lengths[256] == 0 {
            return Err(CORRUPT);
        }
        Ok(Some((Huffman::new(&lengths[..nlen])?, Huffman::new(&lengths[nlen..nlen + ndist])?)))
    }

    /// Decode one symbol, or `None` when the input ends inside its code.
    fn symbol(&mut self, table: &Huffman) -> WebResult<Option<u16>> {
        self.need(15);
        let avail = self.nbits;
        let entry = table.fast[(self.bits & ((1 << FAST) - 1)) as usize];
        if entry != 0 && u32::from(entry & 15) <= avail {
            let len = u32::from(entry & 15);
            self.bits >>= len;
            self.nbits -= len;
            return Ok(Some(entry >> 4));
        }
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16u32 {
            if len > avail {
                return Ok(None);
            }
            code |= ((self.bits >> (len - 1)) & 1) as i32;
            let count = i32::from(table.count[len as usize]);
            if code - count < first {
                self.bits >>= len;
                self.nbits -= len;
                return Ok(Some(table.symbol[(index + code - first) as usize]));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(CORRUPT)
    }

    fn codes(&mut self) -> Step {
        let State::Codes(tables) = std::mem::replace(&mut self.state, State::Block) else { unreachable!() };
        let result = self.run_codes(&tables);
        self.state = match result {
            Ok(Codes::End) if self.last => State::Trailer,
            Ok(Codes::End) => State::Block,
            _ => State::Codes(tables),
        };
        result.map(|codes| !matches!(codes, Codes::Starved))
    }

    fn run_codes(&mut self, tables: &(Huffman, Huffman)) -> WebResult<Codes> {
        let mut progressed = false;
        loop {
            if self.pending.len() >= FLUSH {
                return Ok(Codes::Partial);
            }
            // Each symbol with its extra bits is one step: rewind to it.
            let saved = (self.pos, self.bits, self.nbits);
            let starved = |this: &mut Self| {
                (this.pos, this.bits, this.nbits) = saved;
                Ok(if progressed { Codes::Partial } else { Codes::Starved })
            };
            let Some(sym) = self.symbol(&tables.0)? else { return starved(self) };
            match sym {
                0..=255 => self.out(sym as u8),
                256 => return Ok(Codes::End),
                _ => {
                    let sym = usize::from(sym - 257);
                    if sym >= 29 {
                        return Err(CORRUPT);
                    }
                    let Some(extra) = self.take(u32::from(LEXT[sym])) else { return starved(self) };
                    let length = usize::from(LBASE[sym]) + extra as usize;
                    let Some(dsym) = self.symbol(&tables.1)? else { return starved(self) };
                    let dsym = usize::from(dsym);
                    if dsym >= 30 {
                        return Err(CORRUPT);
                    }
                    let Some(extra) = self.take(u32::from(DEXT[dsym])) else { return starved(self) };
                    let distance = usize::from(DBASE[dsym]) + extra as usize;
                    if distance as u64 > self.written.min(WINDOW as u64) {
                        return Err(CORRUPT);
                    }
                    for _ in 0..length {
                        let byte = self.window[(self.written as usize).wrapping_sub(distance) & MASK];
                        self.out(byte);
                    }
                }
            }
            progressed = true;
        }
    }

    fn trailer(&mut self) -> Step {
        self.align();
        match self.coding {
            Coding::Gzip => {
                let mut bytes = [0u8; 8];
                for byte in &mut bytes {
                    let Some(b) = self.take(8) else { return Ok(false) };
                    *byte = b as u8;
                }
                self.fold();
                let crc = self.check;
                let size = u32::from_le_bytes(bytes[4..].try_into().unwrap());
                if u32::from_le_bytes(bytes[..4].try_into().unwrap()) != crc
                    || size != (self.written - self.member) as u32
                {
                    return Err(WebError::InvalidResponse("gzip body failed its CRC or length check"));
                }
            }
            Coding::Deflate if self.zlib => {
                let mut bytes = [0u8; 4];
                for byte in &mut bytes {
                    let Some(b) = self.take(8) else { return Ok(false) };
                    *byte = b as u8;
                }
                self.fold();
                let (a, b) = self.adler;
                if u32::from_be_bytes(bytes) != b << 16 | a {
                    return Err(WebError::InvalidResponse("zlib body failed its Adler-32 check"));
                }
            }
            Coding::Deflate => {}
        }
        self.state = State::Done;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GZIP_DYNAMIC: &str = concat!(
        "1f8b08000000000002036d565b6e02310cfcf729f66a91808244772b0aaad4d337f173c6f4a75d12c71e8fed49eeafe7",
        "6ddf7e6efbe9f8d9c67e7a1cb7937cfcdebeb6e7f51c0bb9f1787d3fb769b9df8f3157fd9c2c53ddfa7e3ecee3d3ff09",
        "7bdd8ecb36e4aef1d0f7d7f5d8cf3237afafcbe5732418f71d4e2aac1d508cbea92bdb5a91b472282b52ac29ce8562e2",
        "50b863fd9a8b1d6920392e32963521650ef2632d6b00cb309993f8aa3dcfac78740b4731a35642f62733b08de43bf8f4",
        "93813bca951162c308b014ccd524602e9817a74c236a3aad225a403ddbf852633d667c4603608d3299f43a5abb18a0d8",
        "e5bc35ea74fec6bb9fb204c0c04e60f5b5d0e167a5e22455476237519efaad49669c656f866e83e425a3fa2bf2143719",
        "50685fc2380ba69e0b26bca1a40d631f08ecb35e786dcc6aa781f0286bc0863c0494de604127374ab682f528f1ccd3e1",
        "c4601fb985b29d84e5ec08b5c70c111ea8cc8b5935c872d9e1b4d14df76e69d2f161e16bd8406032264b8bd356c6c17c",
        "6a69200fa269e63839aeac7604e90c746b3a8ac633ec0d4430d015ce53e4c94bfd214e0c612a0f5453b851a1a98215db",
        "0011c27ae1d00e68d20a382d4a3db0a7008a20c54e6abaf581d7c8961ad3ff2e2f34da391443fa20142e2c242c573ebd",
        "b882f190289f94560343f4afdc6bb37283f48bbb862ae5c401e3d560e1ffd7177e1ca0606142d4d44e2e0952f1c32397",
        "d2d7a282bc33c5a168d234c9b7131437a786d1638dc3f66e10a40590485d1c1bdc104d596a02230ccb8be065b1566c24",
        "c831df193d497ad2d0830986890819260ed9d24a42514952cd68f3f906cddc1e8c3ce074a9d16052f6fd3ee36bacbd3d",
        "42b04aa4e016a5a918dc165590004b420c622eef8fba7aa209be624148987b8a8c171e3d71f2e5c5834bb343efaf2605",
        "cbe40ffa561f0fb80b0000",
    );
    const ZLIB_FIXED: &str = "78dacb48cdc9c957c840277514724a4b32f31401b8a40b4a";
    const RAW_STORED: &str = concat!(
        "01bc0243fd6c7574696e2077696e646f7720616e64726f69640a677a69702074686520616e64726f696420616e64726f",
        "69640a7275737420646f776e6c6f616420612077696e646f770a74686520727573742073747265616d2073747265616d",
        "0a77696e646f7720616e64726f6964206f6620610a6c7574696e2074686520616e64726f69642070686f6e650a6f6620",
        "687566666d616e2077696e646f772077696e646f770a77696e646f77206120646f776e6c6f61642070686f6e650a677a",
        "69702077696e646f772070686f6e6520677a69700a646f776e6c6f61642073747265616d2074686520646f776e6c6f61",
        "640a746865206f66206120610a727573742061206f66207468650a77696e646f7720616e64726f696420687566666d61",
        "6e206f660a61206120616e64726f69642070686f6e650a7275737420646f776e6c6f616420646f776e6c6f6164207275",
        "73740a746865206c7574696e20616e64726f696420610a616e64726f696420746865206c7574696e2077696e646f770a",
        "646f776e6c6f616420616e64726f69642077696e646f77206f660a70686f6e6520677a697020677a697020646f776e6c",
        "6f61640a70686f6e6520746865207275737420610a6c7574696e2077696e646f7720687566666d616e20616e64726f69",
        "640a646f776e6c6f616420687566666d616e20746865206f660a727573742070686f6e65206f66206f660a6c7574696e",
        "2073747265616d20677a697020727573740a687566666d616e2077696e646f77206f6620610a727573742077696e646f",
        "7720616e64726f696420727573740a677a6970206f66207468652073747265616d0a677a69702077696e646f7720677a",
        "697020677a69700a687566666d616e20612073747265616d2073747265616d0a70686f6e6520687566666d616e20677a",
        "697020646f776e6c6f61640a72757374206f6620646f776e6c6f616420646f776e",
    );
    const RAW_HUFFMAN_ONLY: &str = concat!(
        "05c1d10944210c04c0ff54b1ad05a26740b3a291c0abfe66e64b0f9487b1a061876ef2fb7c234783861dba41c30edde4",
        "bc9b30564caa41511ec6921c0de7ddc4cdd374e1e669baa43c8c050d3b74033b54e64b0fe468d0b04337ecc168c28ef1",
        "7a5f1a280f63a13c8c25e5612c288c15936ad883d1e4f7f94679180b7b301a7e9f6f31564caae1e669ba90a3c15831a9",
        "26391ad8a15039ef2614ecc8d1a43c8c050d3b74c378bd2f0db08b42a161876ed883d1e4bc9b30564caac15831a986f3",
        "6e4a8e86f9d2031a76e806150d3b74438e86f9d203e5612c31564caa41c30edd501ec602bbecc168f87dbef1fb7cc358",
        "31a9267b301a72349c77132af3a507cac35818aff7a5010d3b741363c5a41ac6eb7d69204703bb9c77137b301ad8c12e",
        "f3a5076e9ea60bbfcf37cebb29e3f5be34501ec6023b54cebb89f2301634ecd00de7dd94dfe71becc8d170f3345df2fb",
        "7ca33c8c85dfe71bbfcfb78cd7fbd280e2e669ba70f3345db207a361bcde97067e9f6f182b26d5e4bc9b6087b162520d",
        "c68a4935d983d1305f7a801dc68a493539ef267234182b26d590a3c97937c10e7668d8a19bcc971ec8d1501ec6c21e8c",
        "26e7dd4479180be7ddc4793765bef4003b7234ecc168521ec6c2cdd374e1f7f906bbcc971ef87dbea1b8799a2eb9799a",
        "2e28cac35860979ba7e91f",
    );
    const GZIP_FLAGS: &str = concat!(
        "1f8b081e00000000000303006162636e616d652e74787400636f6d6d656e74006624cb4bcc4d4d51c84dcd4d4a2d0200",
        "acb73b430c000000",
    );
    const GZIP_TWO_MEMBERS: &str = concat!(
        "1f8b08000000000002034bcb2c2a2e510000fc7af11c060000001f8b08000000000002032b4e4dcecf4b010069111fb6",
        "06000000",
    );

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
    }

    /// The same pseudo-text the vectors were compressed from.
    fn words(n: usize) -> Vec<u8> {
        let words: [&[u8]; 12] = [b"lutin", b"android", b"rust", b"stream", b"window", b"huffman", b"gzip", b"the", b"of", b"a", b"download", b"phone"];
        let (mut x, mut out) = (12345u64, Vec::new());
        while out.len() < n {
            x = (x * 1_103_515_245 + 12345) & 0x7fff_ffff;
            out.extend_from_slice(words[((x >> 16) % 12) as usize]);
            out.push(if x & 3 != 0 { b' ' } else { b'\n' });
        }
        out.truncate(n);
        out
    }

    fn decode(coding: Coding, input: &[u8], piece: usize) -> WebResult<Vec<u8>> {
        let mut decoder = Decoder::new(coding);
        let mut out = Vec::new();
        for part in input.chunks(piece) {
            decoder.push(part, &mut |bytes| { out.extend_from_slice(bytes); Ok(()) })?;
        }
        decoder.finish()?;
        Ok(out)
    }

    fn every_split(coding: Coding, input: &[u8], expected: &[u8]) {
        for piece in [1, 2, 3, 7, 64, 1 << 20] {
            assert_eq!(decode(coding, input, piece).unwrap(), expected, "piece {piece}");
        }
    }

    #[test]
    fn decodes_dynamic_fixed_stored_and_huffman_only_blocks_in_any_pieces() {
        every_split(Coding::Gzip, &hex(GZIP_DYNAMIC), &words(3000));
        every_split(Coding::Deflate, &hex(ZLIB_FIXED), b"hello hello hello hello, lutin!");
        every_split(Coding::Deflate, &hex(RAW_STORED), &words(700));
        every_split(Coding::Deflate, &hex(RAW_HUFFMAN_ONLY), &words(900));
    }

    #[test]
    fn reads_gzip_header_fields_and_several_members() {
        every_split(Coding::Gzip, &hex(GZIP_FLAGS), b"named member");
        every_split(Coding::Gzip, &hex(GZIP_TWO_MEMBERS), b"first second");
    }

    #[test]
    fn refuses_corrupt_truncated_and_trailing_data() {
        let mut bad = hex(GZIP_DYNAMIC);
        let at = bad.len() - 6;
        bad[at] ^= 1;
        assert!(matches!(decode(Coding::Gzip, &bad, 5), Err(WebError::InvalidResponse(_))));
        let good = hex(GZIP_DYNAMIC);
        for cut in [1, 10, good.len() / 2, good.len() - 1] {
            assert!(matches!(decode(Coding::Gzip, &good[..cut], 9), Err(WebError::InvalidResponse(_))), "cut {cut}");
        }
        let mut extra = hex(ZLIB_FIXED);
        extra.push(0);
        assert!(matches!(decode(Coding::Deflate, &extra, 4), Err(WebError::InvalidResponse(_))));
        let mut zlib = hex(ZLIB_FIXED);
        let last = zlib.len() - 1;
        zlib[last] ^= 0x80;
        assert!(matches!(decode(Coding::Deflate, &zlib, 4), Err(WebError::InvalidResponse(_))));
        assert!(matches!(decode(Coding::Gzip, b"not gzip at all", 4), Err(WebError::InvalidResponse(_))));
        // No body at all is an empty body, not a truncated one.
        assert_eq!(decode(Coding::Gzip, b"", 4).unwrap(), b"");
    }

    #[test]
    fn parses_only_single_known_codings() {
        assert_eq!(Coding::parse(" GZIP "), Some(Coding::Gzip));
        assert_eq!(Coding::parse("x-gzip"), Some(Coding::Gzip));
        assert_eq!(Coding::parse("deflate"), Some(Coding::Deflate));
        for other in ["br", "zstd", "gzip, br", "identity", ""] {
            assert_eq!(Coding::parse(other), None, "{other}");
        }
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    /// gzip of `b"hello hello hello hello"`, made by python's zlib.
    pub(crate) const GZIP_HELLO: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x02\x03\xcb\x48\xcd\xc9\xc9\x57\xc8\x40\x27\x01\xe3\x51\x3d\x8d\x17\x00\x00\x00";
}
