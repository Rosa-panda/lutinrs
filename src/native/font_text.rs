//! Checked UTF-16 text for the native system-font fallback boundary.

const MAX_UTF16_UNITS: usize = 16_384;

/// A no-copy, bounded, well-formed UTF-16 input or remainder slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FontText<'text>(&'text [u16]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FontTextError {
    Empty,
    TooLong,
    InvalidUtf16,
    InvalidNativeRun,
    OutputTooSmall { required_units: usize },
}

// Blocks without surrogates are already valid. Decode one sparse
// surrogate-containing block (including a possible low surrogate across
// the boundary), then resume block checks. Dense supplementary text uses
// adjacent surrogate validation for a long remainder, or the standard
// decoder for a short one.
fn valid_font_utf16(units: &[u16]) -> bool {
    const BLOCK: usize = 64;
    let mut remaining = units;
    let mut previous_had_surrogate = false;
    while let Some((block, tail)) = remaining.split_first_chunk::<BLOCK>() {
        let has_surrogate = block.iter().fold(false, |found, &unit| {
            found | ((unit & 0xf800) == 0xd800)
        });
        if !has_surrogate {
            previous_had_surrogate = false;
            remaining = tail;
            continue;
        }
        if previous_had_surrogate {
            if remaining.len() >= 256 {
                return valid_dense_surrogates(remaining);
            }
            break;
        }
        previous_had_surrogate = true;
        // The last high surrogate, if any, is validated together with
        // the next unit. If the tail is empty the decoder rejects it.
        let count = BLOCK + usize::from((block[BLOCK - 1] & 0xfc00) == 0xd800 && !tail.is_empty());
        if char::decode_utf16(remaining[..count].iter().copied()).any(|c| c.is_err()) {
            return false;
        }
        remaining = &remaining[count..];
    }
    !char::decode_utf16(remaining.iter().copied()).any(|c| c.is_err())
}

// A well-formed UTF-16 sequence has a high surrogate exactly before
// each low surrogate. Compare those neighboring classifications in
// fixed, independently reducible blocks without decoding scalar values.
fn valid_dense_surrogates(units: &[u16]) -> bool {
    let high = |unit: u16| unit & 0xfc00 == 0xd800;
    let low = |unit: u16| unit & 0xfc00 == 0xdc00;
    let Some((&first, rest)) = units.split_first() else { return true };
    if low(first) || units.last().is_some_and(|&last| high(last)) { return false; }
    let (left, left_tail) = units[..units.len()-1].as_chunks::<64>();
    let (right, right_tail) = rest.as_chunks::<64>();
    left.iter().zip(right).all(|(a,b)| {
        a.iter().zip(b).fold(true, |valid, (&a,&b)| valid & (high(a) == low(b)))
    }) && left_tail.iter().zip(right_tail).all(|(&a,&b)| high(a) == low(b))
}

// The input is already valid UTF-8. Each non-continuation byte begins
// one UTF-16 unit, with one extra unit for a four-byte leading byte.
// Counting leads works even when a scalar straddles a block: no decoding
// or character boundary adjustment is needed for an entire text length.
#[inline(never)]
fn utf16_units_in_blocks(text: &str) -> usize {
    let (blocks, tail) = text.as_bytes().as_chunks::<64>();
    let count = |byte: u8| u8::from(byte & 0xc0 != 0x80) + u8::from(byte >= 0xf0);
    // Each byte contributes at most two, so a 64-byte sum fits in u8.
    let units: usize = blocks.iter().map(|block| {
        usize::from(block.iter().copied().map(count).sum::<u8>())
    }).sum();
    units + tail.iter().copied().map(|byte| usize::from(count(byte))).sum::<usize>()
}


// For valid UTF-8, a three-byte BMP scalar is the only way to use
// exactly three input bytes per UTF-16 unit. The already computed
// total length proves that every scalar is such a triple.
#[inline(never)]
fn write_three_byte_bmp(text: &str, active: &mut [u16]) {
    let (triples, _) = text.as_bytes().as_chunks::<3>();
    for (target, triple) in active.iter_mut().zip(triples) {
        *target = (u16::from(triple[0] & 0x0f) << 12)
            | (u16::from(triple[1] & 0x3f) << 6)
            | u16::from(triple[2] & 0x3f);
    }
}

impl<'text> FontText<'text> {
    pub fn new(units: &'text [u16]) -> Result<Self, FontTextError> {
        if units.is_empty() {
            return Err(FontTextError::Empty);
        }
        if units.len() > MAX_UTF16_UNITS {
            return Err(FontTextError::TooLong);
        }
        if !valid_font_utf16(units) {
            return Err(FontTextError::InvalidUtf16);
        }
        Ok(Self(units))
    }

    /// Encode Rust text into caller-owned scratch. A short buffer or
    /// invalid input length leaves every destination unit unchanged.
    pub fn encode_utf8(text: &str, buffer: &'text mut [u16]) -> Result<Self, FontTextError> {
        if text.is_empty() {
            return Err(FontTextError::Empty);
        }
        // An input longer than the allowed extension can be rejected
        // without walking arbitrarily large strings: UTF-8 uses at most
        // three bytes per UTF-16 unit for valid Unicode scalar values.
        if text.len() > MAX_UTF16_UNITS * 3 {
            return Err(FontTextError::TooLong);
        }
        let ascii = text.is_ascii();
        let required = if ascii {
            text.len()
        } else if text.len() >= 64 {
            utf16_units_in_blocks(text)
        } else {
            text.chars().map(char::len_utf16).sum::<usize>()
        };
        if required > MAX_UTF16_UNITS {
            return Err(FontTextError::TooLong);
        }
        let active = buffer.get_mut(..required).ok_or(FontTextError::OutputTooSmall { required_units: required })?;
        if required >= 32 && text.len() == required * 3 {
            write_three_byte_bmp(text, active);
            return Ok(Self(active));
        }
        if ascii {
            for (target, byte) in active.iter_mut().zip(text.bytes()) {
                *target = u16::from(byte);
            }
        } else {
            for (target, unit) in active.iter_mut().zip(text.encode_utf16()) {
                *target = unit;
            }
        }
        Ok(Self(active))
    }

    pub fn as_utf16(self) -> &'text [u16] {
        self.0
    }

    #[cfg(any(target_os = "android", test))]
    pub(super) fn after(self, count: u32) -> Result<Option<Self>, FontTextError> {
        let count = usize::try_from(count).map_err(|_| FontTextError::InvalidNativeRun)?;
        if count == 0 || count > self.0.len() {
            return Err(FontTextError::InvalidNativeRun);
        }
        let tail = &self.0[count..];
        if tail
            .first()
            .is_some_and(|first| (0xdc00..=0xdfff).contains(first))
        {
            return Err(FontTextError::InvalidNativeRun);
        }
        Ok((!tail.is_empty()).then_some(Self(tail)))
    }
}

impl core::fmt::Display for FontTextError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Empty => f.write_str("Pass nonempty text"),
            Self::TooLong => f.write_str("Split the text into runs of at most 16,384 UTF-16 units"),
            Self::InvalidUtf16 => f.write_str("Pass valid UTF-16 with no unpaired surrogates"),
            Self::InvalidNativeRun => f.write_str("Android reported a font run length that does not fit the text; stop matching this text"),
            Self::OutputTooSmall { required_units } => write!(f, "Pass a scratch buffer of at least {required_units} UTF-16 units"),
        }
    }
}
impl std::error::Error for FontTextError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_input_checks_size_before_writing_caller_scratch() {
        let mut scratch = [0xabcd; 5];
        assert_eq!(FontText::encode_utf8("中😀", &mut scratch[..2]),
            Err(FontTextError::OutputTooSmall { required_units: 3 }));
        assert_eq!(scratch, [0xabcd; 5]);
        let encoded = FontText::encode_utf8("中😀", &mut scratch).unwrap();
        assert_eq!(encoded.as_utf16(), [0x4e2d, 0xd83d, 0xde00]);
        assert_eq!(scratch[3..], [0xabcd; 2]);
        assert_eq!(FontText::encode_utf8("", &mut scratch), Err(FontTextError::Empty));
    }

    #[test]
    fn utf8_conversion_matches_std_at_all_widths_and_limits() {
        let ascii = "A".repeat(MAX_UTF16_UNITS);
        let bmp = "中".repeat(MAX_UTF16_UNITS);
        let supplementary = "😀".repeat(MAX_UTF16_UNITS / 2);
        for text in [
            "\0A\u{007f}\u{0080}\u{07ff}\u{0800}\u{d7ff}\u{e000}\u{ffff}\u{10000}\u{10ffff}",
            "Rust: 中文、日本語、😀",
            ascii.as_str(),
            bmp.as_str(),
            supplementary.as_str(),
        ] {
            let expected: Vec<_> = text.encode_utf16().collect();
            let mut buffer = vec![0xabcd; expected.len() + 3];
            let short = expected.len() - 1;
            assert_eq!(
                FontText::encode_utf8(text, &mut buffer[..short]),
                Err(FontTextError::OutputTooSmall { required_units: expected.len() })
            );
            assert!(buffer.iter().all(|&unit| unit == 0xabcd));
            assert_eq!(FontText::encode_utf8(text, &mut buffer).unwrap().as_utf16(), expected);
            assert_eq!(buffer[expected.len()..], [0xabcd; 3]);
        }
        for text in [format!("{ascii}x"), format!("{bmp}x"), format!("{supplementary}x")] {
            let mut buffer = [0xabcd; 2];
            assert_eq!(FontText::encode_utf8(&text, &mut buffer), Err(FontTextError::TooLong));
            assert_eq!(buffer, [0xabcd; 2]);
        }
    }

    #[test]
    fn three_byte_bmp_fast_path_matches_std_for_every_scalar_and_mixed_fallback() {
        let all: Vec<char> = (0x800..=0xffff).filter_map(char::from_u32).collect();
        let mut scratch = vec![0xabcd; MAX_UTF16_UNITS + 3];
        for chars in all.chunks(MAX_UTF16_UNITS) {
            let text: String = chars.iter().collect();
            let expected: Vec<_> = text.encode_utf16().collect();
            assert_eq!(text.len(), expected.len() * 3);
            scratch.fill(0xabcd);
            assert_eq!(FontText::encode_utf8(&text, &mut scratch[..expected.len() - 1]),
                Err(FontTextError::OutputTooSmall { required_units: expected.len() }));
            assert!(scratch.iter().all(|&unit| unit == 0xabcd));
            assert_eq!(FontText::encode_utf8(&text, &mut scratch).unwrap().as_utf16(), expected);
            assert!(scratch[expected.len()..].iter().all(|&unit| unit == 0xabcd));
        }
        // Every non-three-byte scalar has a strictly smaller byte/unit
        // ratio; inserting one anywhere must retain the std decoder.
        for count in [31, 32, 33, 63, 64, 65, 1024] {
            for at in [0, count / 2, count] {
                for ch in ['x', '\0', 'é', '😀', '\u{10ffff}'] {
                    let text = format!("{}{ch}{}", "中".repeat(at), "日".repeat(count - at));
                    let expected: Vec<_> = text.encode_utf16().collect();
                    assert_ne!(text.len(), expected.len() * 3);
                    scratch.fill(0xabcd);
                    assert_eq!(FontText::encode_utf8(&text, &mut scratch).unwrap().as_utf16(), expected);
                    assert!(scratch[expected.len()..].iter().all(|&unit| unit == 0xabcd));
                }
            }
        }
    }

    #[test]
    fn utf8_length_blocks_match_every_scalar_and_split_boundary() {
        // Every valid scalar, including the two surrogate-adjacent BMP
        // endpoints and the highest supplementary scalar.
        let all: String = (0..=0x10ffff).filter_map(char::from_u32).collect();
        assert_eq!(utf16_units_in_blocks(&all), all.encode_utf16().count());
        for pad in 0..=64 {
            for ch in ['A', '\u{80}', '\u{7ff}', '\u{800}', '\u{d7ff}',
                '\u{e000}', '中', '😀', '\u{10ffff}'] {
                for suffix in ["", "é", "中😀a", "中😀a".repeat(32).as_str()] {
                    let text = format!("{}{ch}{suffix}", "a".repeat(pad));
                    let expected: Vec<_> = text.encode_utf16().collect();
                    assert_eq!(utf16_units_in_blocks(&text), expected.len());
                    let mut buffer = vec![0xabcd; expected.len() + 1];
                    let short = expected.len() - 1;
                    assert_eq!(FontText::encode_utf8(&text, &mut buffer[..short]),
                        Err(FontTextError::OutputTooSmall { required_units: expected.len() }));
                    assert!(buffer.iter().all(|&unit| unit == 0xabcd));
                    assert_eq!(FontText::encode_utf8(&text, &mut buffer).unwrap().as_utf16(), expected);
                    assert_eq!(buffer[expected.len()], 0xabcd);
                }
            }
        }
    }

    #[test]
    fn validated_remainders_never_split_surrogate_pairs() {
        let units = [u16::from(b'A'), 0xd83d, 0xde00, u16::from(b'B')];
        let text = FontText::new(&units).unwrap();
        assert_eq!(text.after(0), Err(FontTextError::InvalidNativeRun));
        assert_eq!(text.after(2), Err(FontTextError::InvalidNativeRun));
        assert_eq!(text.after(5), Err(FontTextError::InvalidNativeRun));
        assert_eq!(text.after(1).unwrap().unwrap().as_utf16(), &units[1..]);
        assert_eq!(text.after(3).unwrap().unwrap().as_utf16(), &units[3..]);
        assert_eq!(text.after(4), Ok(None));
        assert_eq!(FontText::new(&[0xd83d]), Err(FontTextError::InvalidUtf16));
        assert_eq!(FontText::new(&[]), Err(FontTextError::Empty));
        assert_eq!(
            FontText::new(&[0; MAX_UTF16_UNITS + 1]),
            Err(FontTextError::TooLong)
        );
    }
}

#[cfg(test)]
#[test]
fn font_utf16_bmp_block_scan_preserves_strict_surrogate_validation() {
    fn reference(units: &[u16]) -> bool {
        !char::decode_utf16(units.iter().copied()).any(|c| c.is_err())
    }
    for raw in 0..=u16::MAX {
        for pos in [0, 3, 4, 31, 63, 64, 127, 128] {
            let mut units = [0x4e2d; 129];
            units[pos] = raw;
            assert_eq!(valid_font_utf16(&units), reference(&units));
        }
    }
    for len in [1, 63, 64, 65, 127, 128, 129, MAX_UTF16_UNITS] {
        for raw in [0, 0x41, 0x4e2d, 0xd7ff, 0xe000, 0xffff] {
            let units = vec![raw; len];
            assert_eq!(FontText::new(&units).unwrap().as_utf16(), units);
        }
    }
    for pos in [0, 3, 4, 62, 63, 64, 127, 128] {
        for a in [0x41, 0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000] {
            for b in [0x41, 0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000] {
                let mut units = [0x4e2d; 131];
                units[pos] = a;
                units[pos + 1] = b;
                assert_eq!(FontText::new(&units).is_ok(), reference(&units));
            }
        }
    }
    // Valid pairs can straddle the block boundary, and a valid earlier
    // pair must not hide a malformed unit in a later resumed block.
    for start in [0, 1, 3, 31, 62, 63, 64, 65, 127, 128, 191, 192] {
        for second in [256, 319, 320, 511, 512, 1023] {
            let mut units = vec![0x4e2d; 2048];
            units[start] = 0xd83d;
            units[start + 1] = 0xde80;
            units[second] = 0xd800;
            units[second + 1] = 0xdc00;
            assert!(valid_font_utf16(&units));
            for bad in [second - 1, second, second + 1, second + 2, 2047] {
                let previous = units[bad];
                units[bad] = 0xdfff;
                assert_eq!(valid_font_utf16(&units), reference(&units));
                units[bad] = previous;
            }
            units[second + 1] = 0x4e2d;
            assert!(!valid_font_utf16(&units));
        }
    }
    let mut seed = 0x1357_2468_u32;
    for len in [17, 63, 64, 65, 127, 128, 129, 1024] {
        for _ in 0..512 {
            let mut units = vec![0; len];
            for unit in &mut units {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *unit = (seed >> 16) as u16;
            }
            assert_eq!(FontText::new(&units).is_ok(), reference(&units));
        }
    }
    assert_eq!(FontText::new(&[]), Err(FontTextError::Empty));
    assert_eq!(FontText::new(&vec![0; MAX_UTF16_UNITS+1]), Err(FontTextError::TooLong));
}

#[cfg(test)]
#[test]
fn dense_utf16_adjacency_validation_matches_decoder() {
    let reference = |units: &[u16]| !char::decode_utf16(units.iter().copied()).any(|c| c.is_err());
    for n in [0, 1, 63, 64, 65, 127, 128, 129, 255, 256, 257, 1024, MAX_UTF16_UNITS] {
        let mut units = [0xd83d, 0xde00].repeat(n / 2);
        if n % 2 == 1 { units.push(0x4e2d); }
        assert!(valid_dense_surrogates(&units));
        assert_eq!(valid_font_utf16(&units), reference(&units));
        for at in [0, 1, 62, 63, 64, 65, 127, 128, 255, 256, n.saturating_sub(1)] {
            if at >= n { continue; }
            let original = units[at];
            for bad in [0x41, 0xd7ff, 0xd800, 0xdbff, 0xdc00, 0xdfff, 0xe000] {
                units[at] = bad;
                assert_eq!(valid_dense_surrogates(&units), reference(&units), "len={n}, at={at}");
                assert_eq!(valid_font_utf16(&units), reference(&units), "len={n}, at={at}");
            }
            units[at] = original;
        }
    }
    let mut seed = 239u64;
    for _ in 0..4096 {
        let mut units = Vec::new();
        for _ in 0..512 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            match seed >> 61 {
                0..=3 => units.extend_from_slice(&[0xd800 | ((seed >> 16) as u16 & 0x3ff), 0xdc00 | (seed as u16 & 0x3ff)]),
                _ => units.push((seed as u16) & 0x7fff),
            }
        }
        assert!(valid_dense_surrogates(&units));
        let at = ((seed >> 32) as usize) % units.len();
        units[at] = (seed >> 16) as u16;
        assert_eq!(valid_dense_surrogates(&units), reference(&units));
        assert_eq!(valid_font_utf16(&units), reference(&units));
    }
}
