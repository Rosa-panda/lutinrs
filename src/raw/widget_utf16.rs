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
    if bytes.len() >= 512 { return units_wide(bytes); }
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

// Wide inputs use the same per-byte UTF-8 lead count as FontText. A
// 64-byte reduction fits in a byte; the compiler can vectorize these
// independent lanes without one population count per machine word.
#[inline(never)]
fn units_wide(bytes: &[u8]) -> usize {
    let (blocks, tail) = bytes.as_chunks::<64>();
    let count = |byte: u8| u8::from(byte & 0xc0 != 0x80) + u8::from(byte >= 0xf0);
    blocks.iter().map(|block| usize::from(block.iter().copied().map(count).sum::<u8>())).sum::<usize>()
        + tail.iter().copied().map(|byte| usize::from(count(byte))).sum::<usize>()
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
    if required <= bytes.div_ceil(3) { return true; }
    if required > bytes { return false; }
    // A short ASCII prefix gives a stronger lower bound for the rest of
    // a long editor buffer: p + ceil((bytes-p)/3) UTF-16 units. Do not
    // scan the entire buffer when its saved cursor is already provably
    // valid. Restrict the speculative scan to the first quarter; an
    // interior non-ASCII byte or late selection uses the existing count.
    if bytes >= 1024 && required.checked_mul(3).is_some_and(|n| {
        let prefix = (n - bytes).div_ceil(2);
        prefix <= bytes / 4 && text.as_bytes()[..prefix].is_ascii()
    }) {
        return true;
    }
    required <= units(text)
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
    fn wide_unit_counts_preserve_mixed_scalars_across_block_and_threshold_edges() {
        let sample = ["a", "é", "中", "😀", "\u{10ffff}", "\0", "\u{07ff}", "\u{0800}"];
        for prefix in 0..=128 {
            for suffix in 0..=64 {
                let mut text = "x".repeat(prefix);
                text.push_str(&sample.join("").repeat(31));
                text.push_str(&"y".repeat(suffix));
                assert_eq!(units(&text), text.encode_utf16().count());
                let mut text = "x".repeat(prefix + 448);
                text.push_str(&sample.join(""));
                text.push_str(&"y".repeat(suffix));
                assert_eq!(units(&text), text.encode_utf16().count());
            }
        }
        let mut seed = 0x12de_3456_789au64;
        for length in [127, 128, 255, 256, 511, 512, 1023, 1024, 4096] {
            let text: String = (0..length).map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                char::from_u32(((seed >> 32) % 0x110000) as u32).unwrap_or('x')
            }).collect();
            assert_eq!(units(&text), text.encode_utf16().count());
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

#[cfg(test)]
#[test]
fn long_selection_prefix_proof_matches_exact_utf16_at_every_offset() {
    let mut samples = Vec::new();
    for n in [1023, 1024, 1025, 2048, 4096] {
        samples.push("a".repeat(n));
        for at in [0, n / 8, n / 4, n - 1] {
            samples.push(format!("{}中{}", "a".repeat(at), "a".repeat(n-at-1)));
            samples.push(format!("{}😀{}", "a".repeat(at), "a".repeat(n-at-1)));
        }
    }
    samples.push("中文😀é".repeat(400));
    for text in samples {
        let units = text.encode_utf16().count() as i32;
        for required in 0..=text.len() as i32 + 1 {
            assert_eq!(selection_fits(&text, required, 0), required <= units);
            assert_eq!(selection_fits(&text, 0, required), required <= units);
        }
        assert!(!selection_fits(&text, -1, 0));
        assert!(!selection_fits(&text, 0, -1));
        assert!(!selection_fits(&text, i32::MAX, 0));
    }
}
