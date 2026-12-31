//! Minimum platform ABI inventory for the implemented native extension seams.
//! This is NOT a device capability claim: optional resources, services,
//! permissions, codecs, driver extensions and OS policy must be checked at use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeFacility {
    NativeActivity,
    NativeResourceQualifierMatch,
    NativeLooper,
    NativeTimer,
    ThreadWorkTiming,
    ProcessWorkTiming,
    ProcessResourceAccounting,
    AppTrace,
    AppAsyncTrace,
    NativeWindow,
    WindowBufferRotation,
    WindowProducerDataSpace,
    AppSurfaceJniHandoff,
    SurfaceTextureProducer,
    NativeInputQueue,
    NativeMotionBatch,
    NativeMotionButtonTransition,
    JavaMotionEventCopy,
    SharedMemory,
    JavaSharedMemoryDuplication,
    ReadOnlySharedSnapshot,
    AppHardwareBufferChannel,
    AppDescriptorBoundedReceive,
    AppMemoryTrimCallbacks,
    AppResourceConfigurationPayload,
    SealedMappingPageAdvice,
    AppTcpSendQueuePolicy,
    AppTcpKeepalivePolicy,
    AppTcpSocketMemory,
    AppTcpQueueDepth,
    AppUdpDatagramSize,
    SealedAppMemory,
    MotionSensors,
    MotionInactiveDirectChannel,
    HardwareBuffer,
    HardwareBufferIdentity,
    HardwareBufferWriteFenceGate,
    HardwareBufferPackedRegion,
    JavaHardwareBufferMetadata,
    EglContext,
    EglSwapDamage,
    EglBufferAgeRepair,
    EglPartialRedrawHint,
    EglFrameEventTimestamps,
    EglCompositorTiming,
    VulkanQueue,
    VulkanCoherentReadback,
    VulkanRgba8ImageReadback,
    VulkanAndroidF16Readback,
    VulkanHardwareImage,
    OwnSurfaceLayer,
    OwnSurfaceLayerDamage,
    OwnSurfaceLayerColor,
    OwnSurfaceLayerOpacity,
    OwnSurfaceLayerRotation,
    OwnSurfaceLayerPlacement,
    HardwareTexture,
    GpuCompletionFence,
    GpuFenceWait,
    FrameTimestamp,
    PreferredFrameTimeline,
    BudgetedFrameTimeline,
    RgbaImageQueue,
    NativeYuvBufferRemovals,
    NativeYuvAsyncAcquire,
    NativeP010HardwarePlanes,
    NativeP010ImageQueue,
    RgbaConsumerDefaultDataSpace,
    NativeImageDecode,
    NativeImageCrop,
    NativeImageStraightAlpha,
    NativeImageHalfFloat,
    NativeImageHardwareHalfFloat,
    NativeImageTargetColorSpace,
    NativeImageAnimation,
    NativePngEncode,
    NativeJpegWebpEncode,
    AAudioOutput,
    AAudioOutputPerformancePreference,
    AAudioPlatformChosenSampleRate,
    AAudioOutputSpatialization,
    AAudioOutputContentType,
    AAudioReportedOutputUsage,
    AAudioStartupObservation,
    AAudioControlNotices,
    AAudioFixedCallbackQuantum,
    AAudioPositionalOutput,
    AAudioOutputCaptureRestriction,
    AAudioPlaybackTimestamp,
    AAudioExactOutputDevice,
    AAudioBootTimePlaybackTimestamp,
    AAudioCommunicationAttributes,
    AAudioEffectSessionAllocation,
    AAudioResourceRelease,
    AAudioHardwareOutputFormat,
    AacCodec,
    AvcLiveEncoderControls,
    AvcDecoderSurfaceHandoff,
    NativeCodecDiagnostics,
    CodecSurfaceRenderObservation,
    AacMp4Muxer,
    Mp4ExplicitTrackEnd,
    AacMediaExtractor,
    SealedMemoryMediaExtractor,
    LocalBinder,
    LocalBinderWeakOwnership,
    ThermalMonitor,
    ThermalHeadroom,
    PerformanceHint,
    AdpfScopedWorkers,
    AdpfWorkerReplacement,
    AppOwnedVoipAccount,
    AppOwnedVoipRegistrationObservation,
    AppOwnedVoipMuteObservation,
    AppOwnedVoipEndpointIdentity,
    AppOwnedVoipCallIdentity,
    AppOwnedVoipDisconnectReason,
    AppOwnedVoipCallbackBudget,
    CommunicationOutputGate,
    AppAudioOutputInventory,
    DefaultNetworkCallback,
    AppSocketRouting,
    DefaultNetworkPolicyCallback,
    CameraMetadata,
    CameraLensPose,
    AppProximityOnChange,
    CameraLogicalTopology,
    CameraConcurrentPair,
    CameraMandatoryConcurrentStreams,
    AppAudioOutputProfileCatalog,
    SelectedDocumentPersistedRead,
    SelectedDocumentSizePreflight,
    CreatedDocumentWrite,
    SelectedDocumentOpenCancellation,
    SelectedDocumentNoReplacePublication,
    SelectedCameraAvailability,
    SelectedCameraAvailabilityWake,
    SelectedCameraPriorityWake,
    CameraDynamicRangeProfiles,
    OwnDialerRoleObservation,
    AppOwnedVoipAdmission,
    SystemFontMatching,
    AppDeviceProtectedContext,
    AppPrivatePreferenceListener,
    AppMagneticFieldQueue,
    SystemFontCatalog,
    GalleryImagePublication,
    PublishedGalleryImageSharesheet,
    WindowPreallocationHint,
    NativeImageAnimationMetadata,
    AppCommittedBack,
    AppPredictiveBack,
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
        Self::NativeResourceQualifierMatch,
        Self::NativeLooper,
        Self::NativeTimer,
        Self::ThreadWorkTiming,
        Self::ProcessWorkTiming,
        Self::ProcessResourceAccounting,
        Self::AppTrace,
        Self::AppAsyncTrace,
        Self::NativeWindow,
        Self::WindowBufferRotation,
        Self::WindowProducerDataSpace,
        Self::AppSurfaceJniHandoff,
        Self::SurfaceTextureProducer,
        Self::NativeInputQueue,
        Self::NativeMotionBatch,
        Self::NativeMotionButtonTransition,
        Self::JavaMotionEventCopy,
        Self::SharedMemory,
        Self::JavaSharedMemoryDuplication,
        Self::ReadOnlySharedSnapshot,
        Self::AppHardwareBufferChannel,
        Self::AppDescriptorBoundedReceive,
        Self::AppMemoryTrimCallbacks,
        Self::AppResourceConfigurationPayload,
        Self::SealedMappingPageAdvice,
        Self::AppTcpSendQueuePolicy,
        Self::AppTcpKeepalivePolicy,
        Self::AppTcpSocketMemory,
        Self::AppTcpQueueDepth,
        Self::AppUdpDatagramSize,
        Self::SealedAppMemory,
        Self::MotionSensors,
        Self::MotionInactiveDirectChannel,
        Self::HardwareBuffer,
        Self::HardwareBufferIdentity,
        Self::HardwareBufferWriteFenceGate,
        Self::HardwareBufferPackedRegion,
        Self::JavaHardwareBufferMetadata,
        Self::EglContext,
        Self::EglSwapDamage,
        Self::EglBufferAgeRepair,
        Self::EglPartialRedrawHint,
        Self::EglFrameEventTimestamps,
        Self::EglCompositorTiming,
        Self::VulkanQueue,
        Self::VulkanCoherentReadback,
        Self::VulkanRgba8ImageReadback,
        Self::VulkanAndroidF16Readback,
        Self::VulkanHardwareImage,
        Self::OwnSurfaceLayer,
        Self::OwnSurfaceLayerDamage,
        Self::OwnSurfaceLayerColor,
        Self::OwnSurfaceLayerOpacity,
        Self::OwnSurfaceLayerRotation,
        Self::OwnSurfaceLayerPlacement,
        Self::HardwareTexture,
        Self::GpuCompletionFence,
        Self::GpuFenceWait,
        Self::FrameTimestamp,
        Self::PreferredFrameTimeline,
        Self::BudgetedFrameTimeline,
        Self::RgbaImageQueue,
        Self::NativeYuvBufferRemovals,
        Self::NativeYuvAsyncAcquire,
        Self::NativeP010HardwarePlanes,
        Self::NativeP010ImageQueue,
        Self::RgbaConsumerDefaultDataSpace,
        Self::NativeImageDecode,
        Self::NativeImageCrop,
        Self::NativeImageStraightAlpha,
        Self::NativeImageHalfFloat,
        Self::NativeImageHardwareHalfFloat,
        Self::NativeImageTargetColorSpace,
        Self::NativeImageAnimation,
        Self::NativePngEncode,
        Self::NativeJpegWebpEncode,
        Self::AAudioOutput,
        Self::AAudioOutputPerformancePreference,
        Self::AAudioPlatformChosenSampleRate,
        Self::AAudioOutputSpatialization,
        Self::AAudioOutputContentType,
        Self::AAudioReportedOutputUsage,
        Self::AAudioStartupObservation,
        Self::AAudioControlNotices,
        Self::AAudioFixedCallbackQuantum,
        Self::AAudioPositionalOutput,
        Self::AAudioOutputCaptureRestriction,
        Self::AAudioPlaybackTimestamp,
        Self::AAudioExactOutputDevice,
        Self::AAudioBootTimePlaybackTimestamp,
        Self::AAudioCommunicationAttributes,
        Self::AAudioEffectSessionAllocation,
        Self::AAudioResourceRelease,
        Self::AAudioHardwareOutputFormat,
        Self::AacCodec,
        Self::AvcLiveEncoderControls,
        Self::AvcDecoderSurfaceHandoff,
        Self::NativeCodecDiagnostics,
        Self::CodecSurfaceRenderObservation,
        Self::AacMp4Muxer,
        Self::Mp4ExplicitTrackEnd,
        Self::AacMediaExtractor,
        Self::SealedMemoryMediaExtractor,
        Self::LocalBinder,
        Self::LocalBinderWeakOwnership,
        Self::ThermalMonitor,
        Self::ThermalHeadroom,
        Self::PerformanceHint,
        Self::AdpfScopedWorkers,
        Self::AdpfWorkerReplacement,
        Self::AppOwnedVoipAccount,
        Self::AppOwnedVoipRegistrationObservation,
        Self::AppOwnedVoipMuteObservation,
        Self::AppOwnedVoipEndpointIdentity,
        Self::AppOwnedVoipCallIdentity,
        Self::AppOwnedVoipDisconnectReason,
        Self::AppOwnedVoipCallbackBudget,
        Self::CommunicationOutputGate,
        Self::AppAudioOutputInventory,
        Self::DefaultNetworkCallback,
        Self::AppSocketRouting,
        Self::DefaultNetworkPolicyCallback,
        Self::CameraMetadata,
        Self::CameraLensPose,
        Self::AppProximityOnChange,
        Self::CameraLogicalTopology,
        Self::CameraConcurrentPair,
        Self::CameraMandatoryConcurrentStreams,
        Self::AppAudioOutputProfileCatalog,
        Self::SelectedDocumentPersistedRead,
        Self::SelectedDocumentSizePreflight,
        Self::CreatedDocumentWrite,
        Self::SelectedDocumentOpenCancellation,
        Self::SelectedDocumentNoReplacePublication,
        Self::SelectedCameraAvailability,
        Self::SelectedCameraAvailabilityWake,
        Self::SelectedCameraPriorityWake,
        Self::CameraDynamicRangeProfiles,
        Self::OwnDialerRoleObservation,
        Self::AppOwnedVoipAdmission,
        Self::SystemFontMatching,
        Self::AppDeviceProtectedContext,
        Self::AppPrivatePreferenceListener,
        Self::AppMagneticFieldQueue,
        Self::SystemFontCatalog,
        Self::GalleryImagePublication,
        Self::PublishedGalleryImageSharesheet,
        Self::WindowPreallocationHint,
        Self::NativeImageAnimationMetadata,
        Self::AppCommittedBack,
        Self::AppPredictiveBack,
    ];
    /// Stable identifier used by the host capability matrix.
    pub const fn key(self) -> &'static str {
        match self {
            Self::NativeActivity => "native-activity",
            Self::NativeResourceQualifierMatch => "native-resource-qualifier-match",
            Self::NativeLooper => "native-looper",
            Self::NativeTimer => "native-timer",
            Self::ThreadWorkTiming => "thread-work-timing",
            Self::ProcessWorkTiming => "process-work-timing",
            Self::ProcessResourceAccounting => "process-resource-accounting",
            Self::AppTrace => "app-trace",
            Self::AppAsyncTrace => "app-async-trace",
            Self::NativeWindow => "native-window",
            Self::WindowBufferRotation => "window-buffer-rotation",
            Self::WindowProducerDataSpace => "window-producer-dataspace",
            Self::AppSurfaceJniHandoff => "app-surface-jni-handoff",
            Self::SurfaceTextureProducer => "surface-texture-producer",
            Self::NativeInputQueue => "native-input-queue",
            Self::NativeMotionBatch => "native-motion-batch",
            Self::NativeMotionButtonTransition => "native-motion-button-transition",
            Self::JavaMotionEventCopy => "java-motion-event-copy",
            Self::SharedMemory => "shared-memory",
            Self::JavaSharedMemoryDuplication => "java-shared-memory-duplication",
            Self::ReadOnlySharedSnapshot => "read-only-shared-snapshot",
            Self::AppHardwareBufferChannel => "app-hardware-buffer-channel",
            Self::AppDescriptorBoundedReceive => "app-descriptor-bounded-receive",
            Self::AppMemoryTrimCallbacks => "app-memory-trim-callbacks",
            Self::AppResourceConfigurationPayload => "app-resource-configuration-payload",
            Self::SealedMappingPageAdvice => "sealed-mapping-page-advice",
            Self::AppTcpSendQueuePolicy => "app-tcp-send-queue-policy",
            Self::AppTcpKeepalivePolicy => "app-tcp-keepalive-policy",
            Self::AppTcpSocketMemory => "app-tcp-socket-memory",
            Self::AppTcpQueueDepth => "app-tcp-queue-depth",
            Self::AppUdpDatagramSize => "app-udp-datagram-size",
            Self::SealedAppMemory => "sealed-app-memory",
            Self::MotionSensors => "motion-sensors",
            Self::MotionInactiveDirectChannel => "motion-inactive-direct-channel",
            Self::HardwareBuffer => "hardware-buffer",
            Self::HardwareBufferIdentity => "hardware-buffer-identity",
            Self::HardwareBufferWriteFenceGate => "hardware-buffer-write-fence-gate",
            Self::HardwareBufferPackedRegion => "hardware-buffer-packed-region",
            Self::JavaHardwareBufferMetadata => "java-hardware-buffer-metadata",
            Self::EglContext => "egl-context",
            Self::EglSwapDamage => "egl-swap-damage",
            Self::EglBufferAgeRepair => "egl-buffer-age-repair",
            Self::EglPartialRedrawHint => "egl-partial-redraw-hint",
            Self::EglFrameEventTimestamps => "egl-frame-event-timestamps",
            Self::EglCompositorTiming => "egl-compositor-timing",
            Self::VulkanQueue => "vulkan-queue",
            Self::VulkanCoherentReadback => "vulkan-coherent-readback",
            Self::VulkanRgba8ImageReadback => "vulkan-rgba8-image-readback",
            Self::VulkanAndroidF16Readback => "vulkan-android-f16-readback",
            Self::VulkanHardwareImage => "vulkan-hardware-image",
            Self::OwnSurfaceLayer => "own-surface-layer",
            Self::OwnSurfaceLayerDamage => "own-surface-layer-damage",
            Self::OwnSurfaceLayerColor => "own-surface-layer-color",
            Self::OwnSurfaceLayerOpacity => "own-surface-layer-opacity",
            Self::OwnSurfaceLayerRotation => "own-surface-layer-rotation",
            Self::OwnSurfaceLayerPlacement => "own-surface-layer-placement",
            Self::HardwareTexture => "hardware-texture",
            Self::GpuCompletionFence => "gpu-completion-fence",
            Self::GpuFenceWait => "gpu-fence-wait",
            Self::FrameTimestamp => "frame-timestamp",
            Self::PreferredFrameTimeline => "preferred-frame-timeline",
            Self::BudgetedFrameTimeline => "budgeted-frame-timeline",
            Self::RgbaImageQueue => "rgba-image-queue",
            Self::NativeYuvBufferRemovals => "native-yuv-buffer-removals",
            Self::NativeYuvAsyncAcquire => "native-yuv-async-acquire",
            Self::NativeP010HardwarePlanes => "native-p010-hardware-planes",
            Self::NativeP010ImageQueue => "native-p010-image-queue",
            Self::RgbaConsumerDefaultDataSpace => "rgba-consumer-default-dataspace",
            Self::NativeImageDecode => "native-image-decode",
            Self::NativeImageCrop => "native-image-crop",
            Self::NativeImageStraightAlpha => "native-image-straight-alpha",
            Self::NativeImageHalfFloat => "native-image-half-float",
            Self::NativeImageHardwareHalfFloat => "native-image-hardware-half-float",
            Self::NativeImageTargetColorSpace => "native-image-target-color-space",
            Self::NativeImageAnimation => "native-image-animation",
            Self::NativePngEncode => "native-png-encode",
            Self::NativeJpegWebpEncode => "native-jpeg-webp-encode",
            Self::AAudioOutput => "aaudio-output",
            Self::AAudioOutputPerformancePreference => "aaudio-output-performance-preference",
            Self::AAudioPlatformChosenSampleRate => "aaudio-platform-chosen-sample-rate",
            Self::AAudioOutputSpatialization => "aaudio-output-spatialization",
            Self::AAudioOutputContentType => "aaudio-output-content-type",
            Self::AAudioReportedOutputUsage => "aaudio-reported-output-usage",
            Self::AAudioStartupObservation => "aaudio-startup-observation",
            Self::AAudioControlNotices => "aaudio-control-notices",
            Self::AAudioFixedCallbackQuantum => "aaudio-fixed-callback-quantum",
            Self::AAudioPositionalOutput => "aaudio-positional-output",
            Self::AAudioOutputCaptureRestriction => "aaudio-output-capture-restriction",
            Self::AAudioPlaybackTimestamp => "aaudio-playback-timestamp",
            Self::AAudioExactOutputDevice => "aaudio-exact-output-device",
            Self::AAudioBootTimePlaybackTimestamp => "aaudio-boottime-playback-timestamp",
            Self::AAudioCommunicationAttributes => "aaudio-communication-attributes",
            Self::AAudioEffectSessionAllocation => "aaudio-effect-session-allocation",
            Self::AAudioResourceRelease => "aaudio-resource-release",
            Self::AAudioHardwareOutputFormat => "aaudio-hardware-output-format",
            Self::AacCodec => "aac-codec",
            Self::AvcLiveEncoderControls => "avc-live-encoder-controls",
            Self::AvcDecoderSurfaceHandoff => "avc-decoder-surface-handoff",
            Self::NativeCodecDiagnostics => "native-codec-diagnostics",
            Self::CodecSurfaceRenderObservation => "codec-surface-render-observation",
            Self::AacMp4Muxer => "aac-mp4-muxer",
            Self::Mp4ExplicitTrackEnd => "mp4-explicit-track-end",
            Self::AacMediaExtractor => "aac-media-extractor",
            Self::SealedMemoryMediaExtractor => "sealed-memory-media-extractor",
            Self::LocalBinder => "local-binder",
            Self::LocalBinderWeakOwnership => "local-binder-weak-ownership",
            Self::ThermalMonitor => "thermal-monitor",
            Self::ThermalHeadroom => "thermal-headroom",
            Self::PerformanceHint => "performance-hint",
            Self::AdpfScopedWorkers => "adpf-scoped-workers",
            Self::AdpfWorkerReplacement => "adpf-worker-replacement",
            Self::AppOwnedVoipAccount => "app-owned-voip-account",
            Self::AppOwnedVoipRegistrationObservation => "app-owned-voip-registration-observation",
            Self::AppOwnedVoipMuteObservation => "app-owned-voip-mute-observation",
            Self::AppOwnedVoipEndpointIdentity => "app-owned-voip-endpoint-identity",
            Self::AppOwnedVoipCallIdentity => "app-owned-voip-call-identity",
            Self::AppOwnedVoipDisconnectReason => "app-owned-voip-disconnect-reason",
            Self::AppOwnedVoipCallbackBudget => "app-owned-voip-callback-budget",
            Self::CommunicationOutputGate => "communication-output-gate",
            Self::AppAudioOutputInventory => "app-audio-output-inventory",
            Self::DefaultNetworkCallback => "default-network-callback",
            Self::AppSocketRouting => "app-socket-routing",
            Self::DefaultNetworkPolicyCallback => "default-network-policy-callback",
            Self::CameraMetadata => "camera-metadata",
            Self::CameraLensPose => "camera-lens-pose",
            Self::AppProximityOnChange => "app-proximity-on-change",
            Self::CameraLogicalTopology => "camera-logical-topology",
            Self::CameraConcurrentPair => "camera-concurrent-pair",
            Self::CameraMandatoryConcurrentStreams => "camera-mandatory-concurrent-streams",
            Self::AppAudioOutputProfileCatalog => "app-audio-output-profile-catalog",
            Self::SelectedDocumentPersistedRead => "selected-document-persisted-read",
            Self::SelectedDocumentSizePreflight => "selected-document-size-preflight",
            Self::CreatedDocumentWrite => "created-document-write",
            Self::SelectedDocumentOpenCancellation => "selected-document-open-cancellation",
            Self::SelectedDocumentNoReplacePublication => "selected-document-no-replace-publication",
            Self::SelectedCameraAvailability => "selected-camera-availability",
            Self::SelectedCameraAvailabilityWake => "selected-camera-availability-wake",
            Self::SelectedCameraPriorityWake => "selected-camera-priority-wake",
            Self::CameraDynamicRangeProfiles => "camera-dynamic-range-profiles",
            Self::OwnDialerRoleObservation => "own-dialer-role-observation",
            Self::AppOwnedVoipAdmission => "app-owned-voip-admission",
            Self::SystemFontMatching => "system-font-matching",
            Self::AppDeviceProtectedContext => "app-device-protected-context",
            Self::AppPrivatePreferenceListener => "app-private-preference-listener",
            Self::AppMagneticFieldQueue => "app-magnetic-field-queue",
            Self::SystemFontCatalog => "system-font-catalog",
            Self::GalleryImagePublication => "gallery-image-publication",
            Self::PublishedGalleryImageSharesheet => "published-gallery-image-sharesheet",
            Self::WindowPreallocationHint => "window-preallocation-hint",
            Self::NativeImageAnimationMetadata => "native-image-animation-metadata",
            Self::AppCommittedBack => "app-committed-back",
            Self::AppPredictiveBack => "app-predictive-back",
        }
    }

    /// `lp64` describes the Android target ABI, not the build host. Frame
    /// timestamps before API29 are reliable only via the LP64 legacy entry.
    /// ThreadWorkTiming reports the toolkit floor, not the introduction of clock_gettime.
    pub const fn requirement(self, lp64: bool) -> NativeRequirement {
        use NativeFacility::*;
        let (min_api, runtime_probe) = match self {
            NativeActivity | NativeLooper | NativeWindow | NativeInputQueue => (9, false),
            SharedMemory | NativeTimer | ThreadWorkTiming | ProcessWorkTiming | ProcessResourceAccounting | ReadOnlySharedSnapshot => (26, false),
            // These checked direct symbols work at the toolkit's API 26
            // package floor; this does not date the matcher introduction.
            AppSurfaceJniHandoff | NativeResourceQualifierMatch | NativeMotionBatch => (26, false),
            AppTrace | AppSocketRouting => (23, true),
            JavaSharedMemoryDuplication => (27, true),
            MotionSensors
            | MotionInactiveDirectChannel
            | HardwareBuffer
            | HardwareBufferWriteFenceGate
            | HardwareBufferPackedRegion
            | JavaHardwareBufferMetadata => (26, true),
            EglContext => (9, true),
            // EGL capabilities depend on advertised display extensions, not
            // only on the Android version. Use this toolkit's package floor.
            EglSwapDamage
            | EglBufferAgeRepair
            | EglPartialRedrawHint
            | EglFrameEventTimestamps
            | EglCompositorTiming => (26, true),
            // Static admission floors only. In particular: a Context
            // scope is not an unlock state, a valid window may decline a
            // hint, and Activity/MediaStore policy still applies.
            AppDeviceProtectedContext => (24, true),
            AppPrivatePreferenceListener | AppMagneticFieldQueue => (26, true),
            SystemFontCatalog | GalleryImagePublication | PublishedGalleryImageSharesheet => (29, true),
            WindowPreallocationHint => (30, true),
            NativeImageAnimationMetadata => (31, true),
            AppCommittedBack => (33, true),
            AppPredictiveBack => (34, true),
            WindowBufferRotation => (26, false),
            WindowProducerDataSpace => (28, true),
            // These require a physical graphics queue plus compatible host
            // memory/image support; the API number is not a claim of either.
            VulkanQueue | VulkanCoherentReadback | VulkanRgba8ImageReadback => (24, true),
            VulkanHardwareImage => (26, true),
            OwnSurfaceLayer
            | OwnSurfaceLayerDamage
            | OwnSurfaceLayerColor
            | OwnSurfaceLayerOpacity => (29, true),
            OwnSurfaceLayerRotation | OwnSurfaceLayerPlacement => (31, true),
            HardwareTexture | GpuCompletionFence | GpuFenceWait => (26, true),
            FrameTimestamp => (if lp64 { 24 } else { 29 }, true),
            PreferredFrameTimeline | BudgetedFrameTimeline | CodecSurfaceRenderObservation | NativeMotionButtonTransition => {
                (33, true)
            }
            RgbaImageQueue | NativeYuvBufferRemovals | NativeYuvAsyncAcquire => (26, true),
            NativeP010HardwarePlanes => (33, true),
            RgbaConsumerDefaultDataSpace | AAudioHardwareOutputFormat | NativeP010ImageQueue => (34, true),
            AAudioOutput
            | AAudioOutputPerformancePreference
            | AAudioPlatformChosenSampleRate
            | AAudioPlaybackTimestamp
            | AAudioExactOutputDevice
            | AAudioBootTimePlaybackTimestamp
            | AAudioStartupObservation
            | AAudioControlNotices | AAudioFixedCallbackQuantum => (26, true),
            AAudioPositionalOutput | AAudioOutputSpatialization => (32, true),
            AAudioOutputCaptureRestriction => (29, true),
            NativeImageDecode
            | NativeImageCrop
            | NativeImageStraightAlpha
            | NativeImageHalfFloat
            | NativeImageHardwareHalfFloat
            | VulkanAndroidF16Readback
            | NativeImageTargetColorSpace
            | NativePngEncode
            | NativeJpegWebpEncode
            | AAudioResourceRelease => (30, true),
            AAudioCommunicationAttributes | AAudioEffectSessionAllocation | AAudioOutputContentType | AAudioReportedOutputUsage => (28, true),
            AacCodec | AacMp4Muxer => (21, true),
            Mp4ExplicitTrackEnd => (30, true),
            AvcLiveEncoderControls | AvcDecoderSurfaceHandoff => (26, true),
            NativeCodecDiagnostics => (28, true),
            AacMediaExtractor | SurfaceTextureProducer => (28, true),
            LocalBinder
            | LocalBinderWeakOwnership
            | DefaultNetworkPolicyCallback
            | SystemFontMatching
            | AppAsyncTrace => (29, true),
            // Package-floor gates. User/kernel-dependent registrations,
            // allocations and sockopts still need their actual runtime checks.
            AppDescriptorBoundedReceive | AppResourceConfigurationPayload => (26, false),
            AppHardwareBufferChannel | AppMemoryTrimCallbacks
            | AppTcpSendQueuePolicy | AppTcpKeepalivePolicy | AppTcpSocketMemory
            | AppTcpQueueDepth | AppUdpDatagramSize => (26, true),
            SealedMappingPageAdvice => (30, true),
            // Sealed memory additionally needs a Linux 6.3+ kernel
            // (MFD_NOEXEC_SEAL); SealedAppMemory::probe_support checks it.
            ThermalMonitor | SealedAppMemory | SealedMemoryMediaExtractor => (30, true),
            AppProximityOnChange => (26, true),
            ThermalHeadroom | JavaMotionEventCopy | HardwareBufferIdentity | NativeImageAnimation => {
                (31, true)
            }
            PerformanceHint | AdpfScopedWorkers => (33, true),
            AdpfWorkerReplacement => (34, true),
            CommunicationOutputGate | AppAudioOutputInventory => (26, true),
            AppOwnedVoipAccount
            | AppOwnedVoipRegistrationObservation
            | AppOwnedVoipMuteObservation
            | AppOwnedVoipEndpointIdentity
            | AppOwnedVoipCallIdentity
            | AppOwnedVoipDisconnectReason
            | AppOwnedVoipCallbackBudget => (34, true),
            // The lens pose reader uses the standard characteristics surface.
            // Its individual optional keys (including the reference) can be absent.
            DefaultNetworkCallback | CameraMetadata | CameraLensPose | SelectedCameraAvailability
            | SelectedCameraAvailabilityWake => (24, true),
            CameraLogicalTopology | SelectedCameraPriorityWake => (29, true),
            CameraConcurrentPair | CameraMandatoryConcurrentStreams => (30, true),
            AppAudioOutputProfileCatalog => (31, true),
            CreatedDocumentWrite | SelectedDocumentOpenCancellation | SelectedDocumentPersistedRead
            | SelectedDocumentSizePreflight => (19, true),
            SelectedDocumentNoReplacePublication => (30, true),
            CameraDynamicRangeProfiles => (33, true),
            OwnDialerRoleObservation => (29, true),
            AppOwnedVoipAdmission => (34, true),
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
    fn app_channels_callbacks_and_socket_policy_have_explicit_static_floors() {
        use NativeFacility::*;
        for (facility, key, floor, runtime) in [
            (AppHardwareBufferChannel, "app-hardware-buffer-channel", 26, true),
            (AppDescriptorBoundedReceive, "app-descriptor-bounded-receive", 26, false),
            (AppMemoryTrimCallbacks, "app-memory-trim-callbacks", 26, true),
            (AppResourceConfigurationPayload, "app-resource-configuration-payload", 26, false),
            (SealedMappingPageAdvice, "sealed-mapping-page-advice", 30, true),
            (AppTcpSendQueuePolicy, "app-tcp-send-queue-policy", 26, true),
            (AppTcpKeepalivePolicy, "app-tcp-keepalive-policy", 26, true),
            (AppTcpSocketMemory, "app-tcp-socket-memory", 26, true),
            (AppTcpQueueDepth, "app-tcp-queue-depth", 26, true),
            (AppUdpDatagramSize, "app-udp-datagram-size", 26, true),
            (NativeMotionButtonTransition, "native-motion-button-transition", 33, true),
            (AAudioReportedOutputUsage, "aaudio-reported-output-usage", 28, true),
            (AppOwnedVoipCallIdentity, "app-owned-voip-call-identity", 34, true),
            (CameraLensPose, "camera-lens-pose", 24, true),
            (HardwareBufferWriteFenceGate, "hardware-buffer-write-fence-gate", 26, true),
            (HardwareBufferPackedRegion, "hardware-buffer-packed-region", 26, true),
        ] {
            assert!(NativeFacility::ALL.contains(&facility));
            assert_eq!(facility.key(), key);
            for lp64 in [false, true] {
                assert_eq!(
                    facility.eligibility(floor - 1, lp64),
                    ApiEligibility::TooOld { minimum: floor }
                );
                assert_eq!(
                    facility.eligibility(floor, lp64),
                    if runtime {
                        ApiEligibility::NeedsRuntimeProbe
                    } else {
                        ApiEligibility::ApiEligible
                    }
                );
            }
        }
    }

    #[test]
    fn new_native_seams_keep_separate_minimums_and_runtime_checks() {
        for (facility, floor) in [
            (NativeFacility::AAudioOutputPerformancePreference, 26),
            (NativeFacility::AAudioPlatformChosenSampleRate, 26),
            (NativeFacility::AAudioOutputSpatialization, 32),
            (NativeFacility::AAudioOutputContentType, 28),
            (NativeFacility::AAudioEffectSessionAllocation, 28),
            (NativeFacility::LocalBinderWeakOwnership, 29),
            (NativeFacility::AAudioResourceRelease, 30),
            (NativeFacility::AAudioHardwareOutputFormat, 34),
            (NativeFacility::RgbaConsumerDefaultDataSpace, 34),
            (NativeFacility::AppOwnedVoipRegistrationObservation, 34),
            (NativeFacility::Mp4ExplicitTrackEnd, 30),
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
    fn app_owned_native_extensions_report_distinct_floors() {
        assert!(NativeFacility::ALL.contains(&NativeFacility::NativeMotionBatch));
        assert_eq!(NativeFacility::NativeMotionBatch.key(), "native-motion-batch");
        assert_eq!(
            NativeFacility::NativeMotionBatch.eligibility(25, true),
            ApiEligibility::TooOld { minimum: 26 }
        );
        assert_eq!(
            NativeFacility::NativeMotionBatch.eligibility(26, true),
            ApiEligibility::ApiEligible
        );
        assert_eq!(
            NativeFacility::JavaMotionEventCopy.eligibility(30, true),
            ApiEligibility::TooOld { minimum: 31 }
        );
        assert_eq!(
            NativeFacility::NativeResourceQualifierMatch.eligibility(26, true),
            ApiEligibility::ApiEligible
        );
        for (facility, key, floor) in [
            (NativeFacility::AppAsyncTrace, "app-async-trace", 29),
            (
                NativeFacility::HardwareBufferIdentity,
                "hardware-buffer-identity",
                31,
            ),
            (NativeFacility::GpuFenceWait, "gpu-fence-wait", 26),
            (
                NativeFacility::BudgetedFrameTimeline,
                "budgeted-frame-timeline",
                33,
            ),
            (
                NativeFacility::NativeYuvBufferRemovals,
                "native-yuv-buffer-removals",
                26,
            ),
            (
                NativeFacility::NativeYuvAsyncAcquire,
                "native-yuv-async-acquire",
                26,
            ),
            (NativeFacility::AppSocketRouting, "app-socket-routing", 23),
            (NativeFacility::CommunicationOutputGate, "communication-output-gate", 26),
            (NativeFacility::AppAudioOutputInventory, "app-audio-output-inventory", 26),
            (NativeFacility::AppProximityOnChange, "app-proximity-on-change", 26),
            (NativeFacility::CameraLogicalTopology, "camera-logical-topology", 29),
            (NativeFacility::SelectedCameraPriorityWake, "selected-camera-priority-wake", 29),
            (NativeFacility::CameraConcurrentPair, "camera-concurrent-pair", 30),
            (NativeFacility::CameraMandatoryConcurrentStreams, "camera-mandatory-concurrent-streams", 30),
            (NativeFacility::AppAudioOutputProfileCatalog, "app-audio-output-profile-catalog", 31),
            (NativeFacility::SelectedDocumentPersistedRead, "selected-document-persisted-read", 19),
            (NativeFacility::SelectedDocumentSizePreflight, "selected-document-size-preflight", 19),
            (NativeFacility::VulkanCoherentReadback, "vulkan-coherent-readback", 24),
            (NativeFacility::VulkanRgba8ImageReadback, "vulkan-rgba8-image-readback", 24),
            (NativeFacility::VulkanAndroidF16Readback, "vulkan-android-f16-readback", 30),
            (NativeFacility::NativeImageHardwareHalfFloat, "native-image-hardware-half-float", 30),
            (NativeFacility::SealedMemoryMediaExtractor, "sealed-memory-media-extractor", 30),
        ] {
            assert!(NativeFacility::ALL.contains(&facility));
            assert_eq!(facility.key(), key);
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
    fn modern_native_facilities_have_explicit_floor_and_probe() {
        use NativeFacility::*;
        for (facility, floor) in [
            (AppDeviceProtectedContext, 24),
            (AppPrivatePreferenceListener, 26),
            (AppMagneticFieldQueue, 26),
            (SystemFontCatalog, 29),
            (GalleryImagePublication, 29),
            (PublishedGalleryImageSharesheet, 29),
            (WindowPreallocationHint, 30),
            (NativeImageAnimationMetadata, 31),
            (AppCommittedBack, 33),
            (AppPredictiveBack, 34),
            (WindowProducerDataSpace, 28),
            (EglSwapDamage, 26),
            (EglBufferAgeRepair, 26),
            (EglPartialRedrawHint, 26),
            (EglFrameEventTimestamps, 26),
            (EglCompositorTiming, 26),
            (OwnSurfaceLayerDamage, 29),
            (OwnSurfaceLayerColor, 29),
            (OwnSurfaceLayerOpacity, 29),
            (OwnSurfaceLayerRotation, 31),
            (OwnSurfaceLayerPlacement, 31),
            (AvcLiveEncoderControls, 26),
            (AvcDecoderSurfaceHandoff, 26),
            (NativeCodecDiagnostics, 28),
            (AppOwnedVoipMuteObservation, 34),
            (AppOwnedVoipEndpointIdentity, 34),
            (NativeImageCrop, 30),
            (NativeImageStraightAlpha, 30),
            (NativeImageAnimation, 31),
            (NativeJpegWebpEncode, 30),
            (AppOwnedVoipDisconnectReason, 34),
            (AAudioExactOutputDevice, 26),
            (AAudioBootTimePlaybackTimestamp, 26),
        ] {
            assert!(NativeFacility::ALL.contains(&facility));
            for lp64 in [false, true] {
                assert_eq!(
                    facility.requirement(lp64),
                    NativeRequirement {
                        min_api: floor,
                        runtime_probe: true
                    }
                );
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
        assert_eq!(
            WindowBufferRotation.eligibility(26, true),
            ApiEligibility::ApiEligible
        );
    }

    #[test]
    fn declaration_inventory_has_no_false_device_guarantee() {
        for (index, facility) in NativeFacility::ALL.iter().enumerate() {
            assert!(!NativeFacility::ALL[..index].contains(facility));
            assert!(
                !NativeFacility::ALL[..index]
                    .iter()
                    .any(|other| other.key() == facility.key())
            );
            assert!(
                facility
                    .key()
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            );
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

#[cfg(test)]
#[test]
fn p010_native_allocation_and_queue_have_distinct_api_floors() {
    for lp64 in [false, true] {
        let alloc = NativeFacility::NativeP010HardwarePlanes.requirement(lp64);
        let queue = NativeFacility::NativeP010ImageQueue.requirement(lp64);
        assert_eq!((alloc.min_api, queue.min_api), (33, 34));
        assert!(alloc.runtime_probe && queue.runtime_probe);
    }
}
