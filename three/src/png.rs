//! Minimal original RGB8 PNG encoder with uncompressed zlib blocks.
use crate::{StudioError, StudioImage};

pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}
pub(crate) fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // At most 5552 bytes between reductions keeps both sums in u32.
    for block in bytes.chunks(5552) {
        for &x in block {
            a += u32::from(x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}
pub(crate) fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], bytes: &[u8]) {
    out.extend((bytes.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(bytes);
    let checksum = crc32(&out[start..]);
    out.extend(checksum.to_be_bytes());
}

pub(crate) fn encode_rgb(image: &StudioImage) -> Result<Vec<u8>, StudioError> {
    let row = (image.width as usize)
        .checked_mul(3)
        .ok_or(StudioError::InvalidSize)?;
    let size = row
        .checked_mul(image.height as usize)
        .ok_or(StudioError::InvalidSize)?;
    if image.width == 0
        || image.height == 0
        || image.width > 4096
        || image.height > 4096
        || size > 3 * 4_194_304
        || size != image.rgb.len()
    {
        return Err(StudioError::InvalidSize);
    }
    let mut raw = Vec::with_capacity(size + image.height as usize);
    for scan in image.rgb.chunks(row) {
        raw.push(0);
        raw.extend(scan);
    }
    let mut compressed = Vec::with_capacity(raw.len() + raw.len().div_ceil(65535) * 5 + 6);
    compressed.extend([0x78, 0x01]); // RFC 1950: DEFLATE, 32 KiB, fastest
    let num = raw.len().div_ceil(65535);
    for (i, block) in raw.chunks(65535).enumerate() {
        compressed.push(u8::from(i + 1 == num)); // BFINAL, stored BTYPE
        let len = block.len() as u16;
        compressed.extend(len.to_le_bytes());
        compressed.extend((!len).to_le_bytes());
        compressed.extend(block);
    }
    compressed.extend(adler32(&raw).to_be_bytes());
    let mut out = Vec::with_capacity(compressed.len() + 128);
    out.extend(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = [0u8; 13];
    ihdr[..4].copy_from_slice(&image.width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&image.height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 2;
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"sRGB", &[0]); // perceptual rendering intent
    chunk(&mut out, b"IDAT", &compressed);
    chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checksums_known_vectors() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }
    #[test]
    fn stored_blocks_decode_to_exact_scanlines() {
        let image = StudioImage {
            width: 256,
            height: 256,
            rgb: (0..256 * 256 * 3).map(|i| (i % 251) as u8).collect(),
        };
        let png = encode_rgb(&image).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let mut pos = 8;
        let mut raw = Vec::new();
        while pos < png.len() {
            let n = u32::from_be_bytes(png[pos..pos + 4].try_into().unwrap()) as usize;
            assert_eq!(
                crc32(&png[pos + 4..pos + 8 + n]),
                u32::from_be_bytes(png[pos + 8 + n..pos + 12 + n].try_into().unwrap())
            );
            if &png[pos + 4..pos + 8] == b"IDAT" {
                let data = &png[pos + 8..pos + 8 + n];
                assert_eq!(&data[..2], &[0x78, 0x01]);
                let mut i = 2;
                loop {
                    let final_block = data[i] == 1;
                    assert!(data[i] <= 1);
                    let count = u16::from_le_bytes(data[i + 1..i + 3].try_into().unwrap());
                    assert_eq!(
                        u16::from_le_bytes(data[i + 3..i + 5].try_into().unwrap()),
                        !count
                    );
                    i += 5;
                    raw.extend(&data[i..i + usize::from(count)]);
                    i += usize::from(count);
                    if final_block {
                        break;
                    }
                }
                assert_eq!(i + 4, data.len());
                assert_eq!(
                    adler32(&raw),
                    u32::from_be_bytes(data[i..].try_into().unwrap())
                );
            }
            pos += 12 + n;
        }
        assert_eq!(pos, png.len());
        assert_eq!(raw.len(), 256 * 769);
        for (row, original) in raw.chunks(769).zip(image.rgb.chunks(768)) {
            assert_eq!(row[0], 0);
            assert_eq!(&row[1..], original);
        }
    }
}
