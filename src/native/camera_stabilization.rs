//! Bounded native electronic/video and optical stabilization metadata.
#[cfg(any(target_os = "android", test))]
use super::camera_metadata::{CameraMetadataError, CameraMetadataValues};

#[cfg(target_os = "android")]
pub(super) const VIDEO_STABILIZATION_MODES: u32 = 0x0001_001a;
#[cfg(target_os = "android")]
pub(super) const OPTICAL_STABILIZATION_MODES: u32 = 0x0009_0003;
const VIDEO_STABILIZATION_MODE: u32 = 0x0001_0011;
const OPTICAL_STABILIZATION_MODE: u32 = 0x0008_0004;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdvertisedStabilizationModes {
    raw: [u8; 8],
    len: usize,
}
impl AdvertisedStabilizationModes {
    pub fn raw_modes(&self) -> &[u8] { &self.raw[..self.len] }
}

#[cfg(any(target_os = "android", test))]
pub(super) fn decode_stabilization_modes(
    raw: Option<CameraMetadataValues<'_>>,
) -> Result<Option<AdvertisedStabilizationModes>, CameraMetadataError> {
    match raw {
        None => Ok(None),
        Some(CameraMetadataValues::Bytes(values)) if (1..=8).contains(&values.len()) => {
            let mut raw = [0; 8];
            raw[..values.len()].copy_from_slice(values);
            Ok(Some(AdvertisedStabilizationModes { raw, len: values.len() }))
        }
        _ => Err(CameraMetadataError::MalformedStabilizationModes),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraStabilization {
    pub video: Option<AdvertisedStabilizationModes>,
    pub optical: Option<AdvertisedStabilizationModes>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum CameraVideoStabilization {
    Off = 0,
    Standard = 1,
    Preview = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum CameraOpticalStabilization {
    Off = 0,
    On = 1,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CameraStabilizationRequest {
    pub video: Option<CameraVideoStabilization>,
    pub optical: Option<CameraOpticalStabilization>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StabilizationAxis { Video, Optical }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CameraStabilizationPlanError {
    NotReported(StabilizationAxis),
    Unadvertised(StabilizationAxis),
    PreviewControlsOptical,
}
impl core::fmt::Display for CameraStabilizationPlanError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotReported(axis) => write!(f, "This camera reports no {axis:?} stabilization modes; leave {axis:?} stabilization unset"),
            Self::Unadvertised(axis) => write!(f, "This camera does not offer that {axis:?} stabilization mode; pick one from its advertised modes or choose another camera"),
            Self::PreviewControlsOptical => f.write_str("Preview video stabilization controls optical stabilization itself; leave optical unset"),
        }
    }
}
impl std::error::Error for CameraStabilizationPlanError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraStabilizationEntry {
    pub tag: u32,
    pub value: u8,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraStabilizationPlan([Option<CameraStabilizationEntry>; 2]);
impl CameraStabilizationPlan {
    pub fn entries(self) -> impl Iterator<Item = CameraStabilizationEntry> {
        self.0.into_iter().flatten()
    }
}

impl CameraStabilization {
    /// Check each explicitly selected mode against its advertised list.
    /// Preview stabilization controls OIS internally, so a simultaneous
    /// explicit optical request is refused rather than silently ignored.
    /// Other pairs are only individually advertised, not validated as a
    /// combination. Does not create a camera session or write a request.
    pub fn plan(self, request: CameraStabilizationRequest) -> Result<CameraStabilizationPlan, CameraStabilizationPlanError> {
        if request.video == Some(CameraVideoStabilization::Preview) && request.optical.is_some() {
            return Err(CameraStabilizationPlanError::PreviewControlsOptical);
        }
        fn entry(
            tag: u32, axis: StabilizationAxis, modes: Option<AdvertisedStabilizationModes>, value: Option<u8>,
        ) -> Result<Option<CameraStabilizationEntry>, CameraStabilizationPlanError> {
            let Some(value) = value else { return Ok(None) };
            let list = modes.ok_or(CameraStabilizationPlanError::NotReported(axis))?;
            if !list.raw_modes().contains(&value) {
                return Err(CameraStabilizationPlanError::Unadvertised(axis));
            }
            Ok(Some(CameraStabilizationEntry { tag, value }))
        }
        Ok(CameraStabilizationPlan([
            entry(VIDEO_STABILIZATION_MODE, StabilizationAxis::Video, self.video, request.video.map(|x| x as u8))?,
            entry(OPTICAL_STABILIZATION_MODE, StabilizationAxis::Optical, self.optical, request.optical.map(|x| x as u8))?,
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_unrecognized_stabilization_values_without_guessing_support() {
        assert_eq!(decode_stabilization_modes(None), Ok(None));
        assert_eq!(decode_stabilization_modes(Some(CameraMetadataValues::Bytes(&[0, 2, 77])))
            .unwrap().unwrap().raw_modes(), &[0, 2, 77]);
        for bad in [CameraMetadataValues::Bytes(&[]), CameraMetadataValues::Bytes(&[0; 9]), CameraMetadataValues::Int32(&[0])] {
            assert_eq!(decode_stabilization_modes(Some(bad)), Err(CameraMetadataError::MalformedStabilizationModes));
        }
    }

    #[test]
    fn rejects_preview_with_explicit_optical_control_and_keeps_native_tags() {
        let capabilities = CameraStabilization {
            video: decode_stabilization_modes(Some(CameraMetadataValues::Bytes(&[0, 2]))).unwrap(),
            optical: decode_stabilization_modes(Some(CameraMetadataValues::Bytes(&[0, 1]))).unwrap(),
        };
        let rejected = CameraStabilizationRequest {
            video: Some(CameraVideoStabilization::Preview), optical: Some(CameraOpticalStabilization::Off),
        };
        assert_eq!(capabilities.plan(rejected), Err(CameraStabilizationPlanError::PreviewControlsOptical));
        assert_eq!(capabilities.plan(CameraStabilizationRequest {
            video: Some(CameraVideoStabilization::Standard), optical: None,
        }), Err(CameraStabilizationPlanError::Unadvertised(StabilizationAxis::Video)));
        let mut plan = capabilities.plan(CameraStabilizationRequest {
            video: Some(CameraVideoStabilization::Off), optical: Some(CameraOpticalStabilization::On),
        }).unwrap().entries();
        assert_eq!(plan.next(), Some(CameraStabilizationEntry { tag: 0x0001_0011, value: 0 }));
        assert_eq!(plan.next(), Some(CameraStabilizationEntry { tag: 0x0008_0004, value: 1 }));
        assert!(plan.next().is_none());
    }
}
