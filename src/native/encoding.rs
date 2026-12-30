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
        let mut out = buffer(capacity.ok_or(EncodingError::TooLarge)?)?;
        match self {
            Self::Utf8 => out.extend_from_slice(bytes),
            Self::Hex | Self::Url => {
                for &b in bytes {
                    if self == Self::Url {
                        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
                            out.push(b);
                            continue;
                        }
                        out.push(b'%');
                    }
                    out.push(HEX[(b >> 4) as usize]);
                    out.push(HEX[(b & 15) as usize]);
                }
            }
            Self::Base64 | Self::Base64Url => {
                let alphabet = if self == Self::Base64 { STANDARD } else { URL_SAFE };
                let (triples, tail) = bytes.as_chunks::<3>();
                for &[a, b, c] in triples {
                    let [a, b, c] = [a, b, c].map(usize::from);
                    out.extend_from_slice(&[
                        alphabet[a >> 2],
                        alphabet[((a & 3) << 4) | (b >> 4)],
                        alphabet[((b & 15) << 2) | (c >> 6)],
                        alphabet[c & 63],
                    ]);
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
            Self::Hex | Self::Url => {
                let bytes = text.as_bytes();
                let offset = if bytes.len() >= 32 {
                    decode_hex_url_prefix(bytes, self, &mut out)
                } else {
                    0
                };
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

#[inline(never)]
fn decode_hex_url_prefix(bytes: &[u8], format: Encoding, out: &mut Vec<u8>) -> usize {
    if format == Encoding::Url {
        // A percent escape is the only special byte; copy the complete literal prefix.
        let offset = bytes.iter().position(|&b| b == b'%').unwrap_or(bytes.len());
        out.extend_from_slice(&bytes[..offset]);
        return offset;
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
fn whitespace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

fn decode_base64(text: &str, format: Encoding, out: &mut Vec<u8>) -> Result<(), EncodingError> {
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
