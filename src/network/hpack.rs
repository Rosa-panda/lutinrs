//! HPACK (RFC 7541) for the HTTP/2 client. The encoder sends literals that
//! are never added to the peer's table, so it needs no state; the decoder
//! keeps the server's dynamic table for one connection. Pure, so tested on
//! the host.
use super::{Error as WebError, Result as WebResult};
use std::collections::VecDeque;

const MALFORMED: WebError = WebError::InvalidResponse("malformed HTTP/2 header block");

const STATIC: [(&str, &str); 61] = [
    (":authority", ""), (":method", "GET"), (":method", "POST"),
    (":path", "/"), (":path", "/index.html"), (":scheme", "http"),
    (":scheme", "https"), (":status", "200"), (":status", "204"),
    (":status", "206"), (":status", "304"), (":status", "400"),
    (":status", "404"), (":status", "500"), ("accept-charset", ""),
    ("accept-encoding", "gzip, deflate"), ("accept-language", ""), ("accept-ranges", ""),
    ("accept", ""), ("access-control-allow-origin", ""), ("age", ""),
    ("allow", ""), ("authorization", ""), ("cache-control", ""),
    ("content-disposition", ""), ("content-encoding", ""), ("content-language", ""),
    ("content-length", ""), ("content-location", ""), ("content-range", ""),
    ("content-type", ""), ("cookie", ""), ("date", ""),
    ("etag", ""), ("expect", ""), ("expires", ""),
    ("from", ""), ("host", ""), ("if-match", ""),
    ("if-modified-since", ""), ("if-none-match", ""), ("if-range", ""),
    ("if-unmodified-since", ""), ("last-modified", ""), ("link", ""),
    ("location", ""), ("max-forwards", ""), ("proxy-authenticate", ""),
    ("proxy-authorization", ""), ("range", ""), ("referer", ""),
    ("refresh", ""), ("retry-after", ""), ("server", ""),
    ("set-cookie", ""), ("strict-transport-security", ""), ("transfer-encoding", ""),
    ("user-agent", ""), ("vary", ""), ("via", ""),
    ("www-authenticate", ""),
];
/// RFC 7541 Appendix B code lengths; the code itself is canonical by symbol.
const HUFFMAN_LENGTHS: [u8; 257] = [
    13, 23, 28, 28, 28, 28, 28, 28, 28, 24, 30, 28, 28, 30, 28, 28, 28, 28, 28, 28, 28, 28, 30, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    6, 10, 10, 12, 13, 6, 8, 11, 10, 10, 8, 11, 8, 6, 6, 6, 5, 5, 5, 6, 6, 6, 6, 6, 6, 6, 7, 8, 15, 6, 12, 10,
    13, 6, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 8, 7, 8, 13, 19, 13, 14, 6,
    15, 5, 6, 5, 6, 5, 6, 6, 6, 5, 7, 7, 6, 6, 6, 5, 6, 7, 6, 5, 5, 6, 7, 7, 7, 7, 7, 15, 11, 14, 13, 28,
    20, 22, 20, 20, 22, 22, 22, 23, 22, 23, 23, 23, 23, 23, 24, 23, 24, 24, 22, 23, 24, 23, 23, 23, 23, 21, 22, 23, 22, 23, 23, 24,
    22, 21, 20, 22, 22, 23, 23, 21, 23, 22, 22, 24, 21, 22, 23, 23, 21, 21, 22, 21, 23, 22, 23, 23, 20, 22, 22, 22, 23, 22, 22, 23,
    26, 26, 20, 19, 22, 23, 22, 25, 26, 26, 26, 27, 27, 26, 24, 25, 19, 21, 26, 27, 27, 26, 27, 24, 21, 21, 26, 26, 28, 27, 27, 27,
    20, 24, 20, 21, 22, 21, 21, 23, 22, 22, 25, 25, 24, 24, 26, 23, 26, 27, 26, 26, 27, 27, 27, 27, 27, 28, 27, 27, 27, 27, 27, 26,
    30,
];

fn integer(out: &mut Vec<u8>, flags: u8, prefix: u32, mut value: usize) {
    let max = (1usize << prefix) - 1;
    if value < max {
        out.push(flags | value as u8);
        return;
    }
    out.push(flags | max as u8);
    value -= max;
    while value >= 128 {
        out.push((value % 128 + 128) as u8);
        value /= 128;
    }
    out.push(value as u8);
}

fn string(out: &mut Vec<u8>, text: &str) {
    integer(out, 0, 7, text.len());
    out.extend_from_slice(text.as_bytes());
}

/// Encode a request header list. Names must already be lowercase. Secrets
/// such as `authorization` and `cookie` are marked never-indexed, so no
/// intermediary keeps them in a compression table.
pub(crate) fn encode<'a>(fields: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, value) in fields {
        let secret = matches!(name, "authorization" | "proxy-authorization" | "cookie" | "set-cookie");
        out.push(if secret { 0x10 } else { 0x00 });
        string(&mut out, name);
        string(&mut out, value);
    }
    out
}

/// The decoding side of one connection's header compression.
pub(crate) struct Decoder {
    table: VecDeque<(String, String)>,
    size: usize,
    max: usize,
}

impl Decoder {
    /// `SETTINGS_HEADER_TABLE_SIZE` as sent by this client, the protocol default.
    pub(crate) const TABLE_SIZE: usize = 4096;

    pub(crate) fn new() -> Self {
        Self { table: VecDeque::new(), size: 0, max: Self::TABLE_SIZE }
    }

    fn resize(&mut self, max: usize) {
        self.max = max;
        while self.size > self.max {
            let (name, value) = self.table.pop_back().expect("size counts table entries");
            self.size -= name.len() + value.len() + 32;
        }
    }

    fn entry(&self, index: usize) -> WebResult<(String, String)> {
        match index {
            0 => Err(MALFORMED),
            1..=61 => {
                let (name, value) = STATIC[index - 1];
                Ok((name.to_owned(), value.to_owned()))
            }
            _ => self.table.get(index - 62).cloned().ok_or(MALFORMED),
        }
    }

    /// Decode one complete header block. `limit` bounds the decoded list,
    /// counted as in `SETTINGS_MAX_HEADER_LIST_SIZE`. An error leaves the
    /// table unusable, so the caller must drop the connection.
    pub(crate) fn decode(&mut self, block: &[u8], limit: usize) -> WebResult<Vec<(String, String)>> {
        let mut input = Input { block, at: 0 };
        let mut fields = Vec::new();
        let mut listed = 0usize;
        let mut first = true;
        while let Some(&byte) = block.get(input.at) {
            if byte & 0xe0 == 0x20 {
                // Size updates may only open a block.
                let max = input.integer(5)?;
                if !first || max > Self::TABLE_SIZE {
                    return Err(MALFORMED);
                }
                self.resize(max);
                continue;
            }
            first = false;
            let (name, value) = if byte & 0x80 != 0 {
                let index = input.integer(7)?;
                self.entry(index)?
            } else {
                let (prefix, indexed) = if byte & 0x40 != 0 { (6, true) } else { (4, false) };
                let index = input.integer(prefix)?;
                let name = if index == 0 { input.string()? } else { self.entry(index)?.0 };
                let value = input.string()?;
                if indexed {
                    let size = name.len() + value.len() + 32;
                    if size > self.max {
                        self.table.clear();
                        self.size = 0;
                    } else {
                        self.table.push_front((name.clone(), value.clone()));
                        self.size += size;
                        self.resize(self.max);
                    }
                }
                (name, value)
            };
            listed += name.len() + value.len() + 32;
            if listed > limit {
                return Err(WebError::Limit("HTTP/2 response headers"));
            }
            if name.is_empty()
                || name.bytes().any(|b| b.is_ascii_uppercase() || b <= b' ' || b == 0x7f)
                || value.bytes().any(|b| matches!(b, b'\0' | b'\r' | b'\n'))
            {
                return Err(MALFORMED);
            }
            fields.push((name, value));
        }
        Ok(fields)
    }
}

struct Input<'a> {
    block: &'a [u8],
    at: usize,
}

impl Input<'_> {
    fn byte(&mut self) -> WebResult<u8> {
        let byte = *self.block.get(self.at).ok_or(MALFORMED)?;
        self.at += 1;
        Ok(byte)
    }

    fn integer(&mut self, prefix: u32) -> WebResult<usize> {
        let max = (1usize << prefix) - 1;
        let mut value = usize::from(self.byte()?) & max;
        if value < max {
            return Ok(value);
        }
        for shift in (0..28).step_by(7) {
            let byte = self.byte()?;
            value += usize::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(MALFORMED)
    }

    fn string(&mut self) -> WebResult<String> {
        let huffman = self.block.get(self.at).ok_or(MALFORMED)? & 0x80 != 0;
        let len = self.integer(7)?;
        let end = self.at.checked_add(len).filter(|&end| end <= self.block.len()).ok_or(MALFORMED)?;
        let raw = &self.block[self.at..end];
        self.at = end;
        let bytes = if huffman { huffman_decode(raw)? } else { raw.to_vec() };
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Canonical Huffman decoding, one bit at a time: codes of each length are
/// consecutive, in symbol order.
fn huffman_decode(input: &[u8]) -> WebResult<Vec<u8>> {
    static TABLE: std::sync::OnceLock<([u32; 31], Vec<u16>)> = std::sync::OnceLock::new();
    let (count, symbols) = TABLE.get_or_init(|| {
        let mut count = [0u32; 31];
        for &len in &HUFFMAN_LENGTHS {
            count[usize::from(len)] += 1;
        }
        let mut symbols: Vec<u16> = (0..257).collect();
        symbols.sort_by_key(|&s| HUFFMAN_LENGTHS[usize::from(s)]);
        (count, symbols)
    });
    let mut out = Vec::with_capacity(input.len() * 8 / 5);
    let (mut code, mut len, mut first, mut index) = (0u32, 0usize, 0u32, 0u32);
    let mut padding = 0u32;
    for &byte in input {
        for bit in (0..8).rev() {
            code = code << 1 | u32::from(byte >> bit & 1);
            len += 1;
            padding = if byte >> bit & 1 == 1 { padding + 1 } else { 0 };
            if len > 30 {
                return Err(MALFORMED);
            }
            let n = count[len];
            if code.wrapping_sub(first) < n {
                let symbol = symbols[(index + code - first) as usize];
                if symbol == 256 {
                    return Err(MALFORMED);
                }
                out.push(symbol as u8);
                (code, len, first, index, padding) = (0, 0, 0, 0, 0);
                continue;
            }
            index += n;
            first = (first + n) << 1;
        }
    }
    // Leftover bits are padding: fewer than 8, all ones (a prefix of EOS).
    if len >= 8 || padding as usize != len {
        return Err(MALFORMED);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
    }

    fn pairs(fields: &[(String, String)]) -> Vec<(&str, &str)> {
        fields.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect()
    }

    #[test]
    fn decodes_rfc_7541_c6_responses_with_huffman_and_eviction() {
        // RFC 7541 C.6, after a size update to 256 bytes, which the
        // examples assume; python's hpack produced identical bytes.
        let mut decoder = Decoder::new();
        let first = decoder.decode(&hex("3fe101488264025885aec3771a4b6196d07abe941054d444a8200595040b8166e082a62d1bff6e919d29ad171863c78f0b97c8e9ae82ae43d3"), 1 << 16).unwrap();
        assert_eq!(pairs(&first), [(":status", "302"), ("cache-control", "private"), ("date", "Mon, 21 Oct 2013 20:13:21 GMT"), ("location", "https://www.example.com")]);
        assert_eq!(decoder.size, 222);
        let second = decoder.decode(&hex("4883640effc1c0bf"), 1 << 16).unwrap();
        assert_eq!(second[0].1, "307");
        assert_eq!(pairs(&second[1..]), pairs(&first[1..]));
        assert_eq!(decoder.size, 222, ":status 302 was evicted");
        let third = decoder.decode(&hex("88c16196d07abe941054d444a8200595040b8166e084a62d1bffc05a839bd9ab77ad94e7821dd7f2e6c7b335dfdfcd5b3960d5af27087f3672c1ab270fb5291f9587316065c003ed4ee5b1063d5007"), 1 << 16).unwrap();
        assert_eq!(pairs(&third)[4..], [("content-encoding", "gzip"), ("set-cookie", "foo=ASDJKHQKBZXOQWEOPIUAXQWEOIU; max-age=3600; version=1")]);
        assert_eq!(decoder.size, 215);
        assert_eq!(decoder.table.len(), 3);
    }

    #[test]
    fn huffman_covers_every_printable_byte_and_refuses_bad_padding() {
        let all: String = (32u8..127).map(char::from).collect();
        let block = hex("4084f2b0e8a3dd53f8fe7febff2afc7fafebfbf9ff7f4b2ec002265a6dc75e7ee7dfffc83feffcffd4376f5fc187163c997367d1a756bd9b776fe1c797e73fdffdffff0ffe7ff917ffd1c6490b2cd39ba75a29a8f5f6b109b7bf8f3ebdfffeff9ffefff7");
        assert_eq!(pairs(&Decoder::new().decode(&block, 1 << 16).unwrap()), [("x-all", all.as_str())]);
        // "a" is 00011 (5 bits): padding must be ones, fewer than 8 bits.
        assert_eq!(huffman_decode(&[0b0001_1111]).unwrap(), b"a");
        assert!(huffman_decode(&[0b0001_1110]).is_err());
        assert!(huffman_decode(&[0b0001_1111, 0xff]).is_err());
        assert!(huffman_decode(&[0xff, 0xff, 0xff, 0xff]).is_err(), "EOS inside a string");
    }

    #[test]
    fn refuses_bad_indexes_late_size_updates_uppercase_names_and_oversized_lists() {
        let mut decoder = Decoder::new();
        for bad in [&[0x80][..], &[0xbe], &[0x88, 0x3f, 0xe1, 0x01], &[0x3f, 0xe2, 0x1f], &[0x00, 0x01, b'A', 0x00], &[0x00, 0x01, b'a', 0x01, b'\n'], &[0x00, 0x05, b'a']] {
            assert!(Decoder::new().decode(bad, 1 << 16).is_err(), "{bad:?}");
        }
        assert!(matches!(decoder.decode(&[0x88, 0x88], 70), Err(WebError::Limit(_))));
        assert_eq!(pairs(&Decoder::new().decode(&[0x88, 0x88], 84).unwrap()), [(":status", "200"), (":status", "200")]);
    }

    #[test]
    fn encodes_literals_that_never_enter_a_table_and_never_index_secrets() {
        let block = encode([(":method", "GET"), ("authorization", "Bearer x")]);
        assert_eq!(block[0], 0x00);
        let secret = 1 + 1 + ":method".len() + 1 + 3;
        assert_eq!(block[secret], 0x10);
        let mut decoder = Decoder::new();
        assert_eq!(pairs(&decoder.decode(&block, 1 << 16).unwrap()), [(":method", "GET"), ("authorization", "Bearer x")]);
        assert!(decoder.table.is_empty());
        let mut long = Vec::new();
        integer(&mut long, 0, 7, 1337);
        assert_eq!(long, [0x7f, 0xba, 0x09]);
        assert_eq!(Input { block: &long, at: 0 }.integer(7).unwrap(), 1337);
    }
}
