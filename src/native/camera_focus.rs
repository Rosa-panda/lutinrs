//! Static lens focus metadata; this does not configure the lens.
use super::{CameraMetadataError, CameraMetadataValues};

#[cfg(target_os = "android")]
pub(super) const HYPERFOCAL_DISTANCE: u32 = 0x0009_0004;
#[cfg(target_os = "android")]
pub(super) const MINIMUM_FOCUS_DISTANCE: u32 = 0x0009_0005;
#[cfg(target_os = "android")]
pub(super) const FOCUS_DISTANCE_CALIBRATION: u32 = 0x0009_0007;

/// NDK focus-distance calibration, independently reported from lens travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraFocusCalibration {
    Uncalibrated,
    Approximate,
    Calibrated,
    Unknown(u8),
}

impl CameraFocusCalibration {
    /// Preserve the exact metadata byte, including newer platform values.
    pub const fn raw(self) -> u8 {
        match self {
            Self::Uncalibrated => 0,
            Self::Approximate => 1,
            Self::Calibrated => 2,
            Self::Unknown(raw) => raw,
        }
    }
}

/// Android focus control values plus the platform's unit interpretation.
/// See NdkCameraMetadataTags.h at AOSP frameworks/av 46d5355af96d582b:
/// LENS_INFO_MINIMUM_FOCUS_DISTANCE, HYPERFOCAL_DISTANCE and FOCUS_DISTANCE_CALIBRATION.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraFocusLimits {
    minimum_focus_control: Option<f32>,
    hyperfocal_control: Option<f32>,
    calibration: Option<CameraFocusCalibration>,
}

impl CameraFocusLimits {
    /// Lens control value at nearest focus. Higher numbers focus closer.
    /// An advertised zero means fixed focus; absence does not.
    pub const fn minimum_focus_control(self) -> Option<f32> {
        self.minimum_focus_control
    }

    /// The advertised hyperfocal value, in the same units as focus control.
    pub const fn hyperfocal_control(self) -> Option<f32> {
        self.hyperfocal_control
    }

    pub const fn calibration(self) -> Option<CameraFocusCalibration> {
        self.calibration
    }

    pub fn is_fixed_focus(self) -> Option<bool> {
        self.minimum_focus_control.map(|v| v == 0.0)
    }

    /// The nearest focus control in inverse meters, only if Android
    /// identifies those units. Approximate calibration stays approximate.
    pub fn nearest_focus_diopters(self) -> Option<f32> {
        match self.calibration {
            Some(CameraFocusCalibration::Approximate | CameraFocusCalibration::Calibrated) => {
                self.minimum_focus_control
            }
            _ => None,
        }
    }

    /// Check numeric range only. This does not establish that manual focus
    /// requests are supported, enable a request key, or switch off autofocus.
    pub fn contains_focus_control(self, value: f32) -> Option<bool> {
        if !value.is_finite() || value < 0.0 {
            return Some(false);
        }
        self.minimum_focus_control.map(|nearest| value <= nearest)
    }

    #[cfg(test)]
    fn decode(
        minimum: Option<CameraMetadataValues<'_>>,
        hyperfocal: Option<CameraMetadataValues<'_>>,
        calibration: Option<CameraMetadataValues<'_>>,
    ) -> Result<Self, CameraMetadataError> {
        Ok(Self::from_decoded(
            decode_focus_scalar(minimum)?,
            decode_focus_scalar(hyperfocal)?,
            decode_focus_calibration(calibration)?,
        ))
    }

    pub(super) const fn from_decoded(
        minimum_focus_control: Option<f32>,
        hyperfocal_control: Option<f32>,
        calibration: Option<CameraFocusCalibration>,
    ) -> Self {
        Self { minimum_focus_control, hyperfocal_control, calibration }
    }
}

pub(super) fn decode_focus_scalar(
    entry: Option<CameraMetadataValues<'_>>,
) -> Result<Option<f32>, CameraMetadataError> {
    match entry {
        None => Ok(None),
        Some(CameraMetadataValues::Float([n])) if n.is_finite() && *n >= 0.0 => Ok(Some(*n)),
        _ => Err(CameraMetadataError::MalformedFocusLimits),
    }
}

pub(super) fn decode_focus_calibration(
    entry: Option<CameraMetadataValues<'_>>,
) -> Result<Option<CameraFocusCalibration>, CameraMetadataError> {
    use CameraFocusCalibration::*;
    match entry {
        None => Ok(None),
        Some(CameraMetadataValues::Bytes([0])) => Ok(Some(Uncalibrated)),
        Some(CameraMetadataValues::Bytes([1])) => Ok(Some(Approximate)),
        Some(CameraMetadataValues::Bytes([2])) => Ok(Some(Calibrated)),
        Some(CameraMetadataValues::Bytes([raw])) => Ok(Some(Unknown(*raw))),
        _ => Err(CameraMetadataError::MalformedFocusLimits),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CameraMetadataValues::{Bytes, Float};

    #[test]
    fn distinguishes_fixed_unknown_calibration_and_diopters() {
        let unknown = CameraFocusLimits::decode(Some(Float(&[2.5])), None, Some(Bytes(&[99]))).unwrap();
        assert_eq!(unknown.calibration(), Some(CameraFocusCalibration::Unknown(99)));
        assert_eq!(unknown.nearest_focus_diopters(), None);
        assert_eq!(unknown.contains_focus_control(2.5), Some(true));
        assert_eq!(unknown.contains_focus_control(3.0), Some(false));

        let fixed = CameraFocusLimits::decode(Some(Float(&[0.0])), None, Some(Bytes(&[0]))).unwrap();
        assert_eq!(fixed.is_fixed_focus(), Some(true));
        assert_eq!(fixed.contains_focus_control(0.0), Some(true));
        assert_eq!(fixed.nearest_focus_diopters(), None);

        let calibrated = CameraFocusLimits::decode(Some(Float(&[2.5])), Some(Float(&[0.9])), Some(Bytes(&[1]))).unwrap();
        assert_eq!(calibrated.nearest_focus_diopters(), Some(2.5));
        assert_eq!(calibrated.hyperfocal_control(), Some(0.9));
        assert_eq!(calibrated.is_fixed_focus(), Some(false));
    }

    #[test]
    fn rejects_wrong_types_counts_and_nonfinite_or_negative_values() {
        use CameraMetadataError::MalformedFocusLimits;
        let missing = CameraFocusLimits::decode(None, None, None).unwrap();
        assert_eq!(missing.is_fixed_focus(), None);
        assert_eq!(missing.contains_focus_control(0.0), None);
        assert_eq!(missing.contains_focus_control(f32::NAN), Some(false));
        for invalid in [Float(&[]), Float(&[1.0, 2.0]), Float(&[-1.0]), Float(&[f32::INFINITY]), Float(&[f32::NAN]), Bytes(&[0])] {
            assert_eq!(CameraFocusLimits::decode(Some(invalid), None, None), Err(MalformedFocusLimits));
        }
        assert_eq!(CameraFocusLimits::decode(None, Some(Float(&[-1.0])), None), Err(MalformedFocusLimits));
        assert_eq!(CameraFocusLimits::decode(None, None, Some(Bytes(&[0, 1]))), Err(MalformedFocusLimits));
    }
}
