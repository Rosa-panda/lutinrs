//! Checked CPU buffer geometry. Public for native renderer integration and
//! host-side stride/overflow verification without device-specific pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Rgba8888,
    Rgbx8888,
    Rgb565,
    Other(i32),
}
impl From<i32> for PixelFormat {
    fn from(n: i32) -> Self {
        match n {
            1 => Self::Rgba8888,
            2 => Self::Rgbx8888,
            4 => Self::Rgb565,
            v => Self::Other(v),
        }
    }
}
impl PixelFormat {
    pub fn bytes_per_pixel(self) -> Option<usize> {
        match self {
            Self::Rgba8888 | Self::Rgbx8888 => Some(4),
            Self::Rgb565 => Some(2),
            Self::Other(_) => None,
        }
    }
    #[cfg(target_os = "android")]
    pub(crate) fn raw(self) -> Option<i32> {
        match self {
            Self::Rgba8888 => Some(1),
            Self::Rgbx8888 => Some(2),
            Self::Rgb565 => Some(4),
            Self::Other(_) => None,
        }
    }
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
pub enum LayoutError {
    InvalidDimensions,
    UnsupportedFormat,
    Overflow,
}
impl core::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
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
}
#[cfg(test)]
mod tests {
    use super::*;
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
}
