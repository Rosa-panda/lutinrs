//! Checked projection of app-owned Android-style P010 semiplanar storage.
use super::YuvCrop;
#[cfg(target_os = "android")]
use super::{HardwareWrite, PixelFormat};

#[derive(Clone, Copy, Debug)]
pub struct P010Rows<'a> {
    pub bytes: &'a [u8],
    pub stride_bytes: usize,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum P010Error {
    InvalidDimensions,
    InvalidCrop,
    InvalidStride,
    LayoutOverflow,
    TruncatedInput,
    IncompatibleDestination,
    DestinationTooSmall { required_words: usize },
}

impl core::fmt::Display for P010Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for P010Error {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum P010RgbaMatrix {
    Bt601Limited,
    Bt709Limited,
    Bt2020NonConstantLimited,
    Bt601Full,
    Bt709Full,
    Bt2020NonConstantFull,
}

impl P010RgbaMatrix {
    fn luma_scale_bias(self) -> (i32, i32) {
        match self {
            Self::Bt601Limited | Self::Bt709Limited | Self::Bt2020NonConstantLimited => {
                (4783, 2048 - 4783 * 64)
            }
            Self::Bt601Full | Self::Bt709Full | Self::Bt2020NonConstantFull => (4096, 2048),
        }
    }

    fn offsets(self, cb: u16, cr: u16) -> [i32; 3] {
        let u = i32::from(cb) - 512;
        let v = i32::from(cr) - 512;
        // Q12 coefficients follow each standard's non-constant-luminance
        // matrix. Limited and full ranges use different chroma denominators.
        match self {
            Self::Bt601Limited => [6557 * v, -1609 * u - 3340 * v, 8287 * u],
            Self::Bt709Limited => [7365 * v, -876 * u - 2189 * v, 8678 * u],
            Self::Bt2020NonConstantLimited => [6896 * v, -770 * u - 2672 * v, 8799 * u],
            Self::Bt601Full => [5743 * v, -1410 * u - 2925 * v, 7258 * u],
            Self::Bt709Full => [6450 * v, -767 * u - 1917 * v, 7601 * u],
            Self::Bt2020NonConstantFull => [6040 * v, -674 * u - 2340 * v, 7706 * u],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct P010View<'a> {
    y: P010Rows<'a>,
    uv: P010Rows<'a>,
    crop: YuvCrop,
}

impl<'a> P010View<'a> {
    /// Borrow a Y plane and Cb/Cr interleaved plane. Dimensions describe
    /// the full allocation; odd crop origins retain their chroma phase.
    pub fn new(
        width: usize,
        height: usize,
        crop: YuvCrop,
        y: P010Rows<'a>,
        uv: P010Rows<'a>,
    ) -> Result<Self, P010Error> {
        if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            return Err(P010Error::InvalidDimensions);
        }
        check_crop(crop, width, height)?;
        let row_bytes = width.checked_mul(2).ok_or(P010Error::LayoutOverflow)?;
        validate_plane(y, row_bytes, height)?;
        validate_plane(uv, row_bytes, height / 2)?;
        Ok(Self { y, uv, crop })
    }

    pub fn dimensions(self) -> (usize, usize) {
        (
            self.crop.right - self.crop.left,
            self.crop.bottom - self.crop.top,
        )
    }

    pub fn crop(self) -> YuvCrop {
        self.crop
    }

    /// Borrow a smaller absolute luma rectangle without copying either
    /// plane, resampling chroma, or converting through 8-bit pixels.
    pub fn subcrop(self, crop: YuvCrop) -> Result<Self, P010Error> {
        if !self.crop.contains_nonempty(crop) {
            return Err(P010Error::InvalidCrop);
        }
        // The original validated planes are retained. Conversion translates
        // from absolute luma coordinates to the original Cb/Cr cells.
        Ok(Self { crop, ..self })
    }

    fn read_at(self, x: usize, y: usize) -> [u16; 3] {
        let luma = y * self.y.stride_bytes + x * 2;
        let chroma = (y / 2) * self.uv.stride_bytes + (x / 2) * 4;
        [
            sample_word(self.y.bytes, luma),
            sample_word(self.uv.bytes, chroma),
            sample_word(self.uv.bytes, chroma + 2),
        ]
    }

    /// Y, Cb and Cr up to 1023. The low six bits are storage padding.
    pub fn sample(self, x: usize, y: usize) -> Option<[u16; 3]> {
        let (width, height) = self.dimensions();
        if x >= width || y >= height {
            return None;
        }
        Some(self.read_at(self.crop.left + x, self.crop.top + y))
    }

    /// Convert to native 10:10:10:2 words without an 8-bit intermediate.
    /// This chooses the Y′CbCr matrix and numerical range only. Transfer
    /// decoding, tone mapping and chromatic adaptation are outside this API.
    /// Alpha is set to opaque; destination stride is measured in u32 words.
    pub fn to_rgba10(
        self,
        matrix: P010RgbaMatrix,
        output: &mut [u32],
        stride_words: usize,
    ) -> Result<usize, P010Error> {
        convert_to_rgba10(
            self.crop,
            matrix,
            output,
            stride_words,
            |x, y| sample_word(self.y.bytes, y * self.y.stride_bytes + x * 2),
            |x, y| {
                let offset = y * self.uv.stride_bytes + x * 4;
                [
                    sample_word(self.uv.bytes, offset),
                    sample_word(self.uv.bytes, offset + 2),
                ]
            },
        )
    }
    /// Convert directly into an exclusive CPU lock on a matching Android
    /// packed RGBA10 allocation, without a temporary RGB frame.
    #[cfg(target_os = "android")]
    pub fn to_hardware_rgba10(
        self,
        matrix: P010RgbaMatrix,
        target: &mut HardwareWrite<'_>,
    ) -> Result<(), P010Error> {
        convert_to_hardware_rgba10(
            self.crop,
            matrix,
            target,
            |x, y| sample_word(self.y.bytes, y * self.y.stride_bytes + x * 2),
            |x, y| {
                let offset = y * self.uv.stride_bytes + x * 4;
                [
                    sample_word(self.uv.bytes, offset),
                    sample_word(self.uv.bytes, offset + 2),
                ]
            },
        )
    }
}

pub(super) fn check_crop(crop: YuvCrop, width: usize, height: usize) -> Result<(), P010Error> {
    if crop.left >= crop.right
        || crop.top >= crop.bottom
        || crop.right > width
        || crop.bottom > height
    {
        return Err(P010Error::InvalidCrop);
    }
    Ok(())
}

// Callers have validated the crop and both input plane bounds.
pub(super) fn convert_to_rgba10(
    crop: YuvCrop,
    matrix: P010RgbaMatrix,
    output: &mut [u32],
    stride_words: usize,
    read_luma: impl Fn(usize, usize) -> u16,
    read_chroma: impl Fn(usize, usize) -> [u16; 2],
) -> Result<usize, P010Error> {
    let (width, height) = (crop.right - crop.left, crop.bottom - crop.top);
    if stride_words < width {
        return Err(P010Error::InvalidStride);
    }
    let required = (height - 1)
        .checked_mul(stride_words)
        .and_then(|n| n.checked_add(width))
        .ok_or(P010Error::LayoutOverflow)?;
    let output = output
        .get_mut(..required)
        .ok_or(P010Error::DestinationTooSmall {
            required_words: required,
        })?;
    convert_pixels(crop, matrix, read_luma, read_chroma, |x, row, word| {
        output[row * stride_words + x] = word;
    });
    Ok(required)
}

#[cfg(target_os = "android")]
pub(super) fn convert_to_hardware_rgba10(
    crop: YuvCrop,
    matrix: P010RgbaMatrix,
    target: &mut HardwareWrite<'_>,
    read_luma: impl Fn(usize, usize) -> u16,
    read_chroma: impl Fn(usize, usize) -> [u16; 2],
) -> Result<(), P010Error> {
    let layout = target.layout();
    let (width, height) = (crop.right - crop.left, crop.bottom - crop.top);
    if layout.format() != PixelFormat::Rgba1010102
        || (layout.width(), layout.height()) != (width, height)
    {
        return Err(P010Error::IncompatibleDestination);
    }
    let stride = layout.stride_bytes();
    let length = (height - 1)
        .checked_mul(stride)
        .and_then(|n| n.checked_add(layout.row_bytes()))
        .ok_or(P010Error::LayoutOverflow)?;
    let bytes = target
        .native_write_bytes(length)
        .ok_or(P010Error::IncompatibleDestination)?;
    convert_pixels(crop, matrix, read_luma, read_chroma, |x, row, word| {
        let offset = row * stride + x * 4;
        for (slot, byte) in bytes[offset..offset + 4].iter_mut().zip(word.to_le_bytes()) {
            slot.write(byte);
        }
    });
    Ok(())
}

fn convert_pixels(
    crop: YuvCrop,
    matrix: P010RgbaMatrix,
    read_luma: impl Fn(usize, usize) -> u16,
    read_chroma: impl Fn(usize, usize) -> [u16; 2],
    mut write_word: impl FnMut(usize, usize, u32),
) {
    let height = crop.bottom - crop.top;
    let luma = matrix.luma_scale_bias();
    let mut row = 0;
    // A crop starting on an odd row must not reuse that row's chroma
    // for the next (even) row.
    if crop.top & 1 != 0 {
        convert_rows::<1>(crop, row, matrix, luma, &read_luma, &read_chroma, &mut write_word);
        row += 1;
    }
    while height - row >= 2 {
        convert_rows::<2>(crop, row, matrix, luma, &read_luma, &read_chroma, &mut write_word);
        row += 2;
    }
    if row < height {
        convert_rows::<1>(crop, row, matrix, luma, &read_luma, &read_chroma, &mut write_word);
    }
}

// Each internal writer addresses its destination by (x, row).
// Adjacent even/odd source rows share chroma in 4:2:0.
fn convert_rows<const ROWS: usize>(
    crop: YuvCrop,
    row: usize,
    matrix: P010RgbaMatrix,
    (luma_scale, luma_bias): (i32, i32),
    read_luma: &impl Fn(usize, usize) -> u16,
    read_chroma: &impl Fn(usize, usize) -> [u16; 2],
    write_word: &mut impl FnMut(usize, usize, u32),
) {
    let y = crop.top + row;
    let width = crop.right - crop.left;
    let mut pixel = |x: usize, offsets: [i32; 3]| {
        let absolute = crop.left + x;
        for lane in 0..ROWS {
            let luma = luma_scale * i32::from(read_luma(absolute, y + lane)) + luma_bias;
            let code = |offset: i32| ((luma + offset) >> 12).clamp(0, 1023) as u32;
            let word = (3 << 30) | (code(offsets[2]) << 20) | (code(offsets[1]) << 10) | code(offsets[0]);
            write_word(x, row + lane, word);
        }
    };
    let offsets = |x: usize| {
        let [cb, cr] = read_chroma((crop.left + x) / 2, y / 2);
        matrix.offsets(cb, cr)
    };
    // Consume a cropped odd-origin pixel first. The middle then uses
    // exactly one chroma cell per two columns, without a parity branch
    // on every pixel. An odd final pixel has its own valid chroma cell.
    let mut x = 0;
    if width != 0 && crop.left & 1 != 0 {
        pixel(0, offsets(0));
        x = 1;
    }
    while width - x >= 2 {
        let pair = offsets(x);
        pixel(x, pair);
        pixel(x + 1, pair);
        x += 2;
    }
    if x < width {
        pixel(x, offsets(x));
    }
}

fn validate_plane(plane: P010Rows<'_>, visible: usize, rows: usize) -> Result<(), P010Error> {
    if plane.stride_bytes < visible || !plane.stride_bytes.is_multiple_of(2) {
        return Err(P010Error::InvalidStride);
    }
    let end = (rows - 1)
        .checked_mul(plane.stride_bytes)
        .and_then(|offset| offset.checked_add(visible))
        .ok_or(P010Error::LayoutOverflow)?;
    if end > plane.bytes.len() {
        return Err(P010Error::TruncatedInput);
    }
    Ok(())
}

fn sample_word(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) >> 6
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::PackedRgba10;

    fn write(bytes: &mut [u8], offset: usize, sample: u16) {
        bytes[offset..offset + 2].copy_from_slice(&((sample << 6) | 0x3f).to_le_bytes());
    }

    #[test]
    fn p010_nested_subcrop_reads_original_nonuniform_chroma_without_padding() {
        let mut y = [0; 56];
        for row in 0..4 {
            for col in 0..6 {
                write(&mut y, row * 14 + col * 2, 200 + (row * 10 + col) as u16);
            }
        }
        let mut uv = [0; 28];
        for row in 0..2 {
            for col in 0..3 {
                write(&mut uv, row * 14 + col * 4, 510 + (row * 25 + col * 9) as u16);
                write(&mut uv, row * 14 + col * 4 + 2, 480 + (row * 11 + col * 8) as u16);
            }
        }
        let parent = P010View::new(6, 4, YuvCrop { left: 1, top: 0, right: 6, bottom: 4 },
            P010Rows { bytes: &y, stride_bytes: 14 },
            P010Rows { bytes: &uv, stride_bytes: 14 }).unwrap();
        let middle = parent.subcrop(YuvCrop { left: 2, top: 1, right: 6, bottom: 4 }).unwrap();
        let bounds = YuvCrop { left: 3, top: 1, right: 6, bottom: 4 };
        let tile = middle.subcrop(bounds).unwrap();
        assert_eq!(tile.crop(), bounds);
        assert!(matches!(middle.subcrop(parent.crop()), Err(P010Error::InvalidCrop)));
        for row in 0..3 {
            for col in 0..3 {
                assert_eq!(tile.sample(col, row), parent.sample(col + 2, row + 1));
            }
        }
        let mut full = [0_u32; 20];
        parent.to_rgba10(P010RgbaMatrix::Bt709Limited, &mut full, 5).unwrap();
        let mut cropped = [0x5a; 12];
        assert_eq!(tile.to_rgba10(P010RgbaMatrix::Bt709Limited, &mut cropped, 4), Ok(11));
        for row in 0..3 {
            let offset = (row + 1) * 5 + 2;
            assert_eq!(&cropped[row * 4..row * 4 + 3], &full[offset..offset + 3]);
            assert_eq!(cropped[row * 4 + 3], 0x5a);
        }
    }

    #[test]
    fn checks_full_plane_lengths_and_preserves_odd_crop_chroma_phase() {
        let mut y = [0; 18];
        for row in 0..2 {
            for j in 0..4 {
                write(&mut y, row * 10 + j * 2, if j < 2 { 64 } else { 940 });
            }
        }
        let mut uv = [0; 8];
        for i in [0, 2, 4, 6] {
            write(&mut uv, i, 512);
        }
        let crop = YuvCrop {
            left: 1,
            top: 1,
            right: 4,
            bottom: 2,
        };
        let rows = P010Rows {
            bytes: &y,
            stride_bytes: 10,
        };
        let chroma = P010Rows {
            bytes: &uv,
            stride_bytes: 8,
        };
        assert!(matches!(
            P010View::new(
                4,
                2,
                crop,
                P010Rows {
                    bytes: &y[..17],
                    ..rows
                },
                chroma
            ),
            Err(P010Error::TruncatedInput),
        ));
        let view = P010View::new(4, 2, crop, rows, chroma).unwrap();
        assert_eq!(view.sample(0, 0), Some([64, 512, 512]));
        assert_eq!(view.sample(1, 0), Some([940, 512, 512]));
        assert_eq!(view.sample(3, 0), None);
        let mut output = [0x77; 4];
        assert_eq!(
            view.to_rgba10(P010RgbaMatrix::Bt2020NonConstantLimited, &mut output, 4),
            Ok(3)
        );
        assert_eq!(
            PackedRgba10::from_word(output[0]),
            PackedRgba10 {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 3
            }
        );
        assert_eq!(
            PackedRgba10::from_word(output[1]),
            PackedRgba10 {
                red: 1023,
                green: 1023,
                blue: 1023,
                alpha: 3
            }
        );
        assert_eq!(output[3], 0x77);
    }
    #[test]
    fn fixed_point_matches_reference_for_chromatic_odd_crop() {
        let mut y = [0; 32];
        let mut uv = [0; 16];
        for n in 0..16 {
            write(&mut y, n * 2, [64, 310, 540, 940][n % 4]);
        }
        let chroma = [[672, 480], [334, 640], [420, 352], [581, 670]];
        for (n, [cb, cr]) in chroma.into_iter().enumerate() {
            write(&mut uv, n * 4, cb);
            write(&mut uv, n * 4 + 2, cr);
        }
        let view = P010View::new(
            4,
            4,
            YuvCrop {
                left: 1,
                top: 1,
                right: 4,
                bottom: 4,
            },
            P010Rows {
                bytes: &y,
                stride_bytes: 8,
            },
            P010Rows {
                bytes: &uv,
                stride_bytes: 8,
            },
        )
        .unwrap();
        assert_eq!(view.sample(0, 0), Some([310, 672, 480]));
        assert_eq!(view.sample(1, 0), Some([540, 334, 640]));
        assert_eq!(view.sample(0, 1), Some([310, 420, 352]));
        for (matrix, kr, kb, full) in [
            (P010RgbaMatrix::Bt601Limited, 0.299, 0.114, false),
            (P010RgbaMatrix::Bt709Limited, 0.2126, 0.0722, false),
            (P010RgbaMatrix::Bt2020NonConstantLimited, 0.2627, 0.0593, false),
            (P010RgbaMatrix::Bt601Full, 0.299, 0.114, true),
            (P010RgbaMatrix::Bt709Full, 0.2126, 0.0722, true),
            (P010RgbaMatrix::Bt2020NonConstantFull, 0.2627, 0.0593, true),
        ] {
            let mut output = [0x123; 12];
            assert_eq!(
                view.to_rgba10(matrix, &mut output[..10], 4),
                Err(P010Error::DestinationTooSmall { required_words: 11 })
            );
            assert_eq!(output, [0x123; 12]);
            assert_eq!(view.to_rgba10(matrix, &mut output, 4), Ok(11));
            for (i, word) in output.into_iter().enumerate() {
                let (x, row) = (i % 4, i / 4);
                if x == 3 {
                    assert_eq!(word, 0x123);
                    continue;
                }
                let [luma, cb, cr] = view.sample(x, row).unwrap().map(f64::from);
                let (black, luma_extent, chroma_extent) = if full {
                    (0.0, 1023.0, 1023.0)
                } else {
                    (64.0, 876.0, 896.0)
                };
                let l = (luma - black) / luma_extent;
                let (cb, cr) = ((cb - 512.0) / chroma_extent, (cr - 512.0) / chroma_extent);
                let (r, b) = (l + 2.0 * (1.0 - kr) * cr, l + 2.0 * (1.0 - kb) * cb);
                let g = (l - kr * r - kb * b) / (1.0 - kr - kb);
                let pixel = PackedRgba10::from_word(word);
                for (actual, reference) in [pixel.red, pixel.green, pixel.blue]
                    .into_iter()
                    .zip([r, g, b])
                {
                    let expected = (reference.clamp(0.0, 1.0) * 1023.0).round() as u16;
                    assert!(actual.abs_diff(expected) <= 1);
                }
                assert_eq!(pixel.alpha, 3);
            }
        }
    }
    #[test]
    fn paired_rows_match_row_major_pixels_and_keep_stride_padding() {
        use std::cell::Cell;
        for matrix in [
            P010RgbaMatrix::Bt601Limited,
            P010RgbaMatrix::Bt709Limited,
            P010RgbaMatrix::Bt2020NonConstantLimited,
            P010RgbaMatrix::Bt601Full,
            P010RgbaMatrix::Bt709Full,
            P010RgbaMatrix::Bt2020NonConstantFull,
        ] {
            let (scale, bias) = matrix.luma_scale_bias();
            for left in 0..4 {
                for top in 0..4 {
                    for width in 1..=7 {
                        for height in 1..=7 {
                            let crop = YuvCrop { left, top, right: left + width, bottom: top + height };
                            let stride = width + 3;
                            let y = |x, row| ((x * 257 + row * 173) & 1023) as u16;
                            let uv = |x, row| [
                                ((x * 357 + row * 81 + 137) & 1023) as u16,
                                ((x * 79 + row * 183 + 691) & 1023) as u16,
                            ];
                            let chroma_reads = Cell::new(0);
                            let mut packed = vec![0xdeadbeef; height * stride];
                            let mut reference = packed.clone();
                            convert_to_rgba10(crop, matrix, &mut packed, stride, y, |x, row| {
                                chroma_reads.set(chroma_reads.get() + 1);
                                uv(x, row)
                            }).unwrap();
                            for row in 0..height {
                                for col in 0..width {
                                    let [cb, cr] = uv((left + col) / 2, (top + row) / 2);
                                    let [r, g, b] = matrix.offsets(cb, cr).map(|offset| {
                                        ((scale * i32::from(y(left + col, top + row)) + bias + offset) >> 12)
                                            .clamp(0, 1023) as u32
                                    });
                                    reference[row * stride + col] = (3 << 30) | (b << 20) | (g << 10) | r;
                                }
                            }
                            let chroma_cols = (left + width - 1) / 2 - left / 2 + 1;
                            let chroma_rows = (top + height - 1) / 2 - top / 2 + 1;
                            assert_eq!(chroma_reads.get(), chroma_cols * chroma_rows);
                            assert_eq!(packed, reference);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn horizontal_pairs_keep_chroma_read_order_and_pixel_write_order() {
        use std::cell::RefCell;
        for left in 0..4 {
            for top in 0..4 {
                for width in 1..=8 {
                    for height in 1..=8 {
                        let crop = YuvCrop { left, top, right: left + width, bottom: top + height };
                        let chroma = RefCell::new(Vec::new());
                        let written = RefCell::new(Vec::new());
                        convert_pixels(crop, P010RgbaMatrix::Bt709Limited, |_, _| 512, |x, y| {
                            chroma.borrow_mut().push((x, y));
                            [512, 512]
                        }, |x, row, _| written.borrow_mut().push((x, row)));
                        let mut expected_chroma = Vec::new();
                        let mut expected_writes = Vec::new();
                        let mut row = 0;
                        while row < height {
                            let lanes = if (top + row) & 1 == 0 && height - row >= 2 { 2 } else { 1 };
                            for x in 0..width {
                                if x == 0 || (left + x) & 1 == 0 {
                                    expected_chroma.push(((left + x) / 2, (top + row) / 2));
                                }
                                for lane in 0..lanes {
                                    expected_writes.push((x, row + lane));
                                }
                            }
                            row += lanes;
                        }
                        assert_eq!(chroma.into_inner(), expected_chroma);
                        assert_eq!(written.into_inner(), expected_writes);
                    }
                }
            }
        }
    }

}
