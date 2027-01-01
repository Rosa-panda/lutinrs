//! Android codec output geometry, before rotation and without layout inference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoCropBounds {
    pub left: u32,
    pub top: u32,
    pub right_exclusive: u32,
    pub bottom_exclusive: u32,
}

#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFrameGeometry {
    pub width: u32,
    pub height: u32,
    /// None means Android reported no explicit crop. It does not describe
    /// stride, plane sizes or a physical buffer allocation.
    pub reported_crop: Option<VideoCropBounds>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VideoFrameGeometryError {
    InvalidFrameSize,
    IncompleteCrop,
    ConflictingCrop,
    InvalidCrop,
}

impl core::fmt::Display for VideoFrameGeometryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidFrameSize => f.write_str("The codec reported a missing or nonpositive frame width or height; wait for the next output format change before reading frames"),
            Self::IncompleteCrop => f.write_str("The codec reported only some of crop-left/top/right/bottom; treat the frame as uncropped or wait for the next output format change"),
            Self::ConflictingCrop => f.write_str("The codec's packed crop rectangle disagrees with its separate crop keys; wait for the next output format change"),
            Self::InvalidCrop => f.write_str("The codec reported a crop rectangle outside the frame or with right < left or bottom < top; wait for the next output format change"),
        }
    }
}
impl std::error::Error for VideoFrameGeometryError {}

impl VideoFrameGeometry {
    pub(super) fn from_android(
        width: Option<i32>,
        height: Option<i32>,
        packed: Option<[i32; 4]>,
        separate: [Option<i32>; 4],
    ) -> Result<Self, VideoFrameGeometryError> {
        use VideoFrameGeometryError::*;
        let (Some(width @ 1..), Some(height @ 1..)) = (width, height) else {
            return Err(InvalidFrameSize);
        };
        let crop = match (packed, separate) {
            (Some(rect), sides) => {
                if sides
                    .iter()
                    .zip(rect)
                    .any(|(side, value)| side.is_some_and(|s| s != value))
                {
                    return Err(ConflictingCrop);
                }
                Some(rect)
            }
            (None, [None, None, None, None]) => None,
            (None, [Some(l), Some(t), Some(r), Some(b)]) => Some([l, t, r, b]),
            (None, _) => return Err(IncompleteCrop),
        };
        let reported_crop = match crop {
            None => None,
            Some([l, t, r, b])
                if l >= 0 && t >= 0 && l <= r && t <= b && r < width && b < height =>
            {
                // Right/bottom are inclusive in Android and strictly less
                // than positive signed coded dimensions, so +1 fits.
                Some(VideoCropBounds {
                    left: l as u32,
                    top: t as u32,
                    right_exclusive: r as u32 + 1,
                    bottom_exclusive: b as u32 + 1,
                })
            }
            Some(_) => return Err(InvalidCrop),
        };
        Ok(Self {
            width: width as u32,
            height: height as u32,
            reported_crop,
        })
    }

    /// Effective pre-rotation visible rectangle in half-open coordinates.
    pub fn visible_bounds(self) -> VideoCropBounds {
        self.reported_crop.unwrap_or(VideoCropBounds {
            left: 0,
            top: 0,
            right_exclusive: self.width,
            bottom_exclusive: self.height,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_video_crop_is_inclusive_and_one_pixel_is_legal() {
        let crop = VideoFrameGeometry::from_android(
            Some(8),
            Some(6),
            Some([7, 5, 7, 5]),
            [None, None, Some(7), None],
        )
        .unwrap();
        assert_eq!(
            crop.visible_bounds(),
            VideoCropBounds {
                left: 7,
                top: 5,
                right_exclusive: 8,
                bottom_exclusive: 6
            }
        );
        let missing = VideoFrameGeometry::from_android(Some(8), Some(6), None, [None; 4]).unwrap();
        assert!(missing.reported_crop.is_none());
        assert_eq!(missing.visible_bounds().right_exclusive, 8);
        let separate = VideoFrameGeometry::from_android(
            Some(8),
            Some(6),
            None,
            [Some(2), Some(1), Some(5), Some(3)],
        )
        .unwrap();
        assert_eq!(separate.visible_bounds().bottom_exclusive, 4);
    }

    #[test]
    fn native_video_crop_rejects_partial_conflicting_or_impossible_bounds() {
        use VideoFrameGeometryError::*;
        let input = |rect, sides| VideoFrameGeometry::from_android(Some(8), Some(6), rect, sides);
        assert_eq!(
            input(None, [Some(0), None, None, None]),
            Err(IncompleteCrop)
        );
        assert_eq!(
            input(Some([0, 0, 7, 5]), [None, None, Some(6), None]),
            Err(ConflictingCrop)
        );
        for crop in [
            [0, 0, 8, 5],
            [1, 1, 0, 0],
            [-1, 0, 7, 5],
            [0, 0, i32::MAX, 5],
        ] {
            assert_eq!(input(Some(crop), [None; 4]), Err(InvalidCrop));
        }
        assert_eq!(
            VideoFrameGeometry::from_android(None, Some(6), None, [None; 4]),
            Err(InvalidFrameSize)
        );
    }
}
