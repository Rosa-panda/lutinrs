//! Read-only AE/AWB lock capability and checked native request-byte planning.
#[cfg(any(target_os = "android", test))]
use super::camera_metadata::{CameraMetadataError, CameraMetadataValues};

#[cfg(target_os = "android")]
pub(super) const AE_LOCK_AVAILABLE: u32 = 0x0001_0024;
#[cfg(target_os = "android")]
pub(super) const AWB_LOCK_AVAILABLE: u32 = 0x0001_0025;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CameraAutoLockControl {
    Exposure,
    WhiteBalance,
}
impl CameraAutoLockControl {
    pub const fn request_tag(self) -> u32 {
        match self {
            Self::Exposure => 0x0001_0002,
            Self::WhiteBalance => 0x0001_000a,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraAutoLockCapabilities {
    pub exposure: Option<bool>,
    pub white_balance: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CameraAutoLockRequest {
    /// None leaves this entry untouched.
    pub exposure: Option<bool>,
    pub white_balance: Option<bool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CameraAutoLockPlanError {
    NotReported(CameraAutoLockControl),
    Unsupported(CameraAutoLockControl),
}

impl core::fmt::Display for CameraAutoLockPlanError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotReported(control) => write!(f, "This camera does not report whether {control:?} lock is available; leave {control:?} unset"),
            Self::Unsupported(control) => write!(f, "This camera cannot lock {control:?}; leave {control:?} unset or choose another camera"),
        }
    }
}
impl std::error::Error for CameraAutoLockPlanError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraAutoLockEntry {
    pub control: CameraAutoLockControl,
    pub value: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CameraAutoLockPlan([Option<CameraAutoLockEntry>; 2]);

impl CameraAutoLockPlan {
    pub fn entries(self) -> impl Iterator<Item = CameraAutoLockEntry> {
        self.0.into_iter().flatten()
    }
}

#[cfg(any(target_os = "android", test))]
pub(super) fn decode_lock_availability(
    data: Option<CameraMetadataValues<'_>>,
) -> Result<Option<bool>, CameraMetadataError> {
    match data {
        None => Ok(None),
        Some(CameraMetadataValues::Bytes([0])) => Ok(Some(false)),
        Some(CameraMetadataValues::Bytes([1])) => Ok(Some(true)),
        _ => Err(CameraMetadataError::MalformedAutoLockAvailability),
    }
}

impl CameraAutoLockCapabilities {
    /// Build at most two byte entries in AE/AWB order. Explicit requests
    /// require affirmative support; an omitted field creates no entry.
    /// This never applies the request, enables AE/AWB, or asserts that the
    /// requested controls have converged or taken effect.
    pub fn plan(self, request: CameraAutoLockRequest) -> Result<CameraAutoLockPlan, CameraAutoLockPlanError> {
        fn entry(
            control: CameraAutoLockControl, supported: Option<bool>, desired: Option<bool>,
        ) -> Result<Option<CameraAutoLockEntry>, CameraAutoLockPlanError> {
            let Some(locked) = desired else { return Ok(None) };
            match supported {
                Some(true) => Ok(Some(CameraAutoLockEntry { control, value: u8::from(locked) })),
                Some(false) => Err(CameraAutoLockPlanError::Unsupported(control)),
                None => Err(CameraAutoLockPlanError::NotReported(control)),
            }
        }
        Ok(CameraAutoLockPlan([
            entry(CameraAutoLockControl::Exposure, self.exposure, request.exposure)?,
            entry(CameraAutoLockControl::WhiteBalance, self.white_balance, request.white_balance)?,
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_metadata_distinguishes_unknown_false_and_invalid_byte() {
        assert_eq!(decode_lock_availability(None), Ok(None));
        assert_eq!(decode_lock_availability(Some(CameraMetadataValues::Bytes(&[0]))), Ok(Some(false)));
        assert_eq!(decode_lock_availability(Some(CameraMetadataValues::Bytes(&[1]))), Ok(Some(true)));
        for bad in [
            CameraMetadataValues::Bytes(&[]),
            CameraMetadataValues::Bytes(&[1, 0]),
            CameraMetadataValues::Bytes(&[2]),
            CameraMetadataValues::Int32(&[1]),
        ] {
            assert_eq!(decode_lock_availability(Some(bad)), Err(CameraMetadataError::MalformedAutoLockAvailability));
        }
    }

    #[test]
    fn lock_request_uses_only_supported_controls_and_native_byte_tags() {
        let wanted = CameraAutoLockRequest { exposure: Some(true), white_balance: Some(false) };
        let mut support = CameraAutoLockCapabilities { exposure: Some(true), white_balance: None };
        assert_eq!(support.plan(wanted), Err(CameraAutoLockPlanError::NotReported(CameraAutoLockControl::WhiteBalance)));
        support.white_balance = Some(false);
        assert_eq!(support.plan(wanted), Err(CameraAutoLockPlanError::Unsupported(CameraAutoLockControl::WhiteBalance)));
        assert_eq!(support.plan(CameraAutoLockRequest::default()).unwrap().entries().count(), 0);
        support.white_balance = Some(true);
        let mut plan = support.plan(wanted).unwrap().entries();
        assert_eq!(plan.next().map(|entry| (entry.control.request_tag(), entry.value)), Some((0x0001_0002, 1)));
        assert_eq!(plan.next().map(|entry| (entry.control.request_tag(), entry.value)), Some((0x0001_000a, 0)));
        assert!(plan.next().is_none());
    }
}
