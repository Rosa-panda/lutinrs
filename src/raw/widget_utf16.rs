//! Measure Rust UTF-8 strings in the UTF-16 offsets Android text APIs use.

/// Exact UTF-16 code-unit count for a valid Rust string, without decoding
/// each scalar. Every non-continuation byte begins one unit; a four-byte
/// lead begins a supplementary scalar and contributes one additional unit.
pub(crate) fn units(text: &str) -> usize {
    let bytes = text.as_bytes();
    if bytes.len() < 32 {
        return text.encode_utf16().count();
    }
    if text.is_ascii() {
        return bytes.len();
    }
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let (groups, tail) = bytes.as_chunks::<8>();
    let mut count = bytes.len();
    for group in groups {
        let word = u64::from_ne_bytes(*group);
        // Bit 7 of each byte detects 10xxxxxx and 1111xxxx respectively.
        // Shifts into bit 7 never draw bits from a neighboring byte.
        let continuation = (word & !(word << 1)) & HIGH;
        let supplementary = (word & (word << 1) & (word << 2) & (word << 3)) & HIGH;
        count -= continuation.count_ones() as usize;
        count += supplementary.count_ones() as usize;
    }
    for &byte in tail {
        count -= usize::from(byte & 0xc0 == 0x80);
        count += usize::from(byte >= 0xf0);
    }
    count
}

/// Android's selection positions are UTF-16 offsets, not UTF-8 bytes.
/// Valid UTF-8 has between ceil(bytes/3) and bytes UTF-16 units. The common
/// early cursor/selection and clearly invalid large offsets need no scan.
pub(crate) fn selection_fits(text: &str, start: i32, end: i32) -> bool {
    if start < 0 || end < 0 {
        return false;
    }
    let required = start.max(end) as usize;
    let bytes = text.len();
    required <= bytes.div_ceil(3) || (required <= bytes && required <= units(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_unit_counts_match_std_across_every_scalar_and_word_boundary() {
        let mut bytes = [b'x'; 65];
        for scalar in 0..=0x10ffff {
            let Some(ch) = char::from_u32(scalar) else { continue; };
            let at = 24 + (scalar as usize & 7);
            let n = ch.len_utf8();
            ch.encode_utf8(&mut bytes[at..at+n]);
            let text = std::str::from_utf8(&bytes).unwrap();
            assert_eq!(units(text), text.encode_utf16().count(), "U+{scalar:04X}, byte {at}");
            bytes[at..at+n].fill(b'x');
        }
        for n in 0..100 {
            let text = "A\0é中😀\u{10ffff}".repeat(n);
            assert_eq!(units(&text), text.encode_utf16().count());
            assert_eq!(units(&"x".repeat(n)), n);
        }
    }

    #[test]
    fn selection_range_preserves_old_utf16_bounds_including_reversed_offsets() {
        for n in 0..24 {
            let text = "Aé中😀".repeat(n);
            let count = text.encode_utf16().count();
            for start in -1..=(text.len() as i32+1) {
                for end in [-1, 0, start, count as i32, count as i32+1, i32::MAX] {
                    let old = start >= 0 && end >= 0 && start.max(end) as usize <= count;
                    assert_eq!(selection_fits(&text, start, end), old);
                }
            }
        }
        let text = "中😀x".repeat(100_000);
        let count = text.encode_utf16().count() as i32;
        assert!(selection_fits(&text, 0, count));
        assert!(!selection_fits(&text, count+1, 0));
    }
}
