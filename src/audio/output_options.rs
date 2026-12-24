use super::{OutputCaptureRestriction, OutputChannelLayout, OutputDeviceId, OutputSpatialization};
use core::num::NonZeroU32;

const EXCLUSIVE: i32 = 0;
const SHARED: i32 = 1;

/// Sharing request for one output, independent of performance mode.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum OutputSharingPreference {
    /// Preserve mixing and reject any unexpected exclusive readback.
    #[default]
    Shared = SHARED,
    /// Ask Android for exclusive access; the opened stream may be shared.
    PreferExclusive = EXCLUSIVE,
}

impl OutputSharingPreference {
    pub(super) const fn accepts(self, actual: OutputSharingMode) -> bool {
        matches!(
            (self, actual),
            (_, OutputSharingMode::Shared)
                | (Self::PreferExclusive, OutputSharingMode::Exclusive)
        )
    }
}

/// Sharing mode reported by the opened AAudio stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputSharingMode {
    Exclusive,
    Shared,
    Unknown(i32),
}

impl OutputSharingMode {
    pub(super) const fn from_ndk(mode: i32) -> Self {
        match mode {
            EXCLUSIVE => Self::Exclusive,
            SHARED => Self::Shared,
            other => Self::Unknown(other),
        }
    }
}

const PERFORMANCE_NONE: i32 = 10;
const PERFORMANCE_POWER_SAVING: i32 = 11;
const PERFORMANCE_LOW_LATENCY: i32 = 12;

/// Advisory preference for one app-owned AAudio output.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(i32)]
pub enum OutputPerformancePreference {
    None = PERFORMANCE_NONE,
    PowerSaving = PERFORMANCE_POWER_SAVING,
    #[default]
    LowLatency = PERFORMANCE_LOW_LATENCY,
}

/// Actual performance mode reported for the open stream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OutputPerformanceMode {
    None,
    PowerSaving,
    LowLatency,
    Unknown(i32),
}
impl OutputPerformanceMode {
    pub(super) const fn from_ndk(mode: i32) -> Self {
        match mode {
            PERFORMANCE_NONE => Self::None,
            PERFORMANCE_POWER_SAVING => Self::PowerSaving,
            PERFORMANCE_LOW_LATENCY => Self::LowLatency,
            other => Self::Unknown(other),
        }
    }
}

/// Public app-output content categories from the Android API 28 AAudio ABI.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum OutputContentType {
    Speech = 1,
    Music = 2,
    Movie = 3,
    Sonification = 4,
}
impl OutputContentType {
    pub(super) const fn confirms(self, actual: i32) -> bool {
        self as i32 == actual
    }
}

/// Content type observed from an opened stream, separate from a request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ReportedOutputContentType {
    Unspecified,
    Known(OutputContentType),
    Other(i32),
}

impl ReportedOutputContentType {
    pub const fn from_ndk(raw: i32) -> Self {
        match raw {
            0 => Self::Unspecified,
            1 => Self::Known(OutputContentType::Speech),
            2 => Self::Known(OutputContentType::Music),
            3 => Self::Known(OutputContentType::Movie),
            4 => Self::Known(OutputContentType::Sonification),
            raw => Self::Other(raw),
        }
    }

    pub const fn as_ndk(self) -> i32 {
        match self {
            Self::Unspecified => 0,
            Self::Known(content) => content as i32,
            Self::Other(raw) => raw,
        }
    }
}

/// Independent opt-ins for one app-owned AAudio output. Unspecified options
/// do not request Android policy or route changes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AudioOutputOptions {
    pub(super) channel_layout: Option<OutputChannelLayout>,
    pub(super) capture_restriction: Option<OutputCaptureRestriction>,
    pub(super) allocate_effect_session: bool,
    pub(super) notices: bool,
    pub(super) performance: OutputPerformancePreference,
    pub(super) sharing: OutputSharingPreference,
    pub(super) platform_sample_rate: bool,
    pub(super) spatialization: Option<OutputSpatialization>,
    pub(super) content_type: Option<OutputContentType>,
    pub(super) required_output_device: Option<OutputDeviceId>,
    pub(super) fixed_callback_frames: Option<NonZeroU32>,
    pub(super) native_buffer_capacity: Option<NonZeroU32>,
}
impl AudioOutputOptions {
    pub const fn new() -> Self {
        Self {
            channel_layout: None,
            capture_restriction: None,
            allocate_effect_session: false,
            notices: false,
            performance: OutputPerformancePreference::LowLatency,
            sharing: OutputSharingPreference::Shared,
            platform_sample_rate: false,
            spatialization: None,
            content_type: None,
            native_buffer_capacity: None,
            fixed_callback_frames: None,
            required_output_device: None,
        }
    }

    pub const fn with_channel_layout(mut self, layout: OutputChannelLayout) -> Self {
        self.channel_layout = Some(layout);
        self
    }

    pub const fn with_capture_restriction(mut self, restriction: OutputCaptureRestriction) -> Self {
        self.capture_restriction = Some(restriction);
        self
    }

    pub const fn with_effect_session(mut self) -> Self {
        self.allocate_effect_session = true;
        self
    }

    /// Request the native stream's capacity, independently of the Rust PCM ring.
    /// Android may allocate a different capacity; inspect the opened stream.
    pub const fn with_native_buffer_capacity(mut self, frames: NonZeroU32) -> Self {
        self.native_buffer_capacity = Some(frames);
        self
    }

    /// Require an exact output callback quantum for fixed-block DSP.
    /// Leave this unset to let AAudio choose the optimum callback size.
    /// This is not the native buffer capacity or frames per device burst.
    pub const fn with_fixed_callback_frames(mut self, frames: NonZeroU32) -> Self {
        self.fixed_callback_frames = Some(frames);
        self
    }

    /// Request and verify one app-selected Android output. If Android does
    /// not report the exact device, don't open a stream that might start on
    /// the wrong output. This does not modify process- or device-wide policy.
    pub const fn with_required_output_device(mut self, device: OutputDeviceId) -> Self {
        self.required_output_device = Some(device);
        self
    }

    /// Request exclusive or shared access on this output only.
    /// With PreferExclusive, inspect the negotiated format before use and
    /// close promptly when idle. This adds no library retry or route change.
    pub const fn with_sharing_preference(mut self, sharing: OutputSharingPreference) -> Self {
        self.sharing = sharing;
        self
    }

    /// Request a performance mode; Android may choose another.
    /// The default preserves the library's original low-latency preference.
    pub const fn with_performance_preference(mut self, performance: OutputPerformancePreference) -> Self {
        self.performance = performance;
        self
    }

    /// Omit the native sample-rate request and let Android choose.
    /// In this mode the configured rate is ignored. Read the opened
    /// report before generating PCM; this library does not resample.
    pub const fn with_platform_sample_rate(mut self) -> Self {
        self.platform_sample_rate = true;
        self
    }

    /// Require a per-stream spatialization behavior with positive readback.
    /// Only explicit requests need the optional Android API 32 symbols.
    pub const fn with_spatialization(mut self, behavior: OutputSpatialization) -> Self {
        self.spatialization = Some(behavior);
        self
    }

    /// Require an Android content type on this app's output. The voice
    /// communication preset only accepts Speech; absence leaves presets intact.
    pub const fn with_content_type(mut self, content: OutputContentType) -> Self {
        self.content_type = Some(content);
        self
    }

    pub const fn with_control_notices(mut self) -> Self {
        self.notices = true;
        self
    }
}

#[cfg(test)]
#[test]
fn options_are_independent_and_only_explicitly_enabled() {
    let default = AudioOutputOptions::new();
    assert_eq!(default, AudioOutputOptions::default());
    assert!(!default.allocate_effect_session && !default.notices);
    assert!(!default.platform_sample_rate);
    assert_eq!(default.spatialization, None);
    assert_eq!(default.content_type, None);
    assert_eq!(default.with_content_type(OutputContentType::Speech).content_type, Some(OutputContentType::Speech));
    assert_eq!(default.with_spatialization(OutputSpatialization::Never).spatialization, Some(OutputSpatialization::Never));
    assert!(default.with_platform_sample_rate().platform_sample_rate);
    assert_eq!(default.channel_layout, None);
    assert_eq!(default.capture_restriction, None);
    assert_eq!(default.native_buffer_capacity, None);
    assert_eq!(default.fixed_callback_frames, None);
    assert_eq!(default.required_output_device, None);
    let options = default
        .with_channel_layout(OutputChannelLayout::Stereo)
        .with_capture_restriction(OutputCaptureRestriction::Disallow)
        .with_effect_session()
        .with_control_notices()
        .with_native_buffer_capacity(NonZeroU32::new(256).unwrap());
    assert_eq!(options.channel_layout, Some(OutputChannelLayout::Stereo));
    assert_eq!(
        options.capture_restriction,
        Some(OutputCaptureRestriction::Disallow)
    );
    assert!(options.allocate_effect_session && options.notices);
    assert_eq!(
        options.native_buffer_capacity.map(NonZeroU32::get),
        Some(256)
    );
    assert_eq!(
        options
            .with_channel_layout(OutputChannelLayout::QuadBack)
            .capture_restriction,
        Some(OutputCaptureRestriction::Disallow)
    );
}

#[cfg(test)]
#[test]
fn performance_preference_abi_and_readback_are_distinct() {
    let options = AudioOutputOptions::new();
    assert_eq!(options.performance as i32, 12);
    assert_eq!(options.with_performance_preference(OutputPerformancePreference::None).performance as i32, 10);
    assert_eq!(OutputPerformancePreference::PowerSaving as i32, 11);
    assert_eq!(OutputPerformanceMode::from_ndk(10), OutputPerformanceMode::None);
    assert_eq!(OutputPerformanceMode::from_ndk(11), OutputPerformanceMode::PowerSaving);
    assert_eq!(OutputPerformanceMode::from_ndk(12), OutputPerformanceMode::LowLatency);
    assert_eq!(OutputPerformanceMode::from_ndk(99), OutputPerformanceMode::Unknown(99));
}

#[cfg(test)]
#[test]
fn content_type_readback_uses_exact_android_api_codes() {
    use OutputContentType::{Movie, Music, Sonification, Speech};
    assert_eq!([Speech as i32, Music as i32, Movie as i32, Sonification as i32], [1, 2, 3, 4]);
    assert!(Speech.confirms(1) && Music.confirms(2) && Movie.confirms(3) && Sonification.confirms(4));
    assert!(!Speech.confirms(2) && !Movie.confirms(0) && !Music.confirms(-1));
}

#[cfg(test)]
#[test]
fn sharing_request_keeps_platform_fallback_distinct_from_grant() {
    use OutputSharingMode::{Exclusive, Shared, Unknown};
    use OutputSharingPreference as Request;
    let options = AudioOutputOptions::new();
    assert_eq!(options.sharing, Request::Shared);
    let preferred = options.with_sharing_preference(Request::PreferExclusive);
    assert_eq!(preferred.sharing as i32, 0);
    assert_eq!(options.sharing as i32, 1);
    assert_eq!(preferred.performance, options.performance);
    assert_eq!(OutputSharingMode::from_ndk(0), Exclusive);
    assert_eq!(OutputSharingMode::from_ndk(1), Shared);
    assert_eq!(OutputSharingMode::from_ndk(-1), Unknown(-1));
    assert!(Request::Shared.accepts(Shared));
    assert!(!Request::Shared.accepts(Exclusive));
    assert!(Request::PreferExclusive.accepts(Shared));
    assert!(Request::PreferExclusive.accepts(Exclusive));
    assert!(!Request::PreferExclusive.accepts(Unknown(-1)));
}

#[cfg(test)]
#[test]
fn reported_content_keeps_native_unspecified_known_and_future_values() {
    use ReportedOutputContentType::{Known, Other, Unspecified};
    assert_eq!(ReportedOutputContentType::from_ndk(0), Unspecified);
    assert_eq!(ReportedOutputContentType::from_ndk(1), Known(OutputContentType::Speech));
    assert_eq!(ReportedOutputContentType::from_ndk(4), Known(OutputContentType::Sonification));
    assert_eq!(ReportedOutputContentType::from_ndk(11), Other(11));
    assert_eq!(ReportedOutputContentType::from_ndk(-17).as_ndk(), -17);
}
