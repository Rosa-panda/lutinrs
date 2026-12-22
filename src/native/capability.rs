//! Minimum platform ABI inventory for the implemented native extension seams.
//! This is NOT a device capability claim: optional resources, services,
//! permissions, codecs, driver extensions and OS policy must be checked at use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeFacility {
    NativeActivity,
    NativeLooper,
    NativeTimer,
    AppTrace,
    NativeWindow,
    NativeInputQueue,
    SharedMemory,
    MotionSensors,
    HardwareBuffer,
    EglContext,
    VulkanQueue,
    VulkanHardwareImage,
    OwnSurfaceLayer,
    HardwareTexture,
    GpuCompletionFence,
    FrameTimestamp,
    PreferredFrameTimeline,
    RgbaImageQueue,
    AAudioOutput,
    AAudioCommunicationAttributes,
    AacCodec,
    AacMp4Muxer,
    AacMediaExtractor,
    LocalBinder,
    ThermalMonitor,
    ThermalHeadroom,
    PerformanceHint,
    AppOwnedVoipAccount,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeRequirement {
    pub min_api: u32,
    /// The implementation must resolve an optional API, extension, device
    /// resource, permission or service after the minimum API check.
    pub runtime_probe: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApiEligibility {
    /// Never attempt the API on this version.
    TooOld { minimum: u32 },
    /// Minimum public ABI is available; normal errors and OS policy apply.
    ApiEligible,
    /// API number is sufficient but runtime support must be checked.
    NeedsRuntimeProbe,
}
impl NativeFacility {
    pub const ALL: &[Self] = &[
        Self::NativeActivity,
        Self::NativeLooper,
        Self::NativeTimer,
        Self::AppTrace,
        Self::NativeWindow,
        Self::NativeInputQueue,
        Self::SharedMemory,
        Self::MotionSensors,
        Self::HardwareBuffer,
        Self::EglContext,
        Self::VulkanQueue,
        Self::VulkanHardwareImage,
        Self::OwnSurfaceLayer,
        Self::HardwareTexture,
        Self::GpuCompletionFence,
        Self::FrameTimestamp,
        Self::PreferredFrameTimeline,
        Self::RgbaImageQueue,
        Self::AAudioOutput,
        Self::AAudioCommunicationAttributes,
        Self::AacCodec,
        Self::AacMp4Muxer,
        Self::AacMediaExtractor,
        Self::LocalBinder,
        Self::ThermalMonitor,
        Self::ThermalHeadroom,
        Self::PerformanceHint,
        Self::AppOwnedVoipAccount,
    ];
    /// `lp64` describes the Android target ABI, not the build host. Frame
    /// timestamps before API29 are reliable only via the LP64 legacy entry.
    pub const fn requirement(self, lp64: bool) -> NativeRequirement {
        use NativeFacility::*;
        let (min_api, runtime_probe) = match self {
            NativeActivity | NativeLooper | NativeWindow | NativeInputQueue => (9, false),
            SharedMemory | NativeTimer => (26, false),
            AppTrace => (23, true),
            MotionSensors | HardwareBuffer => (26, true),
            EglContext => (9, true),
            VulkanQueue => (24, true),
            VulkanHardwareImage => (26, true),
            OwnSurfaceLayer => (29, true),
            HardwareTexture | GpuCompletionFence => (26, true),
            FrameTimestamp => (if lp64 { 24 } else { 29 }, true),
            PreferredFrameTimeline => (33, true),
            RgbaImageQueue => (26, true),
            AAudioOutput => (26, true),
            AAudioCommunicationAttributes => (28, true),
            AacCodec | AacMp4Muxer => (21, true),
            AacMediaExtractor => (28, true),
            LocalBinder => (29, true),
            ThermalMonitor => (30, true),
            ThermalHeadroom => (31, true),
            PerformanceHint => (33, true),
            AppOwnedVoipAccount => (34, true),
        };
        NativeRequirement {
            min_api,
            runtime_probe,
        }
    }
    pub const fn eligibility(self, api: u32, lp64: bool) -> ApiEligibility {
        let requirement = self.requirement(lp64);
        if api < requirement.min_api {
            ApiEligibility::TooOld {
                minimum: requirement.min_api,
            }
        } else if requirement.runtime_probe {
            ApiEligibility::NeedsRuntimeProbe
        } else {
            ApiEligibility::ApiEligible
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn declaration_inventory_has_no_false_device_guarantee() {
        for (index, facility) in NativeFacility::ALL.iter().enumerate() {
            assert!(!NativeFacility::ALL[..index].contains(facility));
            let minimum = facility.requirement(false).min_api;
            assert_eq!(
                facility.eligibility(minimum - 1, false),
                ApiEligibility::TooOld { minimum }
            );
        }
        assert_eq!(
            NativeFacility::HardwareTexture.eligibility(35, true),
            ApiEligibility::NeedsRuntimeProbe
        );
        assert_eq!(
            NativeFacility::AppOwnedVoipAccount.eligibility(33, true),
            ApiEligibility::TooOld { minimum: 34 }
        );
        assert_eq!(
            NativeFacility::FrameTimestamp.eligibility(26, false),
            ApiEligibility::TooOld { minimum: 29 }
        );
        assert_eq!(
            NativeFacility::FrameTimestamp.eligibility(26, true),
            ApiEligibility::NeedsRuntimeProbe
        );
    }
}
