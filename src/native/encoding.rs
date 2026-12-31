//! Convert bytes to and from UTF-8, URL percent escapes, hex and Base64 (standard or URL-safe).
//!
//! No Android permissions, features or platform services are required. For example, with
//! `use lutin_android_bridge::native::encoding::Encoding;`, use
//! `let bytes = Encoding::Hex.decode("00 FF")?;` and then
//! `let text = Encoding::Base64Url.encode(&bytes)?;` to get `AP8` without a UTF-8 round trip.
//!
//! These are whole-buffer operations. Bound untrusted input before calling: decoding needs
//! at most one output byte per input byte, encoding at most three per byte (four for a
//! one-byte padded Base64 value). Size overflow and reservation failure return an error.

use std::fmt;

/// A text representation of bytes. Choose the alphabet explicitly; decoding never guesses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[doc(alias = "base64url")]
#[doc(alias = "percent_encoding")]
#[doc(alias = "hexadecimal")]
pub enum Encoding {
    /// Unicode text; reject invalid UTF-8 rather than replacing bytes.
    Utf8,
    /// RFC 3986 URL component, not a whole URL or form data. A literal `+` stays `+` on decode.
    Url,
    /// RFC 4648 standard Base64 with `+`, `/` and `=` padding.
    Base64,
    /// RFC 4648 URL-safe Base64 with `-`, `_` and no padding on output.
    Base64Url,
    /// Uppercase hexadecimal on output, either case on input.
    Hex,
}

/// Invalid data carries a zero-based byte offset in the original argument, including
/// any skipped whitespace. An offset equal to the input length denotes a missing suffix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EncodingError {
    InvalidUtf8(usize),
    InvalidEscape(usize),
    InvalidHexDigit(usize),
    UnpairedHexDigit(usize),
    InvalidBase64Digit(usize),
    IncompleteBase64(usize),
    InvalidPadding(usize),
    NonZeroTail(usize),
    TooLarge,
}

impl fmt::Display for EncodingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use EncodingError::*;
        let (offset, hint) = match *self {
            InvalidUtf8(i) => (i, "invalid UTF-8; use a binary representation such as hex"),
            InvalidEscape(i) => (i, "expected two hex digits after '%'"),
            InvalidHexDigit(i) => (i, "expected a hexadecimal digit"),
            UnpairedHexDigit(i) => (i, "expected another hex digit to complete the byte"),
            InvalidBase64Digit(i) => (i, "invalid Base64 digit; check the selected alphabet"),
            IncompleteBase64(i) => (i, "a Base64 group needs at least two digits"),
            InvalidPadding(i) => (i, "invalid Base64 '=' padding; check the final group"),
            NonZeroTail(i) => (i, "nonzero unused bits in the final Base64 digit"),
            TooLarge => return f.write_str("cannot allocate the output; reduce the input size"),
        };
        write!(f, "{hint} (byte offset {offset})")
    }
}
impl std::error::Error for EncodingError {}

const HEX: &[u8; 16] = b"0123456789ABCDEF";
const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_SAFE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const fn hex_pairs() -> [[u8; 2]; 256] {
    let mut pairs = [[0; 2]; 256];
    let mut i = 0;
    while i < pairs.len() {
        pairs[i] = [HEX[i >> 4], HEX[i & 15]];
        i += 1;
    }
    pairs
}
static HEX_PAIRS: [[u8; 2]; 256] = hex_pairs();

// Two six-bit symbols fit in one 12-bit lookup. The tables hold just
// ASCII pairs (8 KiB each), and are used only for bulk encoding.
const fn base64_pairs(alphabet: &[u8; 64]) -> [[u8; 2]; 4096] {
    let mut pairs = [[0; 2]; 4096];
    let mut i = 0;
    while i < pairs.len() {
        pairs[i] = [alphabet[i >> 6], alphabet[i & 63]];
        i += 1;
    }
    pairs
}
#[inline]
fn url_literal(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}
// All lanes are first known ASCII. Setting the high bit before each
// subtraction prevents cross-byte borrows and leaves one comparison bit.
#[inline]
fn literal_word(word: u64) -> bool {
    const HIGH: u64 = 0x8080_8080_8080_8080;
    const ONE: u64 = 0x0101_0101_0101_0101;
    if word & HIGH != 0 { return false; }
    let between = |w: u64, lo: u8, hi: u8| {
        ((w | HIGH).wrapping_sub(u64::from(lo) * ONE))
        & ((HIGH | (u64::from(hi) * ONE)).wrapping_sub(w))
        & HIGH
    };
    let mut allowed = between(word | (0x20 * ONE), b'a', b'z') | between(word, b'0', b'9');
    if allowed != HIGH {
        let equal = |byte: u8| {
            HIGH ^ (((word ^ (u64::from(byte) * ONE)) | HIGH).wrapping_sub(ONE) & HIGH)
        };
        allowed |= between(word, b'-', b'.') | equal(b'_') | equal(b'~');
    }
    allowed == HIGH
}

#[inline(never)]
fn url_literal_prefix(bytes: &[u8]) -> usize {
    let head = bytes.len().min(16);
    if let Some(at) = bytes[..head].iter().position(|&byte| !url_literal(byte)) {
        return at;
    }
    let (blocks, tail) = bytes[head..].as_chunks::<8>();
    for (i, block) in blocks.iter().enumerate() {
        if !literal_word(u64::from_ne_bytes(*block)) {
            return head + i * 8 + block.iter().position(|&byte| !url_literal(byte)).unwrap_or(block.len());
        }
    }
    head + blocks.len() * 8 + tail.iter().position(|&byte| !url_literal(byte)).unwrap_or(tail.len())
}

// Every non-ASCII byte is escaped by the URI component encoder. Find a
// dense leading run without walking each byte, then write its exact
// pre-reserved three-byte groups. A short run stays on the scalar path.
#[inline(never)]
fn encode_non_ascii_url_prefix(bytes: &[u8], out: &mut Vec<u8>) -> usize {
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let (words, tail) = bytes.as_chunks::<8>();
    let count = match words.iter().position(|word| u64::from_ne_bytes(*word) & HIGH != HIGH) {
        Some(word) => word * 8 + words[word].iter().position(|&byte| byte < 0x80).unwrap_or(8),
        None => words.len() * 8 + tail.iter().position(|&byte| byte < 0x80).unwrap_or(tail.len()),
    };
    if count < 256 {
        return 0;
    }
    let start = out.len();
    // The initial capacity already covers the worst case: three bytes
    // per source byte, including this previously unencoded prefix.
    out.resize(start + count * 3, 0);
    for (dst, &byte) in out[start..].as_chunks_mut::<3>().0.iter_mut().zip(&bytes[..count]) {
        let [high, low] = HEX_PAIRS[byte as usize];
        *dst = [b'%', high, low];
    }
    count
}

static STANDARD_PAIRS: [[u8; 2]; 4096] = base64_pairs(STANDARD);
static URL_SAFE_PAIRS: [[u8; 2]; 4096] = base64_pairs(URL_SAFE);

// Keep the large-input loop out of the small encoder's code path.
#[inline(never)]
fn encode_full_quanta(triples: &[[u8; 3]], pairs: &[[u8; 2]; 4096], out: &mut Vec<u8>) {
    // The checked capacity already covers these full quanta.
    out.resize(triples.len() * 4, 0);
    for (&[a, b, c], dst) in triples.iter().zip(out.as_chunks_mut::<4>().0) {
        let [a, b, c] = [a, b, c].map(usize::from);
        let [first, second] = pairs[(a << 4) | (b >> 4)];
        let [third, fourth] = pairs[((b & 15) << 8) | c];
        *dst = [first, second, third, fourth];
    }
}

fn buffer(len: usize) -> Result<Vec<u8>, EncodingError> {
    let mut out = Vec::new();
    out.try_reserve_exact(len).map_err(|_| EncodingError::TooLarge)?;
    Ok(out)
}

impl Encoding {
    /// Encode bytes as UTF-8, URL percent escapes, Base64, Base64URL or hex text.
    /// URL encoding preserves only ASCII letters, digits and `-._~`; a space becomes `%20`.
    /// For example, `Encoding::Url.encode(b"a+b")` returns `Ok("a%2Bb".to_owned())`.
    #[doc(alias = "urlencode")]
    #[doc(alias = "percent_encode")]
    #[doc(alias = "base64_encode")]
    #[doc(alias = "hex_encode")]
    pub fn encode(self, bytes: &[u8]) -> Result<String, EncodingError> {
        let capacity = match self {
            Self::Utf8 => Some(bytes.len()),
            Self::Hex => bytes.len().checked_mul(2),
            Self::Url => bytes.len().checked_mul(3),
            Self::Base64 | Self::Base64Url => bytes.len().div_ceil(3).checked_mul(4),
        };
        let capacity = capacity.ok_or(EncodingError::TooLarge)?;
        let literal = if self == Self::Url && bytes.len() >= 128 {
            url_literal_prefix(bytes)
        } else { 0 };
        let mut out = buffer(if self == Self::Url && literal == bytes.len() { literal } else { capacity })?;
        match self {
            Self::Utf8 => out.extend_from_slice(bytes),
            Self::Hex => {
                // The checked capacity is exactly two bytes per input.
                // Write fixed output pairs without growing the Vec per byte.
                out.resize(capacity, 0);
                for (pair, &b) in out.as_chunks_mut::<2>().0.iter_mut().zip(bytes) {
                    *pair = HEX_PAIRS[b as usize];
                }
            }
            Self::Url => {
                out.extend_from_slice(&bytes[..literal]);
                let rest = &bytes[literal..];
                let dense = if rest.len() >= 256 && rest[0] >= 0x80 && rest[15] >= 0x80 {
                    encode_non_ascii_url_prefix(rest, &mut out)
                } else { 0 };
                for &b in &rest[dense..] {
                    if url_literal(b) {
                        out.push(b);
                    } else {
                        let [high, low] = HEX_PAIRS[b as usize];
                        out.extend_from_slice(&[b'%', high, low]);
                    }
                }
            }
            Self::Base64 | Self::Base64Url => {
                let alphabet = if self == Self::Base64 { STANDARD } else { URL_SAFE };
                let (triples, tail) = bytes.as_chunks::<3>();
                if triples.len() < 128 {
                    for &[a, b, c] in triples {
                        let [a, b, c] = [a, b, c].map(usize::from);
                        out.extend_from_slice(&[
                            alphabet[a >> 2],
                            alphabet[((a & 3) << 4) | (b >> 4)],
                            alphabet[((b & 15) << 2) | (c >> 6)],
                            alphabet[c & 63],
                        ]);
                    }
                } else {
                    let pairs = if self == Self::Base64 { &STANDARD_PAIRS } else { &URL_SAFE_PAIRS };
                    encode_full_quanta(triples, pairs, &mut out);
                }
                if !tail.is_empty() {
                    let mut word = [0; 4];
                    word[1..=tail.len()].copy_from_slice(tail);
                    let bits = u32::from_be_bytes(word);
                    for i in 0..=tail.len() {
                        out.push(alphabet[((bits >> (18 - 6 * i)) & 63) as usize]);
                    }
                    if self == Self::Base64 {
                        out.extend_from_slice(&b"=="[..3 - tail.len()]);
                    }
                }
            }
        }
        String::from_utf8(out).map_err(|e| EncodingError::InvalidUtf8(e.utf8_error().valid_up_to()))
    }

    /// Decode UTF-8, URL percent escapes, Base64, Base64URL or hex to the original bytes.
    /// URL decoding copies all non-escaped bytes literally. Hex permits spaces, tabs and
    /// line breaks between byte pairs. Both Base64 alphabets ignore the same whitespace,
    /// accept complete or omitted padding, and reject mixed alphabets and nonzero pad bits.
    /// For example, `Encoding::Url.decode("%FF")` returns `Ok(vec![255])`.
    #[doc(alias = "urldecode")]
    #[doc(alias = "percent_decode")]
    #[doc(alias = "base64_decode")]
    #[doc(alias = "hex_decode")]
    pub fn decode(self, text: &str) -> Result<Vec<u8>, EncodingError> {
        let mut out = buffer(text.len())?;
        match self {
            Self::Utf8 => out.extend_from_slice(text.as_bytes()),
            Self::Hex => {
                let bytes = text.as_bytes();
                let mut offset = if bytes.len() >= 64
                    && bytes[..8].iter().all(|&b| HEX_DECODE[b as usize] <= 15)
                {
                    decode_hex_blocks(bytes, &mut out)
                } else { 0 };
                if bytes.len() - offset >= 32 {
                    offset += decode_hex_url_prefix(&bytes[offset..], self, &mut out);
                }
                decode_hex_scalar(&bytes[offset..], offset, &mut out)?;
            }
            Self::Url => {
                let bytes = text.as_bytes();
                let offset = if bytes.len() >= 32 {
                    decode_hex_url_prefix(bytes, self, &mut out)
                } else { 0 };
                decode_hex_url_scalar(&bytes[offset..], offset, self, &mut out)?;
            }
            Self::Base64 | Self::Base64Url => decode_base64(text, self, &mut out)?,
        }
        Ok(out)
    }
}

static HEX_DECODE: [u8; 256] = {
    let mut table = [255; 256];
    let mut i = 0;
    while i < 16 {
        if i < 10 {
            table[b'0' as usize + i] = i as u8;
        } else {
            table[b'A' as usize + i - 10] = i as u8;
            table[b'a' as usize + i - 10] = i as u8;
        }
        i += 1;
    }
    table
};

// Search complete words for a percent byte. The subtraction test
// detects whether any byte in a word equals zero after xor; locate
// the exact byte only in a matching word, preserving literal offsets.
#[inline(never)]
fn url_escape_offset(bytes: &[u8]) -> usize {
    let (words, tail) = bytes.as_chunks::<8>();
    const PERCENT: u64 = u64::from_ne_bytes([b'%'; 8]);
    const LOW: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = 0x8080_8080_8080_8080;
    for (i, word) in words.iter().enumerate() {
        let x = u64::from_ne_bytes(*word) ^ PERCENT;
        if x.wrapping_sub(LOW) & !x & HIGH != 0 {
            return i * 8 + word.iter().position(|&b| b == b'%').expect("matching word");
        }
    }
    words.len() * 8 + tail.iter().position(|&b| b == b'%').unwrap_or(tail.len())
}

// Arithmetic nibble classification in fixed-size blocks is independent
// of locale, and maps every other byte to the scalar parser's sentinel.
#[inline]
fn hex_lane(byte: u8) -> u8 {
    let decimal = byte.wrapping_sub(b'0');
    let letter = (byte | 0x20).wrapping_sub(b'a');
    if decimal <= 9 { decimal } else if letter <= 5 { letter + 10 } else { 255 }
}

// Keep dense block decoding out of the ordinary scalar/pair path.
#[inline(never)]
fn decode_hex_blocks(bytes: &[u8], out: &mut Vec<u8>) -> usize {
    let mut count = 0;
    for block in bytes.as_chunks::<64>().0 {
        let nibbles = block.map(hex_lane);
        if nibbles.iter().fold(0, |bits, &n| bits | n) > 15 {
            break;
        }
        let mut decoded = [0_u8; 32];
        for (out, &[high, low]) in decoded.iter_mut().zip(nibbles.as_chunks::<2>().0) {
            *out = (high << 4) | low;
        }
        out.extend_from_slice(&decoded);
        count += 64;
    }
    count
}

#[inline(never)]
fn decode_hex_url_prefix(bytes: &[u8], format: Encoding, out: &mut Vec<u8>) -> usize {
    if format == Encoding::Url {
        // A percent escape is the only special byte; copy the complete literal prefix.
        let offset = if bytes.len() >= 128 { url_escape_offset(bytes) } else { bytes.iter().position(|&b| b == b'%').unwrap_or(bytes.len()) };
        out.extend_from_slice(&bytes[..offset]);
        return offset + decode_url_escape_run(&bytes[offset..], out);
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let mut count = 0;
    for &[a, b] in pairs {
        let high = HEX_DECODE[usize::from(a)];
        let low = HEX_DECODE[usize::from(b)];
        // Fall back to the original parser at the start of the first unusual pair.
        if (high | low) == 255 {
            break;
        }
        out.push((high << 4) | low);
        count += 2;
    }
    count
}

// Dense percent-encoded text commonly consists of contiguous triples.
// Decode only complete, checked triples; the original parser resumes at
// the first non-triplet or invalid digit so exact error offsets survive.
fn decode_url_escape_run(bytes: &[u8], out: &mut Vec<u8>) -> usize {
    if bytes.len() < 24 || bytes[3] != b'%' || bytes[6] != b'%' {
        return 0;
    }
    let (blocks, _) = bytes.as_chunks::<12>();
    let mut count = 0;
    for &[p0, a0, b0, p1, a1, b1, p2, a2, b2, p3, a3, b3] in blocks {
        if ((p0 ^ b'%') | (p1 ^ b'%') | (p2 ^ b'%') | (p3 ^ b'%')) != 0 { break; }
        let (a0,b0) = (HEX_DECODE[a0 as usize], HEX_DECODE[b0 as usize]);
        let (a1,b1) = (HEX_DECODE[a1 as usize], HEX_DECODE[b1 as usize]);
        let (a2,b2) = (HEX_DECODE[a2 as usize], HEX_DECODE[b2 as usize]);
        let (a3,b3) = (HEX_DECODE[a3 as usize], HEX_DECODE[b3 as usize]);
        if (a0 | b0 | a1 | b1 | a2 | b2 | a3 | b3) > 15 { break; }
        out.extend_from_slice(&[(a0 << 4) | b0, (a1 << 4) | b1, (a2 << 4) | b2, (a3 << 4) | b3]);
        count += 12;
    }
    count
}

fn decode_hex_url_scalar(
    bytes: &[u8],
    offset: usize,
    format: Encoding,
    out: &mut Vec<u8>,
) -> Result<(), EncodingError> {
    use EncodingError::*;
    let mut input = bytes.iter().copied().enumerate().map(|(i, b)| (i + offset, b));
    while let Some((i, b)) = input.next() {
        let high = if format == Encoding::Url {
            if b != b'%' {
                out.push(b);
                continue;
            }
            let (j, digit) = input.next().ok_or(InvalidEscape(i))?;
            hex(digit).ok_or(InvalidEscape(j))?
        } else {
            if whitespace(b) {
                continue;
            }
            hex(b).ok_or(InvalidHexDigit(i))?
        };
        let low = match input.next() {
            Some((j, digit)) => hex(digit).ok_or(if format == Encoding::Url {
                InvalidEscape(j)
            } else {
                InvalidHexDigit(j)
            })?,
            None if format == Encoding::Url => return Err(InvalidEscape(i)),
            None => return Err(UnpairedHexDigit(i)),
        };
        out.push((high << 4) | low);
    }
    Ok(())
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|n| n as u8)
}

// Hex whitespace may separate complete byte pairs only. Keep the original
// URL scalar path independent and use its exact error order for Hex.
fn decode_hex_scalar(bytes: &[u8], offset: usize, out: &mut Vec<u8>) -> Result<(), EncodingError> {
    use EncodingError::*;
    let mut input = bytes.iter().copied().enumerate().map(|(i, b)| (i + offset, b));
    while let Some((i, b)) = input.next() {
        if whitespace(b) { continue; }
        let high = HEX_DECODE[b as usize];
        if high > 15 { return Err(InvalidHexDigit(i)); }
        let (j, b) = input.next().ok_or(UnpairedHexDigit(i))?;
        let low = HEX_DECODE[b as usize];
        if low > 15 { return Err(InvalidHexDigit(j)); }
        out.push((high << 4) | low);
    }
    Ok(())
}
fn whitespace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

const fn reverse_alphabet(alphabet: &[u8; 64]) -> [u8; 256] {
    let mut table = [u8::MAX; 256];
    let mut digit = 0;
    while digit < alphabet.len() {
        table[alphabet[digit] as usize] = digit as u8;
        digit += 1;
    }
    table
}

static STANDARD_DECODE: [u8; 256] = reverse_alphabet(STANDARD);
static URL_SAFE_DECODE: [u8; 256] = reverse_alphabet(URL_SAFE);

#[inline(always)]
fn decode_base64(text: &str, format: Encoding, out: &mut Vec<u8>) -> Result<(), EncodingError> {
    if text.len() < 32 {
        return decode_base64_scalar(text, format, out);
    }
    decode_base64_groups(text, format, out)
}

#[inline(never)]
fn decode_base64_groups(text: &str, format: Encoding, out: &mut Vec<u8>) -> Result<(), EncodingError> {
    let table = if format == Encoding::Base64 { &STANDARD_DECODE } else { &URL_SAFE_DECODE };
    let mut prefix = 0;
    for group in text.as_bytes().as_chunks::<4>().0 {
        let [a, b, c, d] = group.map(|byte| table[byte as usize]);
        // Valid digits are 0..=63. Whitespace, padding and every
        // other byte take the existing strict scalar path from the
        // beginning of this group with the original error positions.
        if a | b | c | d > 63 {
            break;
        }
        out.extend_from_slice(&[
            (a << 2) | (b >> 4),
            (b << 4) | (c >> 2),
            (c << 6) | d,
        ]);
        prefix += 4;
    }
    if prefix == text.len() {
        return Ok(());
    }
    // Every consumed byte was an ASCII alphabet digit, so the
    // suffix starts at a valid UTF-8 boundary and a fresh bit group.
    decode_base64_scalar(&text[prefix..], format, out).map_err(|error| {
        use EncodingError::*;
        match error {
            InvalidBase64Digit(i) => InvalidBase64Digit(prefix + i),
            IncompleteBase64(i) => IncompleteBase64(prefix + i),
            InvalidPadding(i) => InvalidPadding(prefix + i),
            NonZeroTail(i) => NonZeroTail(prefix + i),
            error => error,
        }
    })
}

#[inline(always)]
fn decode_base64_scalar(text: &str, format: Encoding, out: &mut Vec<u8>) -> Result<(), EncodingError> {
    use EncodingError::*;
    // Keep only the bits not yet emitted. After 1, 2, 3, 4 digits these are 6, 4, 2, 0.
    let mut pending = 0u16;
    let mut bits = 0;
    let mut padding = 0;
    let mut last = 0;
    for (i, b) in text.bytes().enumerate() {
        if whitespace(b) {
            continue;
        }
        if b == b'=' {
            let allowed = match bits {
                4 => 2,
                2 => 1,
                _ => 0,
            };
            if padding >= allowed {
                return Err(InvalidPadding(i));
            }
            padding += 1;
            continue;
        }
        if padding != 0 {
            return Err(InvalidPadding(i));
        }
        let digit = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' if format == Encoding::Base64 => 62,
            b'/' if format == Encoding::Base64 => 63,
            b'-' if format == Encoding::Base64Url => 62,
            b'_' if format == Encoding::Base64Url => 63,
            _ => return Err(InvalidBase64Digit(i)),
        };
        last = i;
        pending = (pending << 6) | u16::from(digit);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((pending >> bits) as u8);
            pending &= (1u16 << bits) - 1;
        }
    }
    if bits == 6 {
        return Err(IncompleteBase64(last));
    }
    if bits == 4 && padding == 1 {
        return Err(InvalidPadding(text.len()));
    }
    if pending != 0 {
        return Err(NonZeroTail(last));
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn long_hex_and_url_prefixes_preserve_scalar_decoding() {
    use EncodingError::*;
    let prefix = "aB".repeat(32);
    for tail in ["", "f", " f", "f ", " f \n", "\t\r\nff", "é", "f中", "?0", "0?"] {
        let input = format!("{prefix}{tail}");
        let mut expected = Vec::new();
        let reference = decode_hex_url_scalar(input.as_bytes(), 0, Encoding::Hex, &mut expected)
            .map(|()| expected);
        assert_eq!(Encoding::Hex.decode(&input), reference, "{input:?}");
    }
    for tail in ["", "%", "%f", "%ff", "%?0", "%0?", "%é", "中+%FF", "\0\r\n%00"] {
        let input = format!("{}{}", "日本語+ abc".repeat(8), tail);
        let mut expected = Vec::new();
        let reference = decode_hex_url_scalar(input.as_bytes(), 0, Encoding::Url, &mut expected)
            .map(|()| expected);
        assert_eq!(Encoding::Url.decode(&input), reference, "{input:?}");
    }
    let input = format!("{prefix}f ");
    assert_eq!(Encoding::Hex.decode(&input), Err(InvalidHexDigit(65)));
    let input = format!("{prefix}f");
    assert_eq!(Encoding::Hex.decode(&input), Err(UnpairedHexDigit(64)));
    assert_eq!(Encoding::Url.decode(&format!("{prefix}%")), Err(InvalidEscape(64)));
    assert_eq!(Encoding::Url.decode(&format!("{prefix}%é")), Err(InvalidEscape(65)));
}

#[cfg(test)]
#[test]
fn hex_and_url_encoders_match_each_byte_and_mixed_lengths() {
    fn reference(bytes: &[u8], url: bool) -> String {
        use std::fmt::Write;
        let mut text = String::new();
        for &b in bytes {
            if url && (b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~')) {
                text.push(char::from(b));
            } else {
                if url {
                    text.push('%');
                }
                write!(text, "{b:02X}").unwrap();
            }
        }
        text
    }
    for byte in 0..=u8::MAX {
        assert_eq!(Encoding::Hex.encode(&[byte]).unwrap(), reference(&[byte], false));
        assert_eq!(Encoding::Url.encode(&[byte]).unwrap(), reference(&[byte], true));
    }
    let data: Vec<u8> = (0..65_539).map(|n| (n * 37) as u8).collect();
    for len in [0, 1, 2, 3, 15, 16, 17, 255, 256, 257, 4095, 4096, 65539] {
        let bytes = &data[..len];
        for (encoding, url) in [(Encoding::Hex, false), (Encoding::Url, true)] {
            assert_eq!(encoding.encode(bytes).unwrap(), reference(bytes, url));
        }
    }
}

#[cfg(test)]
#[test]
fn url_literal_prefix_and_late_escape_keep_exact_encoding() {
    for len in [0, 1, 127, 128, 129, 255, 256, 4096] {
        let raw = b"AZaz09-._~".iter().copied().cycle().take(len).collect::<Vec<_>>();
        let literal = Encoding::Url.encode(&raw).unwrap();
        assert_eq!(literal.as_bytes(), raw);
        if len > 0 {
            for index in [0, len / 2, len - 1] {
                for (byte, escaped) in [(b' ', "%20"), (b'+', "%2B"), (b'%', "%25"), (0xff, "%FF")] {
                    let mut changed = raw.clone();
                    changed[index] = byte;
                    let result = Encoding::Url.encode(&changed).unwrap();
                    assert_eq!(result, format!("{}{escaped}{}", &literal[..index], &literal[index + 1..]));
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn base64_full_destination_groups_keep_byte_order_and_exact_length() {
    let mut bytes = Vec::with_capacity(3 * 65_536);
    for a in 0..=u8::MAX {
        for b in 0..=u8::MAX {
            bytes.extend_from_slice(&[a, b, a.wrapping_mul(37).wrapping_add(b)]);
        }
    }
    for (format, alphabet) in [(Encoding::Base64, STANDARD), (Encoding::Base64Url, URL_SAFE)] {
        let encoded = format.encode(&bytes).unwrap();
        assert_eq!(encoded.len(), 4 * 65_536);
        for (&[a, b, c], output) in bytes.as_chunks::<3>().0.iter().zip(encoded.as_bytes().as_chunks::<4>().0) {
            let word = (u32::from(a) << 16) | (u32::from(b) << 8) | u32::from(c);
            let expected = [18, 12, 6, 0].map(|shift| alphabet[((word >> shift) & 63) as usize]);
            assert_eq!(*output, expected);
        }
    }
}

#[cfg(test)]
#[test]
fn base64_full_triples_and_tails_match_the_previous_scalar_encoder() {
    fn original(bytes: &[u8], alphabet: &[u8; 64], padded: bool) -> String {
        let mut output = String::new();
        for chunk in bytes.chunks(3) {
            let mut word = [0; 4];
            word[1..=chunk.len()].copy_from_slice(chunk);
            let bits = u32::from_be_bytes(word);
            for i in 0..=chunk.len() {
                output.push(char::from(alphabet[((bits >> (18 - 6 * i)) & 63) as usize]));
            }
            if padded {
                for _ in chunk.len()..3 { output.push('='); }
            }
        }
        output
    }
    assert_eq!(Encoding::Base64.encode(&[0xfb, 0xff, 0xff]).unwrap(), "+///");
    assert_eq!(Encoding::Base64Url.encode(&[0xfb, 0xff, 0xff]).unwrap(), "-___");
    assert_eq!(Encoding::Base64.encode(b"f").unwrap(), "Zg==");
    assert_eq!(Encoding::Base64.encode(b"fo").unwrap(), "Zm8=");
    assert_eq!(Encoding::Base64Url.encode(b"f").unwrap(), "Zg");
    assert_eq!(Encoding::Base64Url.encode(b"fo").unwrap(), "Zm8");
    let mut seed = 0x1234_5678_u32;
    let bytes: Vec<u8> = (0..65_537).map(|_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    }).collect();
    for (format, alphabet, padded) in [
        (Encoding::Base64, STANDARD, true),
        (Encoding::Base64Url, URL_SAFE, false),
    ] {
        for len in (0..=512).chain([65_535, 65_536, 65_537]) {
            assert_eq!(format.encode(&bytes[..len]).unwrap(), original(&bytes[..len], alphabet, padded));
        }
        for first in 0..=u8::MAX {
            assert_eq!(format.encode(&[first]).unwrap(), original(&[first], alphabet, padded));
            for second in 0..=u8::MAX {
                let bytes = [first, second];
                assert_eq!(format.encode(&bytes).unwrap(), original(&bytes, alphabet, padded));
            }
        }
    }
}

#[cfg(test)]
#[test]
fn base64_full_group_decoder_keeps_original_errors_and_offsets() {
    fn reference(format: Encoding, text: &str) -> Result<Vec<u8>, EncodingError> {
        let mut out = buffer(text.len())?;
        decode_base64_scalar(text, format, &mut out)?;
        Ok(out)
    }
    for format in [Encoding::Base64, Encoding::Base64Url] {
        let mut seed = 0x51d8_baa1u32;
        let bytes: Vec<_> = (0..65537).map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        }).collect();
        for len in (0..=256).chain([4095, 4096, 4097, 65535, 65536, 65537]) {
            let text = format.encode(&bytes[..len]).unwrap();
            assert_eq!(format.decode(&text), Ok(bytes[..len].to_vec()));
            assert_eq!(format.decode(text.trim_end_matches('=')), Ok(bytes[..len].to_vec()));
            assert_eq!(format.decode(&text), reference(format, &text));
        }
        for size in [0, 1, 2, 3, 22, 23, 24, 25, 48, 49] {
            let text = format.encode(&bytes[..size]).unwrap();
            for position in 0..=text.len() {
                for code in 0..=127u8 {
                    let mut insert = text.clone();
                    insert.insert(position, char::from(code));
                    assert_eq!(format.decode(&insert), reference(format, &insert));
                    if position < text.len() {
                        let mut replaced = text.clone();
                        replaced.replace_range(position..position + 1, &char::from(code).to_string());
                        assert_eq!(format.decode(&replaced), reference(format, &replaced));
                    }
                }
                for non_ascii in [char::from(128), 'é', '中', '🚀'] {
                    let mut insert = text.clone();
                    insert.insert(position, non_ascii);
                    assert_eq!(format.decode(&insert), reference(format, &insert));
                }
            }
        }
        // Every possible two-digit tail and padding variation, after a
        // decoded full-group prefix. Include invalid nonzero unused bits.
        let alphabet = if format == Encoding::Base64 { STANDARD } else { URL_SAFE };
        for &a in alphabet {
            for &b in alphabet {
                let mut text = "AAAA".repeat(8);
                text.push(char::from(a));
                text.push(char::from(b));
                for suffix in ["", "=", "==", "===", " \t=\n= ", "=A"] {
                    let mut value = text.clone();
                    value.push_str(suffix);
                    assert_eq!(format.decode(&value), reference(format, &value));
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn url_escape_word_scan_preserves_every_byte_and_escape_offset() {
    for byte in 0..=u8::MAX {
        let mut bytes = [byte; 137];
        let reference = |b: &[u8]| b.iter().position(|&b| b == b'%').unwrap_or(b.len());
        assert_eq!(url_escape_offset(&bytes), reference(&bytes));
        for at in 0..bytes.len() {
            bytes[at] = b'%';
            assert_eq!(url_escape_offset(&bytes), reference(&bytes));
            bytes[at] = byte;
        }
    }
    for size in 0..256 {
        let mut bytes = vec![0x24; size];
        assert_eq!(url_escape_offset(&bytes), size);
        for at in 0..size {
            bytes[at] = b'%';
            assert_eq!(url_escape_offset(&bytes), at);
            bytes[at] = 0x24;
        }
    }
    for offset in [0,1,7,8,31,32,127,128,129,511,1023] {
        let prefix = "a".repeat(offset);
        assert_eq!(Encoding::Url.decode(&format!("{prefix}%FF")).unwrap().last(), Some(&255));
        assert!(Encoding::Url.decode(&format!("{prefix}%x0")).is_err());
    }
}

#[cfg(test)]
#[test]
fn hex_block_lanes_and_fallback_keep_exact_digits_and_positions() {
    for byte in 0..=255 {
        assert_eq!(hex_lane(byte), HEX_DECODE[byte as usize]);
        assert_eq!(hex(byte), (byte as char).to_digit(16).map(|n| n as u8));
    }
    for len in [31usize, 32, 63, 64, 65, 127, 128, 129, 257] {
        for i in 0..len {
            for bad in [" ", "\t", "\n", "x", "%", "é", "０"] {
                let mut text = "Ab".repeat(len.div_ceil(2));
                text.truncate(len);
                text.replace_range(i..i+1, bad);
                let mut scalar = Vec::new();
                let expected = decode_hex_url_scalar(text.as_bytes(), 0, Encoding::Hex, &mut scalar).map(|()| scalar);
                assert_eq!(Encoding::Hex.decode(&text), expected, "{len} {i} {bad:?}");
            }
        }
        let text = "0123456789ABCDEF".repeat(len.div_ceil(16));
        let text = &text[..len];
        let mut expected = Vec::new();
        let result = decode_hex_url_scalar(text.as_bytes(), 0, Encoding::Hex, &mut expected).map(|()| expected);
        assert_eq!(Encoding::Hex.decode(text), result);
    }
}

#[cfg(test)]
#[test]
fn url_encode_literal_words_keep_rfc_alphabet_and_first_escape() {
    // Each lane and byte value, with all three kinds of unreserved
    // neighbours. Cross-byte borrows must not change the result.
    for background in [b"abcdefgh", b"01234567", b"-._~AZ09"] {
        for lane in 0..8 {
            for byte in 0..=u8::MAX {
                let mut word = *background;
                word[lane] = byte;
                assert_eq!(literal_word(u64::from_ne_bytes(word)), word.iter().copied().all(url_literal));
            }
        }
    }
    for len in 0..=256 {
        let mut bytes = vec![b'a'; len];
        assert_eq!(url_literal_prefix(&bytes), len);
        for pos in 0..len {
            let saved = bytes[pos];
            bytes[pos] = b' ';
            assert_eq!(url_literal_prefix(&bytes), pos);
            let expected = "a".repeat(pos) + "%20" + &"a".repeat(len - pos - 1);
            assert_eq!(Encoding::Url.encode(&bytes).unwrap(), expected);
            bytes[pos] = saved;
        }
    }
    let mut seed = 1234u64;
    for _ in 0..32768 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let word = seed.to_ne_bytes();
        assert_eq!(literal_word(seed), word.iter().copied().all(url_literal));
    }
}

#[cfg(test)]
#[test]
fn url_dense_non_ascii_prefix_preserves_escape_bytes_and_mixed_suffix() {
    let reference = |bytes: &[u8]| {
        let mut out = String::new();
        use std::fmt::Write as _;
        for &byte in bytes {
            if url_literal(byte) { out.push(char::from(byte)); }
            else { write!(out, "%{byte:02X}").unwrap(); }
        }
        out
    };
    for len in [0,1,15,16,127,128,255,256,257,263,264,511,512,1023] {
        let dense: Vec<_> = (0..len).map(|i| 128 + (i % 128) as u8).collect();
        assert_eq!(Encoding::Url.encode(&dense).unwrap(), reference(&dense));
        for pos in 0..len {
            let mut mixed = dense.clone();
            mixed[pos] = b'a';
            assert_eq!(Encoding::Url.encode(&mixed).unwrap(), reference(&mixed));
            mixed[pos] = b' ';
            assert_eq!(Encoding::Url.encode(&mixed).unwrap(), reference(&mixed));
        }
        let mut leading = b"prefix-_.".to_vec();
        leading.extend(&dense);
        leading.extend(b"ending +%");
        assert_eq!(Encoding::Url.encode(&leading).unwrap(), reference(&leading));
    }
    let bytes = vec![0xe4;256];
    let mut out = b"prefix".to_vec();
    out.reserve(bytes.len()*3);
    assert_eq!(encode_non_ascii_url_prefix(&bytes, &mut out), 256);
    assert_eq!(out, [b"prefix".as_slice(), reference(&bytes).as_bytes()].concat());
    let before = out.clone();
    assert_eq!(encode_non_ascii_url_prefix(&bytes[..255], &mut out), 0);
    assert_eq!(out, before);
}

#[cfg(test)]
#[test]
fn dense_url_blocks_preserve_scalar_output_and_first_error() {
    let compare = |text: &str| {
        let mut expected = Vec::new();
        let result = decode_hex_url_scalar(text.as_bytes(), 0, Encoding::Url, &mut expected)
            .map(|_| expected);
        assert_eq!(Encoding::Url.decode(text), result);
    };
    let alphabet = *b"%09AFafg+ \nz/";
    for n in [24, 25, 31, 32, 33, 48, 255, 1024] {
        let mut text = "%Ab".repeat(n / 3);
        text.push_str(&"x".repeat(n % 3));
        for at in 0..n {
            for b in alphabet {
                let mut bytes = text.clone().into_bytes();
                bytes[at] = b;
                compare(&String::from_utf8(bytes).unwrap());
            }
        }
        compare(&format!("中文+{text}%"));
        compare(&format!("+{text}%A"));
        compare(&format!("{}{}%G0", "%00".repeat(n), "%ff".repeat(n)));
    }
    let mut seed = 713u64;
    for _ in 0..4096 {
        let mut text = "%E4%B8%AD".repeat(16);
        for _ in 0..8 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let at = (seed >> 32) as usize % text.len();
            text.replace_range(at..at+1, std::str::from_utf8(&[alphabet[seed as usize % alphabet.len()]]).unwrap());
        }
        compare(&text);
    }
}
