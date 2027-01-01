//! Checked CPU buffer geometry. Public for native renderer integration and
//! host-side stride/overflow verification without device-specific pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Rgba8888,
    Rgbx8888,
    /// R in bits 0..9, G in 10..19, B in 20..29, and A in 30..31.
    Rgba1010102,
    /// Native little-endian IEEE binary16 R, G, B and A.
    RgbaF16,
    Rgb565,
    Other(i32),
}
impl From<i32> for PixelFormat {
    fn from(n: i32) -> Self {
        match n {
            1 => Self::Rgba8888,
            2 => Self::Rgbx8888,
            0x2b => Self::Rgba1010102,
            0x16 => Self::RgbaF16,
            4 => Self::Rgb565,
            v => Self::Other(v),
        }
    }
}
impl PixelFormat {
    pub fn bytes_per_pixel(self) -> Option<usize> {
        match self {
            Self::Rgba8888 | Self::Rgbx8888 | Self::Rgba1010102 => Some(4),
            Self::RgbaF16 => Some(8),
            Self::Rgb565 => Some(2),
            Self::Other(_) => None,
        }
    }
    #[cfg(target_os = "android")]
    pub(crate) fn raw(self) -> Option<i32> {
        match self {
            Self::Rgba8888 => Some(1),
            Self::Rgbx8888 => Some(2),
            Self::Rgba1010102 => Some(0x2b),
            Self::RgbaF16 => Some(0x16),
            Self::Rgb565 => Some(4),
            Self::Other(_) => None,
        }
    }
}
/// Nonempty rectangle in buffer pixels. Right and bottom edges are exclusive.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
impl PixelRect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Option<Self> {
        (left >= 0 && top >= 0 && right > left && bottom > top).then_some(Self {
            left,
            top,
            right,
            bottom,
        })
    }
    pub fn x(self) -> core::ops::Range<usize> {
        self.left as usize..self.right as usize
    }
    pub fn y(self) -> core::ops::Range<usize> {
        self.top as usize..self.bottom as usize
    }
    pub fn covers(self, other: Self) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }
    pub fn fits_in(self, width: usize, height: usize) -> bool {
        Self::new(self.left, self.top, self.right, self.bottom).is_some()
            && self.right as usize <= width
            && self.bottom as usize <= height
    }
}
const _: () = {
    assert!(core::mem::size_of::<PixelRect>() == 16);
    assert!(core::mem::offset_of!(PixelRect, left) == 0);
    assert!(core::mem::offset_of!(PixelRect, top) == 4);
    assert!(core::mem::offset_of!(PixelRect, right) == 8);
    assert!(core::mem::offset_of!(PixelRect, bottom) == 12);
};

/// Check before C allocation or acquire-fence ownership transfer. Stride can
/// differ between buffers; damage is expressed in visible pixels.
#[cfg(any(target_os = "android", test))]
#[cfg_attr(not(feature = "graphics"), allow(dead_code))]
pub(crate) fn damage_count(
    previous: Option<BufferLayout>,
    next: BufferLayout,
    rectangles: &[PixelRect],
) -> Option<u32> {
    let previous = previous?;
    if !(1..=8).contains(&rectangles.len())
        || (previous.width(), previous.height(), previous.format())
            != (next.width(), next.height(), next.format())
        || rectangles
            .iter()
            .any(|r| !r.fits_in(next.width(), next.height()))
    {
        return None;
    }
    Some(rectangles.len() as u32)
}
#[cfg(test)]
#[test]
fn partial_damage_requires_a_known_compatible_previous_frame() {
    let a = BufferLayout::new(8, 6, 8, PixelFormat::Rgba8888).unwrap();
    let b = BufferLayout::new(8, 6, 16, PixelFormat::Rgba8888).unwrap();
    let resized = BufferLayout::new(9, 6, 16, PixelFormat::Rgba8888).unwrap();
    let reformatted = BufferLayout::new(8, 6, 16, PixelFormat::Rgb565).unwrap();
    let rect = PixelRect::new(6, 4, 8, 6).unwrap();
    let outside = PixelRect::new(6, 4, 9, 6).unwrap();
    assert_eq!(damage_count(Some(a), b, &[rect]), Some(1));
    assert_eq!(damage_count(Some(a), b, &[rect; 8]), Some(8));
    assert_eq!(damage_count(None, b, &[rect]), None);
    assert_eq!(damage_count(Some(a), b, &[]), None);
    assert_eq!(damage_count(Some(a), b, &[rect; 9]), None);
    assert_eq!(damage_count(Some(a), b, &[rect, outside]), None);
    assert_eq!(damage_count(Some(a), resized, &[rect]), None);
    assert_eq!(damage_count(Some(a), reformatted, &[rect]), None);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferLayout {
    width: usize,
    height: usize,
    stride_pixels: usize,
    format: PixelFormat,
    row_bytes: usize,
    stride_bytes: usize,
    total_bytes: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayoutError {
    InvalidDimensions,
    InvalidDataLength,
    UnsupportedFormat,
    Overflow,
}
impl core::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidDimensions => f.write_str("Pass a width and height greater than zero"),
            Self::InvalidDataLength => f.write_str("Pass pixel data whose length is exactly stride times height for this format"),
            Self::UnsupportedFormat => f.write_str("Use RGBA_8888, RGBX_8888, RGB_565 or RGBA_F16 for CPU pixel access"),
            Self::Overflow => f.write_str("The size does not fit in memory; use a smaller width or height"),
        }
    }
}
impl std::error::Error for LayoutError {}
impl BufferLayout {
    /// Stride counts pixels, not bytes. Reject unsupported CPU formats,
    /// invalid geometry and address-range overflow before pointer arithmetic.
    pub fn new(
        width: i32,
        height: i32,
        stride_pixels: i32,
        format: PixelFormat,
    ) -> Result<Self, LayoutError> {
        if width <= 0 || height <= 0 || stride_pixels < width {
            return Err(LayoutError::InvalidDimensions);
        }
        let (width, height, stride_pixels) =
            (width as usize, height as usize, stride_pixels as usize);
        let bpp = format
            .bytes_per_pixel()
            .ok_or(LayoutError::UnsupportedFormat)?;
        let row_bytes = width.checked_mul(bpp).ok_or(LayoutError::Overflow)?;
        let stride_bytes = stride_pixels
            .checked_mul(bpp)
            .ok_or(LayoutError::Overflow)?;
        let total_bytes = stride_bytes
            .checked_mul(height)
            .filter(|size| *size <= isize::MAX as usize)
            .ok_or(LayoutError::Overflow)?;
        Ok(Self {
            width,
            height,
            stride_pixels,
            format,
            row_bytes,
            stride_bytes,
            total_bytes,
        })
    }
    pub fn width(self) -> usize {
        self.width
    }
    pub fn height(self) -> usize {
        self.height
    }
    pub fn stride_pixels(self) -> usize {
        self.stride_pixels
    }
    pub fn format(self) -> PixelFormat {
        self.format
    }
    pub fn row_bytes(self) -> usize {
        self.row_bytes
    }
    pub fn stride_bytes(self) -> usize {
        self.stride_bytes
    }
    /// Tight input byte length, excluding native row padding.
    pub fn packed_bytes(self) -> usize {
        self.row_bytes * self.height
    }
    pub fn is_tightly_packed(self) -> bool {
        self.row_bytes == self.stride_bytes
    }
    pub fn total_bytes(self) -> usize {
        self.total_bytes
    }
    /// The visible row range excludes padding, which may have undefined bytes.
    pub fn visible_row(self, row: usize) -> Option<core::ops::Range<usize>> {
        if row >= self.height {
            return None;
        }
        let offset = row * self.stride_bytes;
        Some(offset..offset + self.row_bytes)
    }

    /// Visible byte span for a rectangle-relative row, excluding padding.
    pub fn visible_region_row(self, rect: PixelRect, row: usize) -> Option<core::ops::Range<usize>> {
        if !rect.fits_in(self.width, self.height) || row >= rect.y().len() {
            return None;
        }
        let full = self.visible_row(rect.y().start + row)?;
        let bpp = self.format.bytes_per_pixel()?;
        let x = rect.x();
        Some(full.start + x.start * bpp..full.start + x.end * bpp)
    }

    /// A multi-row ROI forms one initialized visible byte span only when
    /// each row covers the complete native stride. Cropped or padded rows
    /// must remain separate even if all their visible pixels are valid.
    #[cfg(any(target_os = "android", test))]
    pub(super) fn contiguous_visible_region(self, rect: PixelRect) -> Option<core::ops::Range<usize>> {
        let rows = rect.y().len();
        if rows < 2 {
            return None;
        }
        let first = self.visible_region_row(rect, 0)?;
        if first.len() != self.stride_bytes {
            return None;
        }
        let last = self.visible_region_row(rect, rows - 1)?;
        let bytes = first.len().checked_mul(rows)?;
        let end = first.start.checked_add(bytes)?;
        if end != last.end || end > self.total_bytes {
            return None;
        }
        Some(first.start..end)
    }
}
/// Copy exactly the visible packed image. Tight strides take one memcpy,
/// padded strides copy only initialized rows, leaving padding undefined.
/// # Safety
/// destination is writable for each checked visible native row, source is
/// nonoverlapping and the caller owns exclusive access for this copy.
#[cfg(any(target_os = "android", test))]
pub(super) unsafe fn copy_packed_visible(
    layout: BufferLayout,
    destination: core::ptr::NonNull<u8>,
    source: &[u8],
) -> Result<(), LayoutError> {
    if source.len() != layout.packed_bytes() {
        return Err(LayoutError::InvalidDataLength);
    }
    if layout.is_tightly_packed() {
        unsafe {
            core::ptr::copy_nonoverlapping(source.as_ptr(), destination.as_ptr(), source.len());
        }
    } else {
        for (row, bytes) in source.chunks_exact(layout.row_bytes()).enumerate() {
            let start = row * layout.stride_bytes();
            unsafe {
                core::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    destination.as_ptr().add(start),
                    bytes.len(),
                );
            }
        }
    }
    Ok(())
}
/// Copy the platform-selected redraw bounds from a complete visible frame.
/// Validates the entire source footprint before touching the destination.
///
/// # Safety
/// The destination is writable for its validated native layout, does not
/// overlap the source, and is exclusively held by the caller.
#[cfg(any(target_os = "android", test))]
pub(super) unsafe fn copy_visible_redraw(
    layout: BufferLayout,
    destination: core::ptr::NonNull<u8>,
    redraw: Option<PixelRect>,
    source: &[u8],
    source_stride: usize,
) -> Result<(), LayoutError> {
    let span = required_strided_span(layout.row_bytes(), layout.height(), source_stride)?;
    if source.len() < span {
        return Err(LayoutError::InvalidDataLength);
    }
    let (x, y) = if let Some(rect) = redraw {
        if !rect.fits_in(layout.width(), layout.height()) {
            return Err(LayoutError::InvalidDimensions);
        }
        let bpp = layout.row_bytes() / layout.width();
        let x = rect.x();
        (x.start * bpp..x.end * bpp, rect.y())
    } else {
        (0..layout.row_bytes(), 0..layout.height())
    };

    let start = y.start * source_stride + x.start;
    // SAFETY: full frame footprint was checked and the region is in bounds.
    unsafe { copy_redraw_rows(layout, destination, x, y, source, source_stride, start) };
    Ok(())
}

/// Initialize every RGBA8888 pixel in the selected redraw, without touching
/// padding or reading any previous destination data.
///
/// # Safety
/// The destination has the complete validated native layout and is
/// exclusively writable by the caller during this operation.
#[cfg(any(target_os = "android", test))]
pub(super) unsafe fn fill_rgba8888_redraw(
    layout: BufferLayout,
    destination: core::ptr::NonNull<u8>,
    redraw: Option<PixelRect>,
    rgba: [u8; 4],
) -> Result<(), LayoutError> {
    use core::mem::MaybeUninit;
    if layout.format() != PixelFormat::Rgba8888 {
        return Err(LayoutError::UnsupportedFormat);
    }
    let (x, y) = if let Some(rect) = redraw {
        if !rect.fits_in(layout.width(), layout.height()) {
            return Err(LayoutError::InvalidDimensions);
        }
        let x = rect.x();
        (x.start * 4..x.end * 4, rect.y())
    } else {
        (0..layout.row_bytes(), 0..layout.height())
    };
    let row = x.len();
    let stride = layout.stride_bytes();
    let start = y.start * stride + x.start;
    // Byte fills can use the standard library's bulk memset for small
    // contiguous redraws. Padded/cropped rows retain the original pixel
    // fill: repeated short memsets regressed on native ARM64 Linux.
    let uniform = row == stride && (256..=64 * 1024).contains(&(row * y.len()))
        && rgba.iter().all(|&channel| channel == rgba[0]);
    let rgba = rgba.map(MaybeUninit::new);
    let fill = |offset: usize, len: usize| {
        // SAFETY: offset and len are from the already validated layout
        // and redraw; MaybeUninit does not read the destination. The
        // short-lived slice is exclusive and contains entire RGBA pixels.
        let bytes = unsafe {
            core::slice::from_raw_parts_mut(destination.as_ptr().add(offset).cast::<MaybeUninit<u8>>(), len)
        };
        if uniform {
            bytes.fill(rgba[0]);
        } else {
            bytes.as_chunks_mut::<4>().0.fill(rgba);
        }
    };
    if row == stride {
        fill(start, row * y.len());
    } else {
        for line in 0..y.len() {
            fill(start + line * stride, row);
        }
    }
    Ok(())
}

/// Copy a source tile whose origin is the upper left of the target region.
/// Validate the full strided input and target geometry before any write.
/// # Safety
/// The destination is exclusive and writable for its native layout and
/// shares no overlapping storage with source.
#[cfg(any(target_os = "android", test))]
pub(super) unsafe fn copy_redraw_tile(
    layout: BufferLayout,
    destination: core::ptr::NonNull<u8>,
    rect: PixelRect,
    source: &[u8],
    source_stride: usize,
) -> Result<(), LayoutError> {
    if !rect.fits_in(layout.width(), layout.height()) {
        return Err(LayoutError::InvalidDimensions);
    }
    let bpp = layout.row_bytes() / layout.width();
    let x = rect.x();
    let x = x.start * bpp..x.end * bpp;
    let y = rect.y();
    let span = required_strided_span(x.len(), y.len(), source_stride)?;
    if source.len() < span {
        return Err(LayoutError::InvalidDataLength);
    }
    // SAFETY: the input footprint and destination region were checked above.
    unsafe { copy_redraw_rows(layout, destination, x, y, source, source_stride, 0) };
    Ok(())
}

/// # Safety
/// Validated nonoverlapping source/destination. The source contains every
/// x.len()-byte row starting at source_origin and at most y.len() rows;
/// x and y denote a checked rectangle in the native destination.
#[cfg(any(target_os = "android", test))]
unsafe fn copy_redraw_rows(
    layout: BufferLayout,
    destination: core::ptr::NonNull<u8>,
    x: core::ops::Range<usize>,
    y: core::ops::Range<usize>,
    source: &[u8],
    source_stride: usize,
    source_origin: usize,
) {
    let row_bytes = x.len();
    let destination_origin = y.start * layout.stride_bytes() + x.start;
    if row_bytes == layout.stride_bytes() && row_bytes == source_stride {
        let len = row_bytes * y.len();
        unsafe {
            core::ptr::copy_nonoverlapping(
                source.as_ptr().add(source_origin), destination.as_ptr().add(destination_origin), len,
            );
        }
    } else {
        for row in 0..y.len() {
            unsafe {
                core::ptr::copy_nonoverlapping(
                    source.as_ptr().add(source_origin + row * source_stride),
                    destination.as_ptr().add(destination_origin + row * layout.stride_bytes()),
                    row_bytes,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn redraw_tile_matches_region_row_copy_for_packed_and_padded_planes() {
        for format in [PixelFormat::Rgba8888, PixelFormat::Rgbx8888,
            PixelFormat::Rgba1010102, PixelFormat::RgbaF16, PixelFormat::Rgb565] {
            for width in 1..=5 {
                for height in 1..=5 {
                    for padding in 0..=2 {
                        let layout = BufferLayout::new(width, height, width + padding, format).unwrap();
                        for top in 0..height {
                            for bottom in top + 1..=height {
                                for left in 0..width {
                                    for right in left + 1..=width {
                                        let rect = PixelRect::new(left, top, right, bottom).unwrap();
                                        let row_bytes = layout.visible_region_row(rect, 0).unwrap().len();
                                        let rows = rect.y().len();
                                        for stride in [row_bytes, row_bytes + 3] {
                                            let len = required_strided_span(row_bytes, rows, stride).unwrap();
                                            let source: Vec<_> = (0..len).map(|i| i as u8).collect();
                                            let mut expected = vec![0xdd; layout.total_bytes()];
                                            for y in 0..rows {
                                                expected[layout.visible_region_row(rect, y).unwrap()]
                                                    .copy_from_slice(&source[y * stride..y * stride + row_bytes]);
                                            }
                                            let mut actual = vec![0xdd; layout.total_bytes()];
                                            let bits = core::ptr::NonNull::new(actual.as_mut_ptr()).unwrap();
                                            assert_eq!(unsafe { copy_redraw_tile(layout, bits, rect, &source[..len - 1], stride) },
                                                Err(LayoutError::InvalidDataLength));
                                            assert!(actual.iter().all(|&b| b == 0xdd));
                                            unsafe { copy_redraw_tile(layout, bits, rect, &source, stride) }.unwrap();
                                            assert_eq!(actual, expected);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn redraw_tile_uses_local_origin_and_cannot_touch_neighbor_pixels_or_padding() {
        let layout = BufferLayout::new(5, 4, 7, PixelFormat::Rgba8888).unwrap();
        let tile = PixelRect::new(1, 1, 4, 3).unwrap();
        let source: Vec<u8> = (0..28).collect(); // 16 byte pitch, 12 bytes in last row.
        let mut destination = [0xdd; 112];
        let bits = core::ptr::NonNull::new(destination.as_mut_ptr()).unwrap();
        assert_eq!(
            unsafe { copy_redraw_tile(layout, bits, tile, &source[..27], 16) },
            Err(LayoutError::InvalidDataLength)
        );
        assert!(unsafe { copy_redraw_tile(layout, bits, tile, &source, 11) }.is_err());
        assert!(unsafe {
            copy_redraw_tile(layout, bits, PixelRect::new(0, 0, 6, 1).unwrap(), &source, 28)
        }.is_err());
        assert_eq!(destination, [0xdd; 112]);
        unsafe { copy_redraw_tile(layout, bits, tile, &source, 16) }.unwrap();
        for (i, byte) in destination.into_iter().enumerate() {
            let (row, column) = (i / 28, i % 28);
            assert_eq!(byte, if (1..3).contains(&row) && (4..16).contains(&column) {
                source[(row - 1) * 16 + column - 4]
            } else { 0xdd });
        }
    }

    #[test]
    fn visible_redraw_copies_only_actual_bounds_and_rejects_short_source() {
        let layout = BufferLayout::new(5, 4, 7, PixelFormat::Rgba8888).unwrap();
        let rect = PixelRect::new(1, 1, 4, 3).unwrap();
        let source: Vec<u8> = (0..92).collect(); // Stride 24, no final padding.
        let mut destination = [0xdd; 112];
        let bits = core::ptr::NonNull::new(destination.as_mut_ptr()).unwrap();
        assert_eq!(
            unsafe { copy_visible_redraw(layout, bits, Some(rect), &source[..91], 24) },
            Err(LayoutError::InvalidDataLength)
        );
        assert_eq!(destination, [0xdd; 112]);
        unsafe { copy_visible_redraw(layout, bits, Some(rect), &source, 24) }.unwrap();
        for (i, byte) in destination.into_iter().enumerate() {
            let (row, column) = (i / 28, i % 28);
            let expected = if (1..3).contains(&row) && (4..16).contains(&column) {
                source[row * 24 + column]
            } else {
                0xdd
            };
            assert_eq!(byte, expected);
        }
    }

    #[test]
    fn visible_redraw_handles_contiguous_rows_and_whole_frame() {
        let layout = BufferLayout::new(2, 3, 2, PixelFormat::Rgba8888).unwrap();
        let mut destination = [0u8; 24];
        let source = [7u8; 24];
        let bits = core::ptr::NonNull::new(destination.as_mut_ptr()).unwrap();
        let row = PixelRect::new(0, 1, 2, 2).unwrap();
        unsafe { copy_visible_redraw(layout, bits, Some(row), &source, 8) }.unwrap();
        assert_eq!(&destination[..8], &[0; 8]);
        assert_eq!(&destination[8..16], &[7; 8]);
        assert_eq!(&destination[16..], &[0; 8]);
        unsafe { copy_visible_redraw(layout, bits, None, &source, 8) }.unwrap();
        assert_eq!(destination, source);
    }

    #[test]
    fn pixel_damage_checks_bounds_and_expansion() {
        let requested = PixelRect::new(2, 1, 4, 4).unwrap();
        let actual = PixelRect::new(1, 0, 7, 5).unwrap();
        assert!(actual.covers(requested));
        assert!(!requested.covers(actual));
        assert!(actual.fits_in(7, 5));
        assert!(!actual.fits_in(7, 4));
        assert_eq!(requested.x(), 2..4);
        assert_eq!(requested.y(), 1..4);
        assert!(PixelRect::new(-1, 0, 5, 5).is_none());
        assert!(PixelRect::new(1, 2, 1, 3).is_none());
        assert!(PixelRect::new(1, 2, 2, 2).is_none());
        let bad_native = PixelRect {
            left: -1,
            top: 0,
            right: 1,
            bottom: 1,
        };
        assert!(!bad_native.fits_in(7, 5));
    }

    #[test]
    fn checked_rgba_stride() {
        let layout = BufferLayout::new(3, 2, 4, PixelFormat::Rgba8888).unwrap();
        assert_eq!(layout.visible_row(0), Some(0..12));
        assert_eq!(layout.visible_row(1), Some(16..28));
        assert_eq!(layout.visible_row(2), None);
        assert_eq!(layout.stride_bytes(), 16);
        assert_eq!(layout.total_bytes(), 32);
    }
    #[test]
    fn rejects_bad_layout() {
        assert_eq!(
            BufferLayout::new(4, 2, 3, PixelFormat::Rgb565),
            Err(LayoutError::InvalidDimensions)
        );
        assert_eq!(
            BufferLayout::new(4, 2, 4, PixelFormat::Other(99)),
            Err(LayoutError::UnsupportedFormat)
        );
        assert_eq!(
            BufferLayout::new(i32::MAX, i32::MAX, i32::MAX, PixelFormat::Rgba8888),
            Err(LayoutError::Overflow)
        );
    }
    #[test]
    fn packed_transfer_preserves_visible_bytes_and_padding() {
        for format in [PixelFormat::Rgba8888, PixelFormat::Rgb565] {
            for stride in [3, 5] {
                let layout = BufferLayout::new(3, 4, stride, format).unwrap();
                let source: Vec<_> = (0..layout.packed_bytes()).map(|x| x as u8).collect();
                let mut destination = vec![0xA5; layout.total_bytes()];
                let pointer = core::ptr::NonNull::new(destination.as_mut_ptr()).unwrap();
                assert_eq!(
                    unsafe { copy_packed_visible(layout, pointer, &source[..source.len() - 1]) },
                    Err(LayoutError::InvalidDataLength)
                );
                assert!(destination.iter().all(|x| *x == 0xA5));
                unsafe { copy_packed_visible(layout, pointer, &source) }.unwrap();
                for row in 0..layout.height() {
                    let visible = layout.visible_row(row).unwrap();
                    assert_eq!(
                        &destination[visible.clone()],
                        &source[row * layout.row_bytes()..(row + 1) * layout.row_bytes()]
                    );
                    assert!(
                        destination[visible.end..(row + 1) * layout.stride_bytes()]
                            .iter()
                            .all(|x| *x == 0xA5)
                    );
                }
                assert_eq!(layout.is_tightly_packed(), stride == 3);
            }
        }
    }
}

/// Layer-wide alpha multiplier for Android's premultiplied blending.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerOpacity(f32);

impl LayerOpacity {
    pub const OPAQUE: Self = Self(1.0);
    pub const TRANSPARENT: Self = Self(0.0);

    pub fn new(alpha: f32) -> Option<Self> {
        (0.0..=1.0).contains(&alpha).then_some(Self(alpha))
    }
    pub const fn value(self) -> f32 {
        self.0
    }
}
impl Default for LayerOpacity {
    fn default() -> Self {
        Self::OPAQUE
    }
}

/// State of one complete app layer buffer transaction.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SurfaceComposition {
    pub style: SurfaceBufferStyle,
    pub placement: LayerPlacement,
    pub opacity: LayerOpacity,
}

#[cfg(any(target_os = "android", test))]
#[cfg_attr(not(feature = "graphics"), allow(dead_code))]
pub(crate) fn layer_opacity_update(
    previous: LayerOpacity,
    next: LayerOpacity,
    partial: bool,
) -> Result<Option<LayerOpacity>, ()> {
    if partial && (previous != LayerOpacity::OPAQUE || next != LayerOpacity::OPAQUE) {
        return Err(());
    }
    Ok((previous != next).then_some(next))
}

#[cfg(test)]
#[test]
fn layer_opacity_rejects_nonfinite_values_and_restores_opaque() {
    assert!(LayerOpacity::new(f32::NAN).is_none());
    assert!(LayerOpacity::new(f32::NEG_INFINITY).is_none());
    assert!(LayerOpacity::new(1.01).is_none());
    assert!(LayerOpacity::new(-0.01).is_none());
    let half = LayerOpacity::new(0.5).unwrap();
    assert_eq!(LayerOpacity::new(0.0), Some(LayerOpacity::TRANSPARENT));
    assert_eq!(
        layer_opacity_update(LayerOpacity::OPAQUE, half, false),
        Ok(Some(half))
    );
    assert_eq!(
        layer_opacity_update(half, LayerOpacity::OPAQUE, false),
        Ok(Some(LayerOpacity::OPAQUE))
    );
    assert_eq!(
        layer_opacity_update(half, LayerOpacity::OPAQUE, true),
        Err(())
    );
    assert_eq!(
        layer_opacity_update(LayerOpacity::OPAQUE, LayerOpacity::OPAQUE, true),
        Ok(None)
    );
}

/// App child placement in the parent layer's coordinate space.
/// No allocation, pixel resampling in Rust, mirroring, or display mutation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerPlacement {
    position: [i32; 2],
    scale: [f32; 2],
}

impl LayerPlacement {
    pub const IDENTITY: Self = Self {
        position: [0, 0],
        scale: [1.0, 1.0],
    };

    /// Build a finite, positive-scale placement. The library bounds position
    /// to +/- 1,048,576 pixels and scale to 1/1024 through 64 per axis.
    pub fn new(x: i32, y: i32, x_scale: f32, y_scale: f32) -> Option<Self> {
        let position = [x, y];
        let scale = [x_scale, y_scale];
        (position
            .iter()
            .all(|n| (-1_048_576..=1_048_576).contains(n))
            && scale.iter().all(|n| (1.0 / 1024.0..=64.0).contains(n)))
        .then_some(Self { position, scale })
    }

    pub const fn position(self) -> [i32; 2] {
        self.position
    }
    pub const fn scale(self) -> [f32; 2] {
        self.scale
    }
}
impl Default for LayerPlacement {
    fn default() -> Self {
        Self::IDENTITY
    }
}

#[cfg(any(target_os = "android", test))]
#[derive(Debug, PartialEq)]
#[cfg_attr(not(feature = "graphics"), allow(dead_code))]
pub(crate) struct LayerPlacementUpdate {
    pub position: Option<[i32; 2]>,
    pub scale: Option<[f32; 2]>,
}

#[cfg(any(target_os = "android", test))]
#[cfg_attr(not(feature = "graphics"), allow(dead_code))]
pub(crate) fn layer_placement_update(
    previous: LayerPlacement,
    next: LayerPlacement,
    partial: bool,
) -> Result<LayerPlacementUpdate, ()> {
    if partial && (previous != LayerPlacement::IDENTITY || next != LayerPlacement::IDENTITY) {
        return Err(());
    }
    Ok(LayerPlacementUpdate {
        position: (previous.position != next.position).then_some(next.position),
        scale: (previous.scale != next.scale).then_some(next.scale),
    })
}

#[cfg(test)]
#[test]
fn layer_placement_validates_and_restores_only_changed_axes() {
    assert!(LayerPlacement::new(i32::MAX, 0, 1.0, 1.0).is_none());
    assert!(LayerPlacement::new(0, 0, 0.0, 1.0).is_none());
    assert!(LayerPlacement::new(0, 0, 1.0, f32::INFINITY).is_none());
    assert!(LayerPlacement::new(0, 0, 65.0, 1.0).is_none());
    let identity = LayerPlacement::IDENTITY;
    let position_only = LayerPlacement::new(3, -2, 1.0, 1.0).unwrap();
    let both = LayerPlacement::new(3, -2, 0.5, 2.0).unwrap();
    assert_eq!(
        layer_placement_update(identity, position_only, false),
        Ok(LayerPlacementUpdate {
            position: Some([3, -2]),
            scale: None
        })
    );
    assert_eq!(
        layer_placement_update(position_only, both, false),
        Ok(LayerPlacementUpdate {
            position: None,
            scale: Some([0.5, 2.0])
        })
    );
    assert_eq!(
        layer_placement_update(both, identity, false),
        Ok(LayerPlacementUpdate {
            position: Some([0, 0]),
            scale: Some([1.0, 1.0])
        })
    );
    assert_eq!(layer_placement_update(both, identity, true), Err(()));
}

/// Buffer color interpretation on an app-owned SurfaceControl child.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LayerColorSpace {
    #[default]
    Srgb = 142_671_872,
    LinearSrgb = 138_477_568,
    DisplayP3 = 143_261_696,
    Bt709Limited = 281_083_904,
    Bt2020PqFull = 163_971_072,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SurfaceBufferStyle {
    pub rotation: BufferRotation,
    pub color_space: LayerColorSpace,
}
impl Default for SurfaceBufferStyle {
    fn default() -> Self {
        Self {
            rotation: BufferRotation::Identity,
            color_space: LayerColorSpace::Srgb,
        }
    }
}

#[cfg(any(target_os = "android", test))]
#[cfg_attr(not(feature = "graphics"), allow(dead_code))]
pub(crate) fn layer_color_update(
    previous: LayerColorSpace,
    next: LayerColorSpace,
    partial: bool,
) -> Result<Option<LayerColorSpace>, ()> {
    // Color reinterpretation invalidates comparisons even when pixels match.
    if partial && (previous != LayerColorSpace::Srgb || next != LayerColorSpace::Srgb) {
        return Err(());
    }
    Ok((previous != next).then_some(next))
}

#[cfg(test)]
#[test]
fn color_change_requires_full_baseline_and_ordinary_submission_can_restore_srgb() {
    use LayerColorSpace::*;
    assert_eq!(
        layer_color_update(Srgb, DisplayP3, false),
        Ok(Some(DisplayP3))
    );
    assert_eq!(layer_color_update(DisplayP3, Srgb, false), Ok(Some(Srgb)));
    assert_eq!(layer_color_update(DisplayP3, DisplayP3, false), Ok(None));
    assert_eq!(layer_color_update(DisplayP3, Srgb, true), Err(()));
    assert_eq!(layer_color_update(Srgb, Bt2020PqFull, true), Err(()));
    assert_eq!(layer_color_update(Srgb, Srgb, true), Ok(None));
}
/// Explicit clockwise rotation for a native producer buffer; mirroring is
/// a separate application choice, not implied by a front-facing camera.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BufferRotation {
    Identity,
    Clockwise90,
    Clockwise180,
    Clockwise270,
}
#[cfg(any(target_os = "android", test))]
#[cfg_attr(not(feature = "graphics"), allow(dead_code))]
pub(crate) fn layer_rotation_update(
    previous: BufferRotation,
    next: BufferRotation,
    partial: bool,
) -> Result<Option<BufferRotation>, ()> {
    // Partial comparisons are admitted only on untransformed frames.
    if partial && (previous != BufferRotation::Identity || next != BufferRotation::Identity) {
        return Err(());
    }
    Ok((previous != next).then_some(next))
}

#[cfg(test)]
#[test]
fn layer_rotation_is_cleared_and_partial_hints_require_unrotated_history() {
    use BufferRotation::*;
    assert_eq!(
        layer_rotation_update(Identity, Clockwise90, false),
        Ok(Some(Clockwise90))
    );
    assert_eq!(
        layer_rotation_update(Clockwise90, Identity, false),
        Ok(Some(Identity))
    );
    assert_eq!(
        layer_rotation_update(Clockwise90, Clockwise90, false),
        Ok(None)
    );
    assert_eq!(layer_rotation_update(Clockwise90, Identity, true), Err(()));
    assert_eq!(layer_rotation_update(Identity, Clockwise90, true), Err(()));
    assert_eq!(layer_rotation_update(Identity, Identity, true), Ok(None));
}
impl BufferRotation {
    pub const fn from_clockwise_degrees(degrees: u16) -> Option<Self> {
        match degrees {
            0 => Some(Self::Identity),
            90 => Some(Self::Clockwise90),
            180 => Some(Self::Clockwise180),
            270 => Some(Self::Clockwise270),
            _ => None,
        }
    }

    #[cfg(any(target_os = "android", test))]
    pub(super) const fn native_bits(self) -> i32 {
        match self {
            Self::Identity => 0,
            Self::Clockwise90 => 4,
            Self::Clockwise180 => 3,
            Self::Clockwise270 => 7,
        }
    }
}

#[cfg(test)]
#[test]
fn right_angle_buffer_transforms_are_exact() {
    assert_eq!(
        [0, 90, 180, 270].map(|angle| BufferRotation::from_clockwise_degrees(angle)
            .unwrap()
            .native_bits()),
        [0, 4, 3, 7]
    );
    assert_eq!(BufferRotation::from_clockwise_degrees(45), None);
}

#[cfg(test)]
#[test]
fn region_rows_never_include_margin_or_stride_padding() {
    let layout = BufferLayout::new(7, 5, 12, PixelFormat::Rgba8888).unwrap();
    let sub = PixelRect::new(2, 1, 5, 3).unwrap();
    assert_eq!(layout.visible_region_row(sub, 0), Some(56..68));
    assert_eq!(layout.visible_region_row(sub, 1), Some(104..116));
    assert_eq!(layout.visible_region_row(sub, 2), None);
    assert_eq!(layout.visible_region_row(sub, usize::MAX), None);
    assert_eq!(layout.visible_region_row(PixelRect::new(2, 1, 8, 3).unwrap(), 0), None);
    assert_eq!(layout.visible_region_row(PixelRect::new(6, 4, 7, 5).unwrap(), 0), Some(216..220));
}

#[cfg(test)]
#[test]
fn contiguous_roi_span_matches_exact_adjacent_rows_without_padding() {
    for format in [PixelFormat::Rgba8888, PixelFormat::Rgb565, PixelFormat::RgbaF16] {
        for width in 1..=6 {
            for height in 1..=5 {
                for stride in width..=width + 3 {
                    let layout = BufferLayout::new(width, height, stride, format).unwrap();
                    let source: Vec<u8> = (0..layout.total_bytes()).map(|i| i as u8).collect();
                    for left in 0..width {
                        for right in left + 1..=width {
                            for top in 0..height {
                                for bottom in top + 1..=height {
                                    let rect = PixelRect::new(left, top, right, bottom).unwrap();
                                    let rows: Vec<_> = (0..rect.y().len())
                                        .map(|y| layout.visible_region_row(rect, y).unwrap()).collect();
                                    let expected = if rows.len() > 1 &&
                                        rows.windows(2).all(|pair| pair[0].end == pair[1].start)
                                    {
                                        Some(rows.first().unwrap().start..rows.last().unwrap().end)
                                    } else {
                                        None
                                    };
                                    let contiguous = layout.contiguous_visible_region(rect);
                                    assert_eq!(contiguous, expected);
                                    let row_bytes = rows[0].len();
                                    for dst_stride in [row_bytes, row_bytes + 3] {
                                        let len = required_strided_span(row_bytes, rows.len(), dst_stride).unwrap();
                                        let mut ordinary = vec![0xa5; len + 5];
                                        for (y, range) in rows.iter().enumerate() {
                                            let start = y * dst_stride;
                                            ordinary[start..start + row_bytes].copy_from_slice(&source[range.clone()]);
                                        }
                                        let mut optimized = vec![0xa5; len + 5];
                                        if let Some(range) = contiguous.clone().filter(|_| dst_stride == row_bytes) {
                                            optimized[..len].copy_from_slice(&source[range]);
                                        } else {
                                            for (y, range) in rows.iter().enumerate() {
                                                let start = y * dst_stride;
                                                optimized[start..start + row_bytes].copy_from_slice(&source[range.clone()]);
                                            }
                                        }
                                        assert_eq!(optimized, ordinary);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let layout = BufferLayout::new(2, 2, 2, PixelFormat::Rgba8888).unwrap();
    assert!(layout.contiguous_visible_region(PixelRect::new(0, 0, 3, 2).unwrap()).is_none());
    assert!(layout.contiguous_visible_region(PixelRect::new(0, 0, 2, 3).unwrap()).is_none());
}

#[cfg(any(target_os = "android", test))]
pub(super) fn required_strided_span(
    row_bytes: usize, rows: usize, source_stride: usize,
) -> Result<usize, LayoutError> {
    if row_bytes == 0 || rows == 0 || source_stride < row_bytes {
        return Err(LayoutError::InvalidDataLength);
    }
    (rows - 1)
        .checked_mul(source_stride)
        .and_then(|prefix| prefix.checked_add(row_bytes))
        .ok_or(LayoutError::Overflow)
}

#[cfg(test)]
#[test]
fn strided_source_checks_whole_span_without_requiring_final_padding() {
    assert_eq!(required_strided_span(12, 2, 16), Ok(28));
    assert_eq!(required_strided_span(12, 1, usize::MAX), Ok(12));
    assert_eq!(required_strided_span(12, 2, 11), Err(LayoutError::InvalidDataLength));
    assert_eq!(required_strided_span(0, 2, 16), Err(LayoutError::InvalidDataLength));
    assert_eq!(required_strided_span(12, 0, 16), Err(LayoutError::InvalidDataLength));
    assert_eq!(required_strided_span(12, 2, usize::MAX), Err(LayoutError::Overflow));
}

#[cfg(test)]
#[test]
fn rgba_uniform_redraw_preserves_neighbors_and_stride_padding() {
    use core::ptr::NonNull;
    let layout = BufferLayout::new(4, 3, 6, PixelFormat::Rgba8888).unwrap();
    let rect = PixelRect::new(1, 1, 3, 3).unwrap();
    let mut padded = [0x5a; 72];
    let ptr = NonNull::new(padded.as_mut_ptr()).unwrap();
    let color = [19, 41, 61, 231];
    unsafe { fill_rgba8888_redraw(layout, ptr, Some(rect), color).unwrap() };
    for (y, row) in padded.as_chunks::<24>().0.iter().enumerate() {
        for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(*pixel, if y >= 1 && (1..3).contains(&x) { color } else { [0x5a; 4] });
        }
    }
    let before = padded;
    let other = BufferLayout::new(4, 3, 6, PixelFormat::Rgbx8888).unwrap();
    assert_eq!(unsafe { fill_rgba8888_redraw(other, ptr, None, color) }, Err(LayoutError::UnsupportedFormat));
    assert_eq!(unsafe { fill_rgba8888_redraw(layout, ptr, PixelRect::new(1, 1, 5, 3), color) }, Err(LayoutError::InvalidDimensions));
    assert_eq!(padded, before);
    let tight = BufferLayout::new(2, 2, 2, PixelFormat::Rgba8888).unwrap();
    let mut frame = [0xff; 16];
    unsafe { fill_rgba8888_redraw(tight, NonNull::new(frame.as_mut_ptr()).unwrap(), None, color).unwrap() };
    assert_eq!(frame.as_chunks::<4>().0, &[color; 4]);
}

#[cfg(test)]
#[test]
fn byte_uniform_redraw_writes_exact_pixels_for_every_channel_and_stride() {
    use core::ptr::NonNull;
    for (width,height,stride) in [(4,4,4),(64,2,64),(65,3,70),(128,128,128),(129,128,129)] {
        let layout = BufferLayout::new(width,height,stride,PixelFormat::Rgba8888).unwrap();
        for rect in [None, PixelRect::new(1,1,width-1,height)] {
            let mut pixels = vec![0x5a; layout.total_bytes()];
            for channel in 0..=u8::MAX {
                let color = [channel;4];
                pixels.fill(0x5a);
                unsafe { fill_rgba8888_redraw(layout, NonNull::new(pixels.as_mut_ptr()).unwrap(), rect, color).unwrap(); }
                for (y,row) in pixels.chunks_exact(layout.stride_bytes()).enumerate() {
                    for (x,pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                        let visible = rect.map_or(x < layout.width(), |r| r.x().contains(&x) && r.y().contains(&y));
                        assert_eq!(pixel, if visible { &color } else { &[0x5a;4] });
                    }
                }
            }
        }
    }
}
