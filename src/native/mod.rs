//! Direct public Android NDK resource ownership. No Java UI or private service.
#[cfg(target_os = "android")]
mod activity;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
mod activity_bootstrap;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
mod saved_state;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub use saved_state::NativeSavedState;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
mod atomic_file;
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub use atomic_file::{rename_noreplace, open_directory_beneath, open_regular, open_regular_beneath, AnchoredDirectory};
#[cfg(all(feature = "ui", target_os = "android"))]
pub(crate) use atomic_file::private_snapshot;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
#[allow(deprecated)]
pub use atomic_file::AtomicAppFile;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub use atomic_file::{
    AppFileLease, AtomicFile, AtomicFileCommitError, PublishedAppFileUpdate,
    open_published_app_file, refresh_published_app_file, try_app_file_lease,
};
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub use atomic_file::{CancellableStagedPipe, FileGenerationTransfer, StageSource, Staged, StagedPipeProgress};
#[cfg(target_os = "android")]
pub(crate) use atomic_file::BoundedPipeCopy;
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
mod sparse_file;
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_env = "gnu")))]
pub use sparse_file::{AppFileDataRange, PublishedSparseFile};
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_arch = "x86_64", target_pointer_width = "64", target_env = "gnu")))]
mod file_volume;
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_arch = "x86_64", target_pointer_width = "64", target_env = "gnu")))]
pub use file_volume::{AppFileAllocation, AppFileAllocationLimitExceeded, AppFileVolume};
#[cfg(any(target_os = "android", all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm", target_arch = "x86_64", target_arch = "x86"))))]
mod pipe_occupancy;
#[cfg(any(target_os = "android", all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm", target_arch = "x86_64", target_arch = "x86"))))]
pub use pipe_occupancy::{request_pipe_capacity, PipeOccupancy, MAX_APP_PIPE_CAPACITY_REQUEST};
#[cfg(any(
    all(target_os = "android", feature = "ui"),
    all(feature = "body-review", any(target_os = "android", target_os = "linux")),
))]
mod peer_credentials;
#[cfg(all(target_os = "android", feature = "ui"))]
pub(crate) use peer_credentials::peer_uid;
#[cfg(all(feature = "body-review", any(target_os = "android", target_os = "linux")))]
pub mod body_review;
pub mod encoding;
#[cfg(feature = "net-tools")]
mod interfaces;
#[cfg(feature = "net-tools")]
pub use interfaces::{network_interfaces, NetworkInterface};
#[cfg(feature = "net-tools")]
pub mod net_probe;
#[cfg(all(feature = "net-tools", any(target_os = "linux", target_os = "android"), any(target_arch = "arm", target_arch = "aarch64", target_arch = "x86", target_arch = "x86_64")))]
pub mod tun_relay;
#[cfg(all(feature = "root", any(target_os = "linux", target_os = "android"), any(target_arch = "arm", target_arch = "aarch64", target_arch = "x86", target_arch = "x86_64")))]
pub mod root;
mod local_time;
pub use local_time::LocalTime;
mod document_import;
pub use document_import::DocumentImport;
mod subtitles;
pub use subtitles::{parse_srt, write_srt, SubtitleCue};
mod event;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
mod event_counter;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub use event_counter::{
    EventNotify, NativeCounterGroupWait, NativeCounterWait, NativeEventCounter, NativeEventSemaphore, NativeEventSender, NativePermitWait,
};
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
mod directory_watch;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub use directory_watch::{
    DirectoryChange, DirectoryChangeFlags, DirectoryChanges, DirectoryTargetBatch, DirectoryTargetFilter, DirectoryTargetWait, DirectoryTargetsWait, NativeDirectoryWatch,
    MIN_DIRECTORY_EVENT_BYTES,
};
mod sensor_types;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
mod page_size;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
pub use page_size::NativePageSize;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
pub(crate) mod mapped_read_advice;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
mod sealed_memory;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
pub use sealed_memory::{
    SealedAppMemory, SealedAppMemoryView, SealedMemoryGenerationError, SealedMemorySupport,
    StrictMemfdUnavailable,
};
#[cfg(target_os = "android")]
mod shared_memory;
pub use sensor_types::{
    LatestMotionBatch, MotionAccuracy, MotionDirectRate, MotionReportingMode, MotionSample, MotionSampleWithAccuracy,
    MotionSampling, MotionSensor, MotionSensorCapabilities, MotionSensorProperties, SensorBatch,
    AmbientLightProperties, AmbientLightSample, AmbientTemperatureProperties, AmbientTemperatureSample, HumidityProperties, HumiditySample, MagneticFieldProperties, MagneticFieldSample, PressureProperties, PressureSample, ProximityProperties, ProximitySample, ProximityWakePolicy, SensorError, SensorSampling,
};
#[cfg(target_os = "android")]
pub use shared_memory::{
    JavaSharedMemory, SharedMapping, SharedMemory, SharedMemoryError, SharedSnapshot, SharedSnapshotError,
    SharedSnapshotRead, SharedSnapshotWriter,
};
#[cfg(target_os = "android")]
mod sensors;
#[cfg(target_os = "android")]
pub use activity::{
    install_native_activity, ActivityEvent, ActivityInputQueue, ActivityWindow, ContentRect,
    InputQueueEvent, NativeActivity, NativeActivityError, NativeActivityHandler,
    SurfaceEvent,
};
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use activity::NativeActivityContext;
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use sensors::AppMotionSensors;
#[cfg(target_os = "android")]
pub use sensors::{
    SensorManager, DirectMotionChannel, DirectMotionChannelError, MotionProbeSelection,
    AmbientLightSensorQueue, AmbientTemperatureSensorQueue, HumiditySensorQueue, MagneticFieldSensorQueue, MotionSensorPreflight, MotionSensorQueue, MotionSensorSelection, PressureSensorQueue, ProximitySensorQueue,
};
mod input_types;
pub use input_types::{AppKeySnapshot, NativeMotionMetadata, InputError, KeyDetails, MotionAction, MotionAxesSample, MotionAxis, MotionBatchPointer, MotionButtonEdge, MotionButtonRead, MotionClassification, MotionContactChange, MotionCoordinateSpaces, MotionSampleTime, PointerSample, PointerTool};
#[cfg(target_os = "android")]
mod input;
#[cfg(target_os = "android")]
pub use input::{
    InputQueue, BorrowedInputEvent, InputEventGuard, InputRegistration, MotionEvent, NextInput,
    AppMotionSnapshot,
};
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use input::AppInputQueue;
#[cfg(target_os = "android")]
pub(crate) use input::OwnedInputCopy;
#[cfg(target_os = "android")]
mod hardware_buffer;
mod surface_layout;
mod frame_rate;
pub use frame_rate::{FrameRateCompatibility, FrameRateHint, FrameRateSwitch};
#[cfg(target_os = "android")]
pub use hardware_buffer::{
    app_hardware_buffer_channel, AppHardwareBufferReceiver, AppHardwareBufferSender,
    HardwareAllocationSupport, HardwareBuffer, HardwareBufferError, HardwareBufferUsage, HardwareRead, HardwareReadRegion, HardwareWrite, HardwareWriteRegion,
    HardwareBufferId, JavaHardwareBuffer, JavaHardwareBufferDescription,
    P010HardwareBuffer, P010HardwareError, P010HardwareRead,
};
pub use surface_layout::{BufferLayout, BufferRotation, LayerColorSpace, LayerOpacity, LayerPlacement, SurfaceComposition, SurfaceBufferStyle, LayoutError, PixelFormat, PixelRect};
#[cfg(target_os = "android")]
mod window;
pub use event::{FdInterest, FdToken, LoopError, PollEvent, PollOutcome, ReadyFlags};
#[cfg(target_os = "android")]
pub use window::{NativeWindow, NativeWindowPreallocation, WindowBuffer, WindowError};
#[cfg(target_os = "android")]
mod looper;
#[cfg(target_os = "android")]
pub use looper::{Looper, RearmError, RegisterError, WakeHandle};
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use looper::NativeLooper;
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
mod egl;
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
mod egl_damage;
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
mod egl_redraw;
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
mod egl_swap_interval;
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
pub use egl_swap_interval::EglSwapIntervalBounds;
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
pub use egl_redraw::{EglPartialRedraw, EglRedrawPlan, EglRedrawRegion};
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
mod egl_timestamp_value;
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
pub use egl_timestamp_value::EglFrameStageTime;
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
pub use egl::{CurrentEgl, EglCompositorTiming, EglConfig, EglContext, EglDisplay, EglError, EglFrameTicket, EglFrameTimeReport, EglFrameTimes, EglSurface, EglSurfaceKind, EglSwapDamage};
#[cfg(any(target_os = "android", test))]
mod codec_color;
#[cfg(any(target_os = "android", test))]
pub use codec_color::{CodecColorRange, CodecColorStandard, CodecColorTransfer, CodecVideoColor};
#[cfg(feature = "media-codec")]
#[cfg(any(target_os = "android", test))]
mod codec_geometry;
#[cfg(feature = "media-codec")]
#[cfg(any(target_os = "android", test))]
pub use codec_geometry::{VideoCropBounds, VideoFrameGeometry, VideoFrameGeometryError};
#[cfg(feature = "media-codec")]
#[cfg(target_os = "android")]
mod media_codec;
#[cfg(feature = "media-codec")]
#[cfg(target_os = "android")]
pub use media_codec::{
    AacAudioConfig, AvcEncoderControls, AvcSurfaceConfig, AvcSurfaceEncodeConfig, AvcSurfaceEncoderOutput, CodecComponentName, CodecFormat, CodecOutput, CodecPacket, CodecPacketInfo, CodecRenderReports,
    AvcSurfaceDecoder, AvcSurfaceEncoder, InputResult, MediaCodec, MediaCodecError,
    SurfaceVideoFrame, SurfaceVideoOutput,
};
#[cfg(all(feature = "media-codec", target_os = "android"))]
#[deprecated(note = "renamed to native::MediaCodec")]
pub type NativeAudioCodec = MediaCodec;
#[cfg(all(feature = "media-codec", target_os = "android"))]
#[deprecated(note = "renamed to native::AvcSurfaceDecoder")]
pub type NativeAvcSurfaceDecoder<'window> = AvcSurfaceDecoder<'window>;
#[cfg(all(feature = "media-codec", target_os = "android"))]
#[deprecated(note = "renamed to native::AvcSurfaceEncoder")]
pub type NativeAvcSurfaceEncoder = AvcSurfaceEncoder;
#[cfg(all(feature = "media-codec", any(target_os = "android", test)))]
mod avc_preview;
#[cfg(all(feature = "media-codec", target_os = "android"))]
pub use avc_preview::{AvcPreview, VideoPreview, VideoPreviewFrame, VideoPreviewFrame as AvcPreviewFrame};
#[cfg(all(feature = "media-codec", target_os = "android"))]
mod avc_sequence;
#[cfg(all(feature = "media-codec", target_os = "android"))]
pub use avc_sequence::{AvcSequence, VideoSegment, VideoSegment as AvcSegment, VideoSequence};
mod font_text;
pub use font_text::{FontText, FontTextError};
#[cfg(target_os = "android")]
mod font_matcher;
#[cfg(target_os = "android")]
pub use font_matcher::{
    FontFamilyVariant, FontMatchError, FontPrefixMatch, FontVariationAxis, GenericFontFamily,
    SystemFontRun, SystemFontRuns, SystemUtf8FontRun, SystemUtf8FontRuns,
    SystemFontCatalog, SystemFontFace, SystemFontFaceStyle, SystemFontMatcher,
};
#[cfg(feature = "media-codec")]
#[cfg(any(target_os = "android", test))]
mod codec_render_state;
#[cfg(feature = "media-codec")]
#[cfg(target_os = "android")]
pub use codec_render_state::{CodecRenderSample, CodecRenderSnapshot};
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
mod frame_ticket;
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
mod choreographer;
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
pub use frame_ticket::{FrameError, FrameTiming, PreferredFrameTimeline};
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
pub use choreographer::{
    NativeDelayedFrameTicket, NativeFrameBudgetResult, NativeFrameBudgetTicket, NativeFrameTicket,
    NativeRefreshSubscription,
};
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
pub use frame_ticket::NativePresentationTarget;
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
mod refresh_slot;
#[cfg(feature = "graphics")]
#[cfg(any(target_os = "android", test))]
pub use refresh_slot::NativeRefreshPeriod;

#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
mod egl_image;
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
pub use egl_image::{EglHardwareTexture, EglImageError};
#[cfg(any(target_os = "android", test))]
mod image_encode;
#[cfg(target_os = "android")]
pub use image_encode::{encode_native_image, encode_native_linear_png16, encode_native_png};
#[cfg(any(target_os = "android", test))]
pub use image_encode::{ImageCompressionLevel, ImageEncodeError, ImageEncoding};
#[cfg(any(target_os = "android", test))]
#[deprecated(note = "renamed to native::ImageEncoding")]
pub type NativeImageEncoding = ImageEncoding;
mod data_space;
pub use data_space::{AndroidDataSpace, ColorRange, ColorStandard, ColorTransfer, DataSpaceDescription, ProducerDataSpace};
mod yuv_planes;
#[cfg(target_os = "android")]
mod yuv_reader;
#[cfg(any(target_os = "android", test))]
mod buffer_removal_state;
#[cfg(target_os = "android")]
mod buffer_removals;
#[cfg(target_os = "android")]
pub use buffer_removals::{BufferRemovalBatch, ImageBufferRemovals};
#[cfg(target_os = "android")]
pub use yuv_reader::{
    AppYuvFrame, AppYuvReader, BorrowedYuvHardwareBuffer, PendingYuvFrame, YuvConsumer,
    YuvFrameWaitError, YuvReaderError,
};
#[cfg(any(target_os = "android", test))]
mod acquire_fence_status;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
mod positive_fd;

mod p010;
pub use p010::{P010Error, P010RgbaMatrix, P010Rows, P010View};
#[cfg(target_os = "android")]
mod p010_image;
#[cfg(target_os = "android")]
pub use p010_image::{P010ImageError, P010ImageView};
pub use yuv_planes::{ConvertedYuvRgba, Yuv420View, YuvCrop, YuvPlane, YuvPlaneBytes, YuvPlaneError, YuvRgbaError, YuvRgbaMatrix};
#[cfg(any(target_os = "android", test))]
mod camera_timestamp;
#[cfg(any(target_os = "android", test))]
pub use camera_timestamp::CameraTimestampSource;
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
mod camera_dynamic_range;
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
pub use camera_dynamic_range::{CameraDynamicRangeCatalog, CameraDynamicRangeCheck, CameraDynamicRangeProfile};
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
mod camera_availability;
#[cfg(feature = "camera")]
#[cfg(target_os = "android")]
pub use camera_availability::{
    CameraAvailability, CameraAvailabilityChanges, CameraAvailabilityError, CameraAvailabilityStatus,
};
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
mod camera_metadata;
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
mod camera_ae_compensation;
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
pub use camera_ae_compensation::CameraAeCompensation;
#[cfg(feature = "camera")]
mod camera_stabilization;
#[cfg(feature = "camera")]
pub use camera_stabilization::{
    AdvertisedStabilizationModes, CameraOpticalStabilization, CameraStabilization,
    CameraStabilizationEntry, CameraStabilizationPlan, CameraStabilizationPlanError,
    CameraStabilizationRequest, CameraVideoStabilization, StabilizationAxis,
};
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
mod camera_focus;
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
pub use camera_focus::{CameraFocusCalibration, CameraFocusLimits};
#[cfg(feature = "camera")]
mod camera_auto_lock;
#[cfg(feature = "camera")]
pub use camera_auto_lock::{
    CameraAutoLockCapabilities, CameraAutoLockControl, CameraAutoLockEntry,
    CameraAutoLockPlan, CameraAutoLockPlanError, CameraAutoLockRequest,
};
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
mod camera_metering;
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
pub use camera_metering::{
    CameraMeteringControl, CameraMeteringError, CameraMeteringLimits, CameraMeteringRegion,
};
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
mod camera_topology;
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
pub use camera_topology::{CameraLogicalTopology, PhysicalCameraIds};
#[cfg(feature = "camera")]
#[cfg(any(target_os = "android", test))]
pub use camera_metadata::{
    CameraLensPose, CameraPoseReference, CameraSensorPoseTransform,
    CameraAeRateRange, CameraAeRateRanges, CameraAeTargetAssessment, CameraBayerRangeError, CameraBayerStaticCodeRange, CameraCaptureProgress, CameraCaptureSync, CameraControlSyncLatency, CameraHardwareLevel, CameraLegacyBrownConrady, CameraLensFacing, CameraLensIntrinsics, CameraManualPreflight, CameraManualSensorAssessment, CameraManualSensorLimits, CameraManualSensorTarget, CameraMetadataError, CameraMetadataValues, CameraRawStaticLevels, CameraSensorTestPattern, CameraSensorTestPatterns, CameraSolidColorError, CameraSolidColorTestPixel,
    CameraCroppingType, CameraZoomCapabilities, CameraZoomPlan, CameraZoomPlanError,
    CameraOutputCapacityCheck, CameraOutputCounts, CameraOutputTiming, CameraPlacement, CameraRational, CameraRequestPipeline, CameraSensorArrays, CameraSensorOrientation, CameraSensorRegion, CameraStreamCatalog,
    CameraStreamDirection, CameraStreamMode,
};
#[cfg(feature = "camera")]
#[cfg(target_os = "android")]
pub use camera_metadata::{CameraCharacteristicsSource, CameraMetadataRef, CameraMetadataSnapshot, VisibleCameraIds};
#[cfg(any(target_os = "android", test))]
mod image_decode;
#[cfg(any(target_os = "android", test))]
pub use image_decode::{AnimatedFrameBlend, AnimatedFrameDisposal, AnimatedFrameMetadata, AnimatedSourceDamage, AnimatedImageRepeat, DecodedAlphaMode, DecodedColorSpace, DecodedHardwareRgba, EncodedAnimationFrameRect, ImageCrop, ImageDecodeError, ImageDecodeOptions, ImageDecodeTargetSpace, ImageHeaderAlpha, ImageDecoderHeaderInfo, PackedRgba10, RgbaDecodeLayout, SampledImageDecode};
#[cfg(target_os = "android")]
pub use image_decode::{
    AnimatedFrameUpdate, AnimatedImageFrame, DecodedPackedRgba, DecodedRgba, DecodedRgbaF16,
    EncodedImageSource, F16ImageDecoder, ImageAnimation, ImageDecoder, ImageSource, PackedImageDecoder,
    probe_native_image_source_header, probe_native_image_source_header_from_file,
};
#[cfg(any(target_os = "android", test))]
#[deprecated(note = "renamed to native::ImageDecoderHeaderInfo")]
pub type NativeImageSourceHeader = ImageDecoderHeaderInfo;
#[cfg(target_os = "android")]
#[deprecated(note = "renamed to native::EncodedImageSource")]
pub type NativeImageSource<'encoded> = EncodedImageSource<'encoded>;
#[cfg(target_os = "android")]
#[deprecated(note = "renamed to native::F16ImageDecoder")]
pub type NativeF16ImageDecoder<'encoded> = F16ImageDecoder<'encoded>;
#[cfg(target_os = "android")]
#[deprecated(note = "renamed to native::PackedImageDecoder")]
pub type NativePackedImageDecoder<'encoded> = PackedImageDecoder<'encoded>;
#[cfg(target_os = "android")]
#[deprecated(note = "renamed to native::ImageAnimation")]
pub type NativeImageAnimation<'encoded, 'output> = ImageAnimation<'encoded, 'output>;
#[cfg(target_os = "android")]
#[deprecated(note = "renamed to native::AnimatedFrameUpdate")]
pub type NativeAnimatedFrameUpdate<'frame> = AnimatedFrameUpdate<'frame>;
#[cfg(target_os = "android")]
#[deprecated(note = "renamed to native::AnimatedImageFrame")]
pub type NativeAnimatedImageFrame<'frame> = AnimatedImageFrame<'frame>;
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use image_decode::NativeImageDecoder;
mod rgba_fit;
pub use rgba_fit::{blend_rgba, fit_rgba, overlay_rgba};
#[cfg(any(target_os = "android", test))]
mod image_rows;
#[cfg(any(target_os = "android", test))]
pub use image_rows::RgbaRows;
#[cfg(any(target_os = "android", all(test, unix)))]
mod image_readiness;
#[cfg(any(target_os = "android", all(test, unix)))]
pub use image_readiness::{ImageReadiness, ImageReadinessEvent};
#[cfg(target_os = "android")]
mod image_reader;
#[cfg(target_os = "android")]
mod ndk_symbols;
#[cfg(target_os = "android")]
pub(crate) use ndk_symbols::resolve_ndk_table;
#[cfg(target_os = "android")]
pub(crate) use image_reader::lookup_optional as lookup_native_symbol;
#[cfg(target_os = "android")]
pub use image_reader::{AppRgbaFrame, AppRgbaImage, AppRgbaQueue, ImageQueueError, RgbaColorTag, RgbaFrameInfo};
#[cfg(all(feature = "media-codec", any(target_os = "android", test)))]
mod aac_import;
#[cfg(all(feature = "media-codec", target_os = "android"))]
pub use aac_import::decode_aac_pcm16;
#[cfg(feature = "media-codec")]
#[cfg(any(target_os = "android", test))]
mod aac_export;
#[cfg(feature = "media-codec")]
#[cfg(target_os = "android")]
pub use aac_export::{encode_aac_m4a, encode_aac_m4a_stream};
#[cfg(feature = "media-codec")]
#[cfg(target_os = "android")]
mod media_container;
#[cfg(feature = "media-codec")]
#[cfg(target_os = "android")]
pub use media_container::{
    mp4_explicit_track_end_supported, AacDecodeInput, AacMediaExtractor, AacMp4Muxer, AtomicAacError, AtomicAacMp4Muxer, AtomicAvcAacMp4Muxer, AtomicAvcError, AtomicAvcMp4Muxer, AvcDecodeInput, AvcMediaExtractor, AvcMp4Muxer, AvcSyncSeek, ExtractedSample, MediaContainerError, MediaSyncSeek, Mp4VideoOrientation,
};
#[cfg(all(feature = "media-codec", any(target_os = "android", test)))]
mod avc_remux;
#[cfg(all(feature = "media-codec", target_os = "android"))]
pub use avc_remux::{avc_clip_info, avc_clip_window, avc_sync_before, remux_avc_with_aac, video_clip_window, AvcClipInfo, VideoClipInfo, VideoCodec};
#[cfg(all(feature = "media-codec", any(target_os = "android", test)))]
mod rgba_avc;
#[cfg(all(feature = "media-codec", target_os = "android"))]
pub use rgba_avc::{encode_rgba_avc, RgbaAvcConfig};
#[cfg(target_os = "android")]
mod local_binder;
#[cfg(target_os = "android")]
pub(crate) use local_binder::{call_scoped_app_binder, exchange_scoped_app_binder_memory};
#[cfg(target_os = "android")]
pub use local_binder::{AppLocalBinder, AppLocalBinderBuilder, LocalBinderError, WeakAppLocalBinder};
#[cfg(any(target_os = "android", test))]
mod thermal_state;
#[cfg(any(target_os = "android", test))]
mod thermal_thresholds;
#[cfg(any(target_os = "android", test))]
pub use thermal_thresholds::{NativeThermalThresholds, ThermalThresholdError};
#[cfg(any(target_os = "android", test))]
pub use thermal_state::{NativeThermalSnapshot, NativeThermalStatus};
#[cfg(target_os = "android")]
mod thermal;
#[cfg(target_os = "android")]
pub use thermal::{NativeThermalError, NativeThermalMonitor, NativeThermalThresholdReport, ThermalNotificationWait, ThermalNotifications, ThermalObserver};
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
mod work_breakdown;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub use work_breakdown::{NativeWorkBreakdown, WorkBreakdownError};
#[cfg(target_os = "android")]
mod performance_hint;
#[cfg(target_os = "android")]
pub use performance_hint::{with_current_hint_worker, AppHintWorker, AppHintWorkerGroup, PerformanceHintSession, HintPowerPreference, PerformanceHintError};
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use performance_hint::AppPerformanceHintSession;
#[cfg(feature = "net-tools")]
#[cfg(any(target_os = "android", all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm", target_arch = "x86_64", target_arch = "x86"))))]
mod datagram_timestamp;
#[cfg(feature = "net-tools")]
#[cfg(any(target_os = "android", all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm", target_arch = "x86_64", target_arch = "x86"))))]
pub use datagram_timestamp::{Ipv4UdpErrorOrigin, Ipv4UdpErrorQueue, Ipv4UdpExtendedError, Ipv6UdpErrorOrigin, Ipv6UdpErrorQueue, Ipv6UdpExtendedError, next_udp_datagram_size, ConnectedUdpBatchSender, DatagramBatchWait, DatagramParts, DatagramSendWait, MAX_CONNECTED_DATAGRAM_SEND_BATCH, DatagramQueueDrops, DatagramRealtime, DatagramStamp, ReceivedDatagram, Ipv4PacketInfo, Ipv4DatagramIngress, ReceivedIpv4Datagram, Ipv6PacketInfo, Ipv6DatagramIngress, ReceivedIpv6Datagram, DatagramHopLimit, ReceivedHopDatagram, DatagramEcn, DatagramTrafficClass, ReceivedTrafficDatagram, DatagramPacketInfo, ReceivedIpDatagram, TimestampedUdp, TcpInqRead, TcpInqReader, TcpInqWait, TcpReceiveQueueHint, MAX_TCP_INQ_READ_VECTORS, MAX_TIMESTAMPED_DATAGRAM_BATCH};
#[cfg(feature = "net-tools")]
#[cfg(any(target_os = "android", target_os = "linux"))]
mod udp_path_mtu;
#[cfg(feature = "net-tools")]
#[cfg(any(target_os = "android", target_os = "linux"))]
pub use udp_path_mtu::{connected_udp_path_mtu, ConnectedUdpPathMtu, UdpPathFamily};
#[cfg(feature = "net-tools")]
#[cfg(any(target_os = "android", all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm", target_arch = "x86_64", target_arch = "x86"))))]
mod tcp_transport_info;
#[cfg(feature = "net-tools")]
#[cfg(any(target_os = "android", all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm", target_arch = "x86_64", target_arch = "x86"))))]
pub use tcp_transport_info::{
    set_tcp_keepalive, set_tcp_notsent_low_watermark, set_tcp_user_timeout, tcp_keepalive,
    tcp_notsent_low_watermark, tcp_queue_depth, tcp_socket_buffer_limits, tcp_socket_memory,
    tcp_transport_info,
    tcp_user_timeout, TcpKeepalive, TcpKeepaliveOption, TcpQueueDepth, TcpSocketBufferLimits,
    TcpSocketMemory,
    TcpTransportInfo,
};
#[cfg(any(target_os = "android", target_os = "linux"))]
mod worker_affinity;
#[cfg(any(target_os = "android", target_os = "linux"))]
pub use worker_affinity::{
    current_worker_cpu, current_worker_cpu_mask, observe_worker_cpu_endpoints,
    with_narrowed_worker_affinity, WorkerAffinityOutcome, WorkerAffinityStartError,
    WorkerCpuEndpoints, WorkerCpuMask,
};
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
mod thread_label;
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
pub use thread_label::{with_native_thread_label, NativeThreadLabel};
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
mod thread_scheduling;
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
pub use thread_scheduling::{NativeThreadPolicy, NativeThreadScheduling};
#[cfg(any(target_os = "android", target_os = "linux"))]
mod worker_runqueue;
#[cfg(any(target_os = "android", target_os = "linux"))]
mod small_proc;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
mod process_resident;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
pub use process_resident::ProcessResidentEstimate;
#[cfg(any(target_os = "android", target_os = "linux"))]
pub use worker_runqueue::{WorkerRunQueueCounters, WorkerRunQueueUsage};
#[cfg(feature = "net-tools")]
mod dual_path;
#[cfg(feature = "net-tools")]
pub use dual_path::{DualPathSender, DualPathUdp, PathQuality, UdpPath, UdpRoute};
#[cfg(feature = "media-codec")]
mod call_video;
#[cfg(all(target_os = "android", feature = "media-codec", feature = "camera"))]
mod camera_record;
#[cfg(all(target_os = "android", feature = "media-codec", feature = "camera"))]
pub use camera_record::{CameraRecording, RecordingError, RecordingState};
#[cfg(feature = "media-codec")]
pub use call_video::{VideoAction, VideoAdaptation, VideoFeedback, VideoMode};
mod file_analysis;
pub use file_analysis::{analyze_files, inventory_files, FileAnalysis, FileInventory};
mod capability;
pub use capability::{ApiEligibility, NativeFacility, NativeRequirement};
#[cfg(feature = "vulkan")]
#[cfg(any(target_os = "android", test))]
mod vulkan_queue_family;
#[cfg(feature = "vulkan")]
#[cfg(any(target_os = "android", test))]
pub use vulkan_queue_family::VulkanQueueFamilyProperties;
#[cfg(feature = "vulkan")]
#[cfg(any(target_os = "android", test))]
mod vulkan_memory_plan;
#[cfg(feature = "vulkan")]
#[cfg(target_os = "android")]
mod vulkan;
#[cfg(feature = "vulkan")]
#[cfg(target_os = "android")]
pub use vulkan::{NativeVulkanF16Transfer, VulkanF16TransferError, NativeVulkanImageDevice, NativeVulkanInstance, NativeVulkanQueue, VulkanError, VulkanFenceWait, VulkanHardwareImage, VulkanTimestampSample};
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
mod surface_control;
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
pub use surface_control::{SurfaceControl, RetiredSurfaceBuffer, SurfaceCommit, SurfaceLayerError, SurfaceLayerVisibility, SurfacePresentationReport, SurfaceReclaim, SurfaceSubmitError};
#[cfg(feature = "graphics")]
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use surface_control::AppSurfaceLayer;
#[cfg(any(target_os = "android", test))]
mod surface_commit_state;
#[cfg(any(target_os = "android", test))]
pub use surface_commit_state::{SurfaceCommitStatus, SyncFenceStatus, SyncFenceStatus as SurfaceReleaseStatus};
#[cfg(any(target_os = "android", test))]
mod fence_wait;
#[cfg(target_os = "android")]
mod sync_fence;
#[cfg(target_os = "android")]
pub use sync_fence::{
    CancellableSyncFenceWait, SyncFence, NativeSyncFenceSummary, SyncFenceAdoptionError,
    SyncFenceAnyWait, SyncFenceGroupWait,
    MAX_NATIVE_SYNC_FENCE_GROUP,
};
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use sync_fence::NativeSyncFence;

#[cfg(any(target_os = "android", all(test, target_os = "linux", target_pointer_width = "64")))]
mod timer;
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_pointer_width = "64")))]
pub(crate) use timer::current_thread_cpu_time;
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_pointer_width = "64")))]
pub use timer::{measure_native_work, NativeTimer, NativeTimerWait, NativeWorkTiming, PeriodicTimerBatch, PeriodicTimerWait, PhaseAlignedTimer, ProcessCpuInterval, ProcessCpuSample, TimerCadence, TimerCadenceAdvance, TimerClock, TimerDeadline, TimerSchedule, WallClockTimer, WallClockTimerEvent};
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
mod process_usage;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
mod process_memory;
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
pub use process_memory::ProcessMemorySnapshot;
#[cfg(any(target_os = "android", test))]
mod bionic_heap;
#[cfg(any(target_os = "android", test))]
pub use bionic_heap::NativeHeapSnapshot;
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
mod process_fd;
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
pub use process_fd::ProcessFdSnapshot;
#[cfg(any(target_os = "android", all(target_os = "linux", target_env = "gnu")))]
pub use process_fd::{ProcessFdBudgetExceeded, ProcessFdLimit, ProcessFdLimits, ProcessFdPressure};
#[cfg(any(target_os = "android", all(target_os = "linux", test)))]
pub use process_usage::{ProcessResourceDelta, ProcessResourceUsage, WorkerResourceDelta, WorkerResourceUsage};
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_pointer_width = "64")))]
mod clock_correlation;
#[cfg(any(target_os = "android", all(test, target_os = "linux", target_pointer_width = "64")))]
pub use clock_correlation::{
    BootTimestampRange, CameraTimestampProjectionError, ClockOffsetChange, MonotonicTimestampRange,
    NativeClockCorrelation, RealtimeClockSample, RealtimeProjectionError,
};

#[cfg(any(target_os = "android", test))]
mod trace;
#[cfg(target_os = "android")]
pub use trace::{
    NativeAsyncTrace, begin_native_async_trace, native_trace_counter, native_trace_enabled,
    with_native_trace,
};


#[cfg(any(
    target_os = "android",
    all(target_os = "linux", test),
    all(target_os = "linux", feature = "net-tools", any(target_arch = "arm", target_arch = "aarch64", target_arch = "x86", target_arch = "x86_64")),
))]
mod packet_pair;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
mod descriptor_channel;
#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
pub use descriptor_channel::{
    app_fd_batch_channel, app_fd_channel, AppFdBatch, AppFdBatchReceiver, AppFdBatchSender, AppFdBatchWait,
    AppFdReceiver, AppFdSender, AppFdSendWait, AppFdWait, ReceivedAppFd, ReceivedAppFdBatch, MAX_APP_FD_BATCH,
};
