//! 3A metering request data only. No camera open or request submission.
use super::camera_metadata::{CameraMetadataError, CameraMetadataValues};

/// Independent Android metering controls. The advertised counts are not
/// interchangeable between exposure, white balance, and focus.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraMeteringControl {
    Exposure,
    WhiteBalance,
    Focus,
}

impl CameraMeteringControl {
    /// Public NDK ACAMERA_CONTROL_{AE,AWB,AF}_REGIONS request tag.
    pub const fn ndk_tag(self) -> u32 {
        match self {
            Self::Exposure => 0x0001_0004,
            Self::WhiteBalance => 0x0001_000c,
            Self::Focus => 0x0001_0008,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraMeteringLimits([usize; 3]);

impl CameraMeteringLimits {
    pub(super) fn decode(
        value: Option<CameraMetadataValues<'_>>,
    ) -> Result<Option<Self>, CameraMetadataError> {
        match value {
            None => Ok(None),
            Some(CameraMetadataValues::Int32(&[exposure, balance, focus]))
                if exposure >= 0 && balance >= 0 && focus >= 0 =>
            {
                Ok(Some(Self([exposure as usize, balance as usize, focus as usize])))
            }
            _ => Err(CameraMetadataError::MalformedMeteringLimits),
        }
    }

    pub const fn max_regions(self, control: CameraMeteringControl) -> usize {
        self.0[match control {
            CameraMeteringControl::Exposure => 0,
            CameraMeteringControl::WhiteBalance => 1,
            CameraMeteringControl::Focus => 2,
        }]
    }

    /// Pack an already resolved zero-based request coordinate system only.
    /// The application chooses the applicable array for its request (e.g.
    /// distortion and pixel mode), and handles preview rotation, crop and
    /// zoom mapping. This API does not infer or transform those coordinates.
    ///
    /// Writes only the returned prefix of caller storage after every
    /// region validates. Empty input produces no words, not a reset command.
    pub fn encode_regions<'a>(
        self,
        control: CameraMeteringControl,
        request_array_size: (u32, u32),
        regions: &[CameraMeteringRegion],
        destination: &'a mut [i32],
    ) -> Result<&'a mut [i32], CameraMeteringError> {
        if regions.len() > self.max_regions(control) {
            return Err(CameraMeteringError::TooManyRegions);
        }
        let (width, height) = request_array_size;
        if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err(CameraMeteringError::InvalidArraySize);
        }
        let needed = regions.len().checked_mul(5).ok_or(CameraMeteringError::ShortDestination)?;
        if destination.len() < needed {
            return Err(CameraMeteringError::ShortDestination);
        }
        for (index, region) in regions.iter().enumerate() {
            let [left, top, right, bottom] = region.bounds;
            if left >= right || top >= bottom || right > width || bottom > height {
                return Err(CameraMeteringError::InvalidBounds { index });
            }
            if region.weight > 1000 {
                return Err(CameraMeteringError::InvalidWeight { index });
            }
        }
        let output = &mut destination[..needed];
        let (slots, _) = output.as_chunks_mut::<5>();
        for (region, words) in regions.iter().zip(slots) {
            let [left, top, right, bottom] = region.bounds;
            *words = [left as i32, top as i32, right as i32, bottom as i32, i32::from(region.weight)];
        }
        Ok(output)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraMeteringRegion {
    /// Inclusive left/top, exclusive right/bottom, in zero-based pixels.
    pub bounds: [u32; 4],
    /// 0 is ignored by Android; 1 through 1000 are relative weights.
    pub weight: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CameraMeteringError {
    InvalidArraySize,
    TooManyRegions,
    ShortDestination,
    InvalidBounds { index: usize },
    InvalidWeight { index: usize },
}

impl core::fmt::Display for CameraMeteringError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidArraySize => f.write_str("Pass the sensor array size as a nonzero width and height up to i32::MAX"),
            Self::TooManyRegions => f.write_str("Pass no more regions than max_regions reports for this control"),
            Self::ShortDestination => f.write_str("Give a destination with 5 values per region"),
            Self::InvalidBounds { index } => write!(f, "Region {index} must have left < right and top < bottom inside the array size"),
            Self::InvalidWeight { index } => write!(f, "Region {index} needs a weight of 0..=1000"),
        }
    }
}
impl std::error::Error for CameraMeteringError {}

#[cfg(test)]
mod tests {
    use super::*;
    use CameraMeteringControl::{Exposure, Focus, WhiteBalance};

    #[test]
    fn counts_keep_native_order_and_distinguish_missing_from_unsupported() {
        assert_eq!(CameraMeteringLimits::decode(None), Ok(None));
        assert_eq!(
            CameraMeteringLimits::decode(Some(CameraMetadataValues::Int32(&[0, -1, 2]))),
            Err(CameraMetadataError::MalformedMeteringLimits)
        );
        assert_eq!(
            CameraMeteringLimits::decode(Some(CameraMetadataValues::Bytes(&[0, 1, 2]))),
            Err(CameraMetadataError::MalformedMeteringLimits)
        );
        let limits = CameraMeteringLimits::decode(Some(CameraMetadataValues::Int32(&[2, 0, 1])))
            .unwrap()
            .unwrap();
        assert_eq!([Exposure, WhiteBalance, Focus].map(|c| limits.max_regions(c)), [2, 0, 1]);
        assert_eq!([Exposure, WhiteBalance, Focus].map(CameraMeteringControl::ndk_tag),
            [0x10004, 0x1000c, 0x10008]);
    }

    #[test]
    fn encodes_exact_abi_words_and_does_not_partially_write() {
        let limits = CameraMeteringLimits([2, 0, 1]);
        let edge = CameraMeteringRegion { bounds: [9, 7, 10, 8], weight: 1000 };
        let ignored = CameraMeteringRegion { bounds: [0, 0, 4, 4], weight: 0 };
        let bad = CameraMeteringRegion { weight: 1001, ..ignored };
        let outside = CameraMeteringRegion { bounds: [9, 7, 11, 8], ..edge };
        let mut storage = [-1; 12];
        assert_eq!(
            limits.encode_regions(Exposure, (10, 8), &[edge, bad], &mut storage),
            Err(CameraMeteringError::InvalidWeight { index: 1 })
        );
        assert_eq!(
            limits.encode_regions(Exposure, (10, 8), &[edge, outside], &mut storage),
            Err(CameraMeteringError::InvalidBounds { index: 1 })
        );
        assert_eq!(
            limits.encode_regions(WhiteBalance, (10, 8), &[edge], &mut storage),
            Err(CameraMeteringError::TooManyRegions)
        );
        assert_eq!(
            limits.encode_regions(Exposure, (10, 8), &[edge, ignored], &mut storage[..9]),
            Err(CameraMeteringError::ShortDestination)
        );
        assert_eq!(storage, [-1; 12]);
        let words = limits.encode_regions(Exposure, (10, 8), &[edge, ignored], &mut storage).unwrap();
        assert_eq!(&*words, &[9, 7, 10, 8, 1000, 0, 0, 4, 4, 0]);
        assert_eq!(storage[10..], [-1; 2]);
    }
}
