//! Minimum platform ABI inventory for the implemented native extension seams.
//! This is NOT a device capability claim: optional resources, services,
//! permissions, codecs, driver extensions and OS policy must be checked at use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeFacility {
    NativeActivity,
    NativeLooper,
    NativeTimer,
    ThreadWorkTiming,
    AppTrace,
    NativeWindow,
    AppSurfaceJniHandoff,
    SurfaceTextureProducer,
    NativeInputQueue,
    JavaMotionEventCopy,
    SharedMemory,
    JavaSharedMemoryDuplication,
    ReadOnlySharedSnapshot,
    MotionSensors,
    MotionInactiveDirectChannel,
    HardwareBuffer,
    JavaHardwareBufferMetadata,
    EglContext,
    VulkanQueue,
    VulkanHardwareImage,
    OwnSurfaceLayer,
    HardwareTexture,
    GpuCompletionFence,
    FrameTimestamp,
    PreferredFrameTimeline,
    RgbaImageQueue,
    RgbaConsumerDefaultDataSpace,
    NativeImageDecode,
    NativePngEncode,
    AAudioOutput,
    AAudioPlaybackTimestamp,
    AAudioCommunicationAttributes,
    AAudioEffectSessionAllocation,
    AAudioResourceRelease,
    AAudioHardwareOutputFormat,
    AacCodec,
    CodecSurfaceRenderObservation,
    AacMp4Muxer,
    AacMediaExtractor,
    LocalBinder,
    LocalBinderWeakOwnership,
    ThermalMonitor,
    ThermalHeadroom,
    PerformanceHint,
    AppOwnedVoipAccount,
    AppOwnedVoipRegistrationObservation,
    DefaultNetworkCallback,
    DefaultNetworkPolicyCallback,
    CameraMetadata,
    SystemFontMatching,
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
        Self::ThreadWorkTiming,
        Self::AppTrace,
        Self::NativeWindow,
        Self::AppSurfaceJniHandoff,
        Self::SurfaceTextureProducer,
        Self::NativeInputQueue,
        Self::JavaMotionEventCopy,
        Self::SharedMemory,
        Self::JavaSharedMemoryDuplication,
        Self::ReadOnlySharedSnapshot,
        Self::MotionSensors,
        Self::MotionInactiveDirectChannel,
        Self::HardwareBuffer,
        Self::JavaHardwareBufferMetadata,
        Self::EglContext,
        Self::VulkanQueue,
        Self::VulkanHardwareImage,
        Self::OwnSurfaceLayer,
        Self::HardwareTexture,
        Self::GpuCompletionFence,
        Self::FrameTimestamp,
        Self::PreferredFrameTimeline,
        Self::RgbaImageQueue,
        Self::RgbaConsumerDefaultDataSpace,
        Self::NativeImageDecode,
        Self::NativePngEncode,
        Self::AAudioOutput,
        Self::AAudioPlaybackTimestamp,
        Self::AAudioCommunicationAttributes,
        Self::AAudioEffectSessionAllocation,
        Self::AAudioResourceRelease,
        Self::AAudioHardwareOutputFormat,
        Self::AacCodec,
        Self::CodecSurfaceRenderObservation,
        Self::AacMp4Muxer,
        Self::AacMediaExtractor,
        Self::LocalBinder,
        Self::LocalBinderWeakOwnership,
        Self::ThermalMonitor,
        Self::ThermalHeadroom,
        Self::PerformanceHint,
        Self::AppOwnedVoipAccount,
        Self::AppOwnedVoipRegistrationObservation,
        Self::DefaultNetworkCallback,
        Self::DefaultNetworkPolicyCallback,
        Self::CameraMetadata,
        Self::SystemFontMatching,
    ];
    /// Stable identifier used by the host capability matrix.
    pub const fn key(self) -> &'static str {
        match self {
            Self::NativeActivity => "native-activity",
            Self::NativeLooper => "native-looper",
            Self::NativeTimer => "native-timer",
            Self::ThreadWorkTiming => "thread-work-timing",
            Self::AppTrace => "app-trace",
            Self::NativeWindow => "native-window",
            Self::AppSurfaceJniHandoff => "app-surface-jni-handoff",
            Self::SurfaceTextureProducer => "surface-texture-producer",
            Self::NativeInputQueue => "native-input-queue",
            Self::JavaMotionEventCopy => "java-motion-event-copy",
            Self::SharedMemory => "shared-memory",
            Self::JavaSharedMemoryDuplication => "java-shared-memory-duplication",
            Self::ReadOnlySharedSnapshot => "read-only-shared-snapshot",
            Self::MotionSensors => "motion-sensors",
            Self::MotionInactiveDirectChannel => "motion-inactive-direct-channel",
            Self::HardwareBuffer => "hardware-buffer",
            Self::JavaHardwareBufferMetadata => "java-hardware-buffer-metadata",
            Self::EglContext => "egl-context",
            Self::VulkanQueue => "vulkan-queue",
            Self::VulkanHardwareImage => "vulkan-hardware-image",
            Self::OwnSurfaceLayer => "own-surface-layer",
            Self::HardwareTexture => "hardware-texture",
            Self::GpuCompletionFence => "gpu-completion-fence",
            Self::FrameTimestamp => "frame-timestamp",
            Self::PreferredFrameTimeline => "preferred-frame-timeline",
            Self::RgbaImageQueue => "rgba-image-queue",
            Self::RgbaConsumerDefaultDataSpace => "rgba-consumer-default-dataspace",
            Self::NativeImageDecode => "native-image-decode",
            Self::NativePngEncode => "native-png-encode",
            Self::AAudioOutput => "aaudio-output",
            Self::AAudioPlaybackTimestamp => "aaudio-playback-timestamp",
            Self::AAudioCommunicationAttributes => "aaudio-communication-attributes",
            Self::AAudioEffectSessionAllocation => "aaudio-effect-session-allocation",
            Self::AAudioResourceRelease => "aaudio-resource-release",
            Self::AAudioHardwareOutputFormat => "aaudio-hardware-output-format",
            Self::AacCodec => "aac-codec",
            Self::CodecSurfaceRenderObservation => "codec-surface-render-observation",
            Self::AacMp4Muxer => "aac-mp4-muxer",
            Self::AacMediaExtractor => "aac-media-extractor",
            Self::LocalBinder => "local-binder",
            Self::LocalBinderWeakOwnership => "local-binder-weak-ownership",
            Self::ThermalMonitor => "thermal-monitor",
            Self::ThermalHeadroom => "thermal-headroom",
            Self::PerformanceHint => "performance-hint",
            Self::AppOwnedVoipAccount => "app-owned-voip-account",
            Self::AppOwnedVoipRegistrationObservation => "app-owned-voip-registration-observation",
            Self::DefaultNetworkCallback => "default-network-callback",
            Self::DefaultNetworkPolicyCallback => "default-network-policy-callback",
            Self::CameraMetadata => "camera-metadata",
            Self::SystemFontMatching => "system-font-matching",
        }
    }

    /// `lp64` describes the Android target ABI, not the build host. Frame
    /// timestamps before API29 are reliable only via the LP64 legacy entry.
    /// ThreadWorkTiming reports the toolkit floor, not the introduction of clock_gettime.
    pub const fn requirement(self, lp64: bool) -> NativeRequirement {
        use NativeFacility::*;
        let (min_api, runtime_probe) = match self {
            NativeActivity | NativeLooper | NativeWindow | NativeInputQueue => (9, false),
            SharedMemory | NativeTimer | ThreadWorkTiming | ReadOnlySharedSnapshot => (26, false),
            AppSurfaceJniHandoff => (26, false),
            AppTrace => (23, true),
            JavaSharedMemoryDuplication => (27, true),
            MotionSensors
            | MotionInactiveDirectChannel
            | HardwareBuffer
            | JavaHardwareBufferMetadata => (26, true),
            EglContext => (9, true),
            VulkanQueue => (24, true),
            VulkanHardwareImage => (26, true),
            OwnSurfaceLayer => (29, true),
            HardwareTexture | GpuCompletionFence => (26, true),
            FrameTimestamp => (if lp64 { 24 } else { 29 }, true),
            PreferredFrameTimeline | CodecSurfaceRenderObservation => (33, true),
            RgbaImageQueue => (26, true),
            RgbaConsumerDefaultDataSpace | AAudioHardwareOutputFormat => (34, true),
            AAudioOutput | AAudioPlaybackTimestamp => (26, true),
            NativeImageDecode | NativePngEncode | AAudioResourceRelease => (30, true),
            AAudioCommunicationAttributes | AAudioEffectSessionAllocation => (28, true),
            AacCodec | AacMp4Muxer => (21, true),
            AacMediaExtractor | SurfaceTextureProducer => (28, true),
            LocalBinder
            | LocalBinderWeakOwnership
            | DefaultNetworkPolicyCallback
            | SystemFontMatching => (29, true),
            ThermalMonitor => (30, true),
            ThermalHeadroom | JavaMotionEventCopy => (31, true),
            PerformanceHint => (33, true),
            AppOwnedVoipAccount | AppOwnedVoipRegistrationObservation => (34, true),
            DefaultNetworkCallback | CameraMetadata => (24, true),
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
    fn new_native_seams_keep_separate_minimums_and_runtime_checks() {
        for (facility, floor) in [
            (NativeFacility::AAudioEffectSessionAllocation, 28),
            (NativeFacility::LocalBinderWeakOwnership, 29),
            (NativeFacility::AAudioResourceRelease, 30),
            (NativeFacility::AAudioHardwareOutputFormat, 34),
            (NativeFacility::RgbaConsumerDefaultDataSpace, 34),
            (NativeFacility::AppOwnedVoipRegistrationObservation, 34),
        ] {
            for lp64 in [false, true] {
                assert_eq!(
                    facility.eligibility(floor - 1, lp64),
                    ApiEligibility::TooOld { minimum: floor }
                );
                assert_eq!(
                    facility.eligibility(floor, lp64),
                    ApiEligibility::NeedsRuntimeProbe
                );
            }
        }
    }

    #[test]
    fn declaration_inventory_has_no_false_device_guarantee() {
        for (index, facility) in NativeFacility::ALL.iter().enumerate() {
            assert!(!NativeFacility::ALL[..index].contains(facility));
            assert!(!NativeFacility::ALL[..index]
                .iter()
                .any(|other| other.key() == facility.key()));
            assert!(facility
                .key()
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'));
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
