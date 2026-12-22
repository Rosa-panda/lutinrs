/// Visible packed RGBA rows with independent native byte stride. The final
/// row need not have trailing stride padding in the NDK data length.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RgbaRows {
    width: usize,
    height: usize,
    stride: usize,
    row_bytes: usize,
}
impl RgbaRows {
    pub fn new(width: i32, height: i32, stride: i32, pixel_stride: i32, len: i32) -> Option<Self> {
        if width <= 0 || height <= 0 || stride <= 0 || pixel_stride != 4 || len < 0 {
            return None;
        }
        let (width, height, stride, len) = (
            width as usize,
            height as usize,
            stride as usize,
            len as usize,
        );
        let row_bytes = width.checked_mul(4)?;
        if stride < row_bytes {
            return None;
        }
        let end = (height - 1).checked_mul(stride)?.checked_add(row_bytes)?;
        if end > len || end > isize::MAX as usize {
            return None;
        }
        Some(Self {
            width,
            height,
            stride,
            row_bytes,
        })
    }
    pub fn width(self) -> usize {
        self.width
    }
    pub fn height(self) -> usize {
        self.height
    }
    pub fn row_bytes(self) -> usize {
        self.row_bytes
    }
    pub fn stride_bytes(self) -> usize {
        self.stride
    }
    pub(crate) fn range(self, y: usize) -> Option<core::ops::Range<usize>> {
        if y >= self.height {
            return None;
        }
        let start = y.checked_mul(self.stride)?;
        Some(start..start.checked_add(self.row_bytes)?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_visible_last_row_not_padding() {
        let rows = RgbaRows::new(3, 2, 16, 4, 28).unwrap();
        assert_eq!(rows.range(0), Some(0..12));
        assert_eq!(rows.range(1), Some(16..28));
        assert_eq!(rows.range(2), None);
        assert!(RgbaRows::new(3, 2, 16, 4, 27).is_none());
    }
    #[test]
    fn rejects_bad_stride_size_and_geometry() {
        assert!(RgbaRows::new(3, 2, 11, 4, 24).is_none());
        assert!(RgbaRows::new(3, 2, 16, 3, 28).is_none());
        assert!(RgbaRows::new(-1, 2, 16, 4, 28).is_none());
        assert!(RgbaRows::new(i32::MAX, i32::MAX, i32::MAX, 4, i32::MAX).is_none());
    }
}
