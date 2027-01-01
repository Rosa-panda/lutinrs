//! Rust-owned low-latency AAudio output stream.
//! The native callback copies preallocated interleaved PCM, pads underruns,
//! and publishes errors without blocking, allocation, JNI or network I/O.
#[path = "voice_input.rs"]
mod voice_input;
pub use voice_input::AudioInputStream;
#[allow(deprecated)]
pub use voice_input::VoiceInput;

use super::{ClockedPlaybackTimestamp, PlaybackClock};
use super::{output_device::classify_device, OutputDeviceId, OutputDeviceStatus, PlaybackQueueSample};
use super::ring::{pcm_ring, PcmConsumer, PcmInputClose, PcmProducer, PcmRingError, PcmSample};
use super::{
    stream_notices::{self, Publisher},
    AudioCallbackFault, AudioOutputNotices, AudioOutputOptions, HardwareOutputFormat, OutputCaptureRestriction, ReportedOutputContentType,
    OutputChannelLayout, OutputContentType, OutputPerformanceMode, OutputPerformancePreference, OutputSharingMode, OutputSharingPreference, OutputSpatialization, PlaybackTimestamp,
};
use core::{
    cell::UnsafeCell,
    ffi::{c_char, c_void, CStr},
    marker::PhantomData,
    num::NonZeroI32,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering},
    time::Duration,
};

#[repr(C)]
struct Stream {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Builder {
    _opaque: [u8; 0],
}
type ReadOutputAttribute = unsafe extern "C" fn(*mut Stream) -> i32;
type DataCallback = unsafe extern "C" fn(*mut Stream, *mut c_void, *mut c_void, i32) -> i32;
type ErrorCallback = unsafe extern "C" fn(*mut Stream, *mut c_void, i32);
#[link(name = "aaudio")]
unsafe extern "C" {
    fn AAudio_createStreamBuilder(out: *mut *mut Builder) -> i32;
    fn AAudioStreamBuilder_delete(builder: *mut Builder) -> i32;
    fn AAudioStreamBuilder_setDeviceId(builder: *mut Builder, id: i32);
    fn AAudioStreamBuilder_setDirection(builder: *mut Builder, value: i32);
    fn AAudioStreamBuilder_setFormat(builder: *mut Builder, value: i32);
    fn AAudioStreamBuilder_setChannelCount(builder: *mut Builder, value: i32);
    fn AAudioStreamBuilder_setBufferCapacityInFrames(builder: *mut Builder, frames: i32);
    fn AAudioStreamBuilder_setFramesPerDataCallback(builder: *mut Builder, frames: i32);
    fn AAudioStreamBuilder_setSampleRate(builder: *mut Builder, value: i32);
    fn AAudioStreamBuilder_setSharingMode(builder: *mut Builder, value: i32);
    fn AAudioStreamBuilder_setPerformanceMode(builder: *mut Builder, value: i32);
    fn AAudioStreamBuilder_setDataCallback(
        builder: *mut Builder,
        callback: Option<DataCallback>,
        data: *mut c_void,
    );
    fn AAudioStreamBuilder_setErrorCallback(
        builder: *mut Builder,
        callback: Option<ErrorCallback>,
        data: *mut c_void,
    );
    fn AAudioStreamBuilder_openStream(builder: *mut Builder, out: *mut *mut Stream) -> i32;
    fn AAudioStream_close(stream: *mut Stream) -> i32;
    fn AAudioStream_requestStart(stream: *mut Stream) -> i32;
    fn AAudioStream_requestPause(stream: *mut Stream) -> i32;
    fn AAudioStream_requestFlush(stream: *mut Stream) -> i32;
    fn AAudioStream_requestStop(stream: *mut Stream) -> i32;
    fn AAudioStream_getState(stream: *mut Stream) -> i32;
    fn AAudioStream_waitForStateChange(
        stream: *mut Stream,
        input: i32,
        next: *mut i32,
        timeout_ns: i64,
    ) -> i32;
    fn AAudioStream_getFormat(stream: *mut Stream) -> i32;
    fn AAudioStream_getChannelCount(stream: *mut Stream) -> i32;
    fn AAudioStream_getSampleRate(stream: *mut Stream) -> i32;
    fn AAudioStream_getDeviceId(stream: *mut Stream) -> i32;
    fn AAudioStream_getDirection(stream: *mut Stream) -> i32;
    fn AAudioStream_getSharingMode(stream: *mut Stream) -> i32;
    fn AAudioStream_getPerformanceMode(stream: *mut Stream) -> i32;
    fn AAudioStream_getFramesPerDataCallback(stream: *mut Stream) -> i32;
    fn AAudioStream_getFramesPerBurst(stream: *mut Stream) -> i32;
    fn AAudioStream_getBufferCapacityInFrames(stream: *mut Stream) -> i32;
    fn AAudioStream_getBufferSizeInFrames(stream: *mut Stream) -> i32;
    fn AAudioStream_setBufferSizeInFrames(stream: *mut Stream, frames: i32) -> i32;
    fn AAudioStream_getXRunCount(stream: *mut Stream) -> i32;
    fn AAudioStream_getFramesWritten(stream: *mut Stream) -> i64;
    fn AAudioStream_getFramesRead(stream: *mut Stream) -> i64;
    fn AAudioStream_getTimestamp(
        stream: *mut Stream,
        clock_id: i32,
        frame_position: *mut i64,
        time_nanoseconds: *mut i64,
    ) -> i32;
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
const OK: i32 = 0;
const ALLOCATE_EFFECT_SESSION: i32 = 0;
const OUTPUT: i32 = 0;
const CONTINUE: i32 = 0;
const STOP: i32 = 1;
const DISCONNECTED: i32 = -899;
const TIMEOUT: i32 = -885;
const INVALID_STATE: i32 = -895;
const CLOCK_MONOTONIC: i32 = 1;
const CLOCK_BOOTTIME: i32 = 7;
#[cfg(target_pointer_width = "64")]
const RTLD_NOW: i32 = 2;
#[cfg(target_pointer_width = "32")]
const RTLD_NOW: i32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioUsage {
    Media,
    VoiceCommunication,
}

/// Usage that the native AAudio stream reports, not a builder intent or a
/// statement about audio focus, routing, playback, or phone service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReportedOutputUsage {
    Unspecified,
    Media,
    VoiceCommunication,
    Other(i32),
}

impl ReportedOutputUsage {
    pub const fn from_ndk(raw: i32) -> Self {
        match raw {
            0 => Self::Unspecified,
            1 => Self::Media,
            2 => Self::VoiceCommunication,
            raw => Self::Other(raw),
        }
    }

    pub const fn as_ndk(self) -> i32 {
        match self {
            Self::Unspecified => 0,
            Self::Media => 1,
            Self::VoiceCommunication => 2,
            Self::Other(raw) => raw,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputConfig {
    /// Exact requested rate unless the app explicitly selects a platform-chosen rate.
    /// The real-time path never resamples.
    pub sample_rate_hz: u32,
    pub channels: usize,
    /// Power-of-two software queue capacity in interleaved frames.
    pub ring_frames: usize,
    pub usage: AudioUsage,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutputFormat {
    pub sample_rate_hz: i32,
    pub channels: i32,
    pub aaudio_format: i32,
    pub frames_per_burst: i32,
    pub buffer_capacity_frames: i32,
    pub sharing_mode: i32,
    pub performance_mode: i32,
}
impl OutputFormat {
    /// Actual sharing mode, which can differ from the builder preference.
    pub const fn negotiated_sharing(self) -> OutputSharingMode {
        OutputSharingMode::from_ndk(self.sharing_mode)
    }

    /// Negotiated performance mode of the opened native stream.
    pub const fn negotiated_performance(self) -> OutputPerformanceMode {
        OutputPerformanceMode::from_ndk(self.performance_mode)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Uninitialized,
    Unknown,
    Open,
    Starting,
    Started,
    Pausing,
    Paused,
    Flushing,
    Flushed,
    Stopping,
    Stopped,
    Closing,
    Closed,
    Disconnected,
    Other(i32),
}
impl PlaybackState {
    fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::Uninitialized,
            1 => Self::Unknown,
            2 => Self::Open,
            3 => Self::Starting,
            4 => Self::Started,
            5 => Self::Pausing,
            6 => Self::Paused,
            7 => Self::Flushing,
            8 => Self::Flushed,
            9 => Self::Stopping,
            10 => Self::Stopped,
            11 => Self::Closing,
            12 => Self::Closed,
            13 => Self::Disconnected,
            n => Self::Other(n),
        }
    }
    fn raw(self) -> i32 {
        match self {
            Self::Uninitialized => 0,
            Self::Unknown => 1,
            Self::Open => 2,
            Self::Starting => 3,
            Self::Started => 4,
            Self::Pausing => 5,
            Self::Paused => 6,
            Self::Flushing => 7,
            Self::Flushed => 8,
            Self::Stopping => 9,
            Self::Stopped => 10,
            Self::Closing => 11,
            Self::Closed => 12,
            Self::Disconnected => 13,
            Self::Other(n) => n,
        }
    }
}
/// AAudio startup status observed by the app-owned control thread.
/// Started does not guarantee sample delivery or onward device routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStartOutcome {
    Started,
    StillStarting,
    NotStarted(PlaybackState),
}
impl PlaybackStartOutcome {
    fn from_state(state: PlaybackState) -> Self {
        match state {
            PlaybackState::Started => Self::Started,
            PlaybackState::Starting => Self::StillStarting,
            other => Self::NotStarted(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AudioError {
    Ring(PcmRingError),
    InvalidConfig,
    /// The device's `libaaudio.so` lacks a call the library needs; `requires`
    /// names it. Every Android 15 device has these, so this means a broken ROM.
    DeviceUnsupported { requires: &'static str },
    OutputContentTypeMismatch { requested: OutputContentType, actual: i32 },
    SpatializationMismatch { requested: OutputSpatialization, actual: i32 },
    InvalidEffectSession(i32),
    NullBuilder,
    NullStream,
    Closed,
    NegotiationMismatch,
    CaptureRestrictionMismatch { requested: OutputCaptureRestriction, actual: i32 },
    DelayOverflow,
    InvalidCallbackBuffer,
    NoticeIo(Option<i32>),
    InvalidPlaybackTimestamp,
    InvalidQueueCounters,
    InvalidOutputDevice,
    OutputDeviceNotConfirmed,
    InvalidHardwareGeometry { sample_rate_hz: i32, channels: i32 },
    Native { operation: &'static str, code: i32 },
}
impl AudioError {
    pub fn is_disconnected(&self) -> bool {
        matches!(
            self,
            Self::Native {
                code: DISCONNECTED,
                ..
            }
        )
    }
}
impl From<PcmRingError> for AudioError {
    fn from(value: PcmRingError) -> Self {
        Self::Ring(value)
    }
}
impl core::fmt::Display for AudioError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Ring(error) => error.fmt(f),
            Self::InvalidConfig => f.write_str("Fix the stream settings: a positive sample rate (8000..=48000 Hz for voice input), a channel layout with the configured channel count, buffer and callback frames no larger than the ring or i32::MAX, Speech content with VoiceCommunication usage, and voice reads of at most one second with a timeout of at most 1 s"),
            Self::DeviceUnsupported { requires } => write!(f, "This device's AAudio lacks {requires}; run on an Android 15 or newer device with a stock system image"),
            Self::OutputContentTypeMismatch { requested, actual } => write!(f, "Android opened the output with content type {actual}, not {requested:?}; open without a content type or accept the one Android chose"),
            Self::SpatializationMismatch { requested, actual } => write!(f, "Android opened the output with spatialization {actual}, not {requested:?}; open without a spatialization behavior or accept the one Android chose"),
            Self::InvalidEffectSession(id) => write!(f, "Android returned audio session {id} instead of a positive ID; open the stream again without effects"),
            Self::NullBuilder => f.write_str("AAudio could not create a stream builder; the audio service is not running, so retry after it restarts"),
            Self::NullStream => f.write_str("AAudio opened no stream; retry, or open with other settings"),
            Self::Closed => f.write_str("This stream is closed; open a new stream"),
            Self::NegotiationMismatch => f.write_str("Android reported a nonpositive stream setting; close the stream and open it again"),
            Self::CaptureRestrictionMismatch { requested, actual } => write!(f, "Android opened the output with capture policy {actual}, not {requested:?}; open without a capture restriction or accept the one Android chose"),
            Self::DelayOverflow => f.write_str("Use a timeout shorter than about 292 years (i64 nanoseconds)"),
            Self::InvalidCallbackBuffer => f.write_str("Android returned more frames than the buffer holds; close the stream and open it again"),
            Self::NoticeIo(errno) => write!(f, "Could not create the stream notice descriptor (errno {errno:?}); close unused descriptors and retry"),
            Self::InvalidPlaybackTimestamp => f.write_str("Android returned a negative playback timestamp; ask again after more audio has played"),
            Self::InvalidQueueCounters => f.write_str("Android's written and read frame counters moved while being read; ask again"),
            Self::InvalidOutputDevice => f.write_str("Android returned an invalid output device ID; open the stream again"),
            Self::OutputDeviceNotConfirmed => f.write_str("Android did not route this stream to the required output device; check that the device is still connected, or open without a required device"),
            Self::InvalidHardwareGeometry { sample_rate_hz, channels } => write!(f, "Android reported {sample_rate_hz} Hz with {channels} channels for the hardware format; ask again after the stream starts"),
            Self::Native { operation, code } if *code == DISCONNECTED => write!(f, "{operation}: the audio device disconnected; close this stream and open a new one"),
            Self::Native { operation, code } => write!(f, "{operation} returned AAudio error {code}; check the stream settings, or close the stream and open it again"),
        }
    }
}
impl std::error::Error for AudioError {}
fn status(operation: &'static str, code: i32) -> Result<(), AudioError> {
    if code == OK {
        Ok(())
    } else {
        Err(AudioError::Native { operation, code })
    }
}
fn timeout_ns(value: Duration) -> Result<i64, AudioError> {
    i64::try_from(value.as_nanos()).map_err(|_| AudioError::DelayOverflow)
}
struct StreamBuilder(NonNull<Builder>);
impl Drop for StreamBuilder {
    fn drop(&mut self) {
        // SAFETY: sole native builder owner; openStream never consumes it.
        unsafe {
            AAudioStreamBuilder_delete(self.0.as_ptr());
        }
    }
}
struct AudioLibrary(NonNull<c_void>);
impl AudioLibrary {
    fn open() -> Option<Self> {
        // SAFETY: fixed standard Android system library.
        NonNull::new(unsafe { dlopen(c"libaaudio.so".as_ptr(), RTLD_NOW) }).map(Self)
    }
    fn symbol(&self, name: &core::ffi::CStr) -> *mut c_void {
        // SAFETY: this handle remains open and the name is NUL-terminated.
        unsafe { dlsym(self.0.as_ptr(), name.as_ptr()) }
    }
}
impl Drop for AudioLibrary {
    fn drop(&mut self) {
        // SAFETY: this owner holds one successful dlopen reference.
        unsafe {
            dlclose(self.0.as_ptr());
        }
    }
}
struct EffectSessionApi {
    _library: AudioLibrary,
    set: unsafe extern "C" fn(*mut Builder, i32),
    get: unsafe extern "C" fn(*mut Stream) -> i32,
}
impl EffectSessionApi {
    fn load() -> Result<Self, AudioError> {
        let library = AudioLibrary::open().ok_or(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setSessionId (Android 9, API 28)" })?;
        let set = library.symbol(c"AAudioStreamBuilder_setSessionId");
        let get = library.symbol(c"AAudioStream_getSessionId");
        if set.is_null() || get.is_null() {
            return Err(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setSessionId (Android 9, API 28)" });
        }
        // SAFETY: fixed public API28 NDK ABI, not caller-chosen symbols.
        // Hold the dlopen reference through both calls below.
        Ok(unsafe {
            Self {
                _library: library,
                set: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Builder, i32)>(
                    set,
                ),
                get: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Stream) -> i32>(
                    get,
                ),
            }
        })
    }
}
struct ChannelLayoutApi {
    _library: AudioLibrary,
    set: unsafe extern "C" fn(*mut Builder, u32),
    get: unsafe extern "C" fn(*mut Stream) -> u32,
}
impl ChannelLayoutApi {
    fn load() -> Result<Self, AudioError> {
        let library = AudioLibrary::open().ok_or(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setChannelMask (Android 12L, API 32)" })?;
        let set = library.symbol(c"AAudioStreamBuilder_setChannelMask");
        let get = library.symbol(c"AAudioStream_getChannelMask");
        if set.is_null() || get.is_null() {
            return Err(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setChannelMask (Android 12L, API 32)" });
        }
        // SAFETY: these exact public API-32 signatures are checked against
        // the NDK headers. Keep the library live through both native calls.
        Ok(unsafe {
            Self {
                _library: library,
                set: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Builder, u32)>(set),
                get: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Stream) -> u32>(get),
            }
        })
    }
}

struct CaptureRestrictionApi {
    _library: AudioLibrary,
    set: unsafe extern "C" fn(*mut Builder, i32),
    get: unsafe extern "C" fn(*mut Stream) -> i32,
}
impl CaptureRestrictionApi {
    fn load() -> Result<Self, AudioError> {
        let library = AudioLibrary::open().ok_or(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setAllowedCapturePolicy (Android 10, API 29)" })?;
        let set = library.symbol(c"AAudioStreamBuilder_setAllowedCapturePolicy");
        let get = library.symbol(c"AAudioStream_getAllowedCapturePolicy");
        if set.is_null() || get.is_null() {
            return Err(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setAllowedCapturePolicy (Android 10, API 29)" });
        }
        // SAFETY: exact public API-29 NDK signatures and a live library.
        Ok(unsafe {
            Self {
                _library: library,
                set: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Builder, i32)>(set),
                get: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Stream) -> i32>(get),
            }
        })
    }
}

struct SpatializationApi {
    _library: AudioLibrary,
    set: unsafe extern "C" fn(*mut Builder, i32),
    get: unsafe extern "C" fn(*mut Stream) -> i32,
}
impl SpatializationApi {
    fn load() -> Result<Self, AudioError> {
        let library = AudioLibrary::open().ok_or(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setSpatializationBehavior (Android 12L, API 32)" })?;
        let set = library.symbol(c"AAudioStreamBuilder_setSpatializationBehavior");
        let get = library.symbol(c"AAudioStream_getSpatializationBehavior");
        if set.is_null() || get.is_null() {
            return Err(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setSpatializationBehavior (Android 12L, API 32)" });
        }
        // SAFETY: exact public API-32 NDK signatures and a live library.
        Ok(unsafe {
            Self {
                _library: library,
                set: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Builder, i32)>(set),
                get: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Stream) -> i32>(get),
            }
        })
    }
}

struct OutputContentTypeApi {
    _library: AudioLibrary,
    set: unsafe extern "C" fn(*mut Builder, i32),
    get: unsafe extern "C" fn(*mut Stream) -> i32,
}
impl OutputContentTypeApi {
    fn load() -> Result<Self, AudioError> {
        let library = AudioLibrary::open().ok_or(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setContentType (Android 9, API 28)" })?;
        let set = library.symbol(c"AAudioStreamBuilder_setContentType");
        let get = library.symbol(c"AAudioStream_getContentType");
        if set.is_null() || get.is_null() {
            return Err(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setContentType (Android 9, API 28)" });
        }
        // SAFETY: exact public API-28 NDK signatures and a live library.
        Ok(unsafe {
            Self {
                _library: library,
                set: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Builder, i32)>(set),
                get: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Stream) -> i32>(get),
            }
        })
    }
}

/// Fixed public API28 setters, without an API28 link-time requirement.
fn voice_usage(builder: NonNull<Builder>) -> Result<(), AudioError> {
    let handle = AudioLibrary::open().ok_or(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setUsage (Android 9, API 28)" })?;
    let usage = handle.symbol(c"AAudioStreamBuilder_setUsage");
    let content = handle.symbol(c"AAudioStreamBuilder_setContentType");
    if usage.is_null() || content.is_null() {
        return Err(AudioError::DeviceUnsupported { requires: "AAudioStreamBuilder_setUsage (Android 9, API 28)" });
    }
    // SAFETY: NDK specifies both exact (builder*, int32_t) -> void
    // signatures; dlsym gives the public function pointer on Android ABI.
    type Setter = unsafe extern "C" fn(*mut Builder, i32);
    let usage: Setter = unsafe { core::mem::transmute(usage) };
    let content: Setter = unsafe { core::mem::transmute(content) };
    unsafe {
        usage(builder.as_ptr(), 2);
        content(builder.as_ptr(), 1);
    } // VOICE_COMMUNICATION / SPEECH
    Ok(())
}
use super::render_gate::{AudioRenderControl, AudioRenderGate, render_gate};

struct CallbackState<T: PcmSample> {
    consumer: UnsafeCell<PcmConsumer<T>>,
    input_close: PcmInputClose<T>,
    gate: Option<AudioRenderGate>,
    fixed_frames: i32,
    channels: usize,
    callbacks: AtomicUsize,
    missing_frames: AtomicUsize,
    invalid_buffer: AtomicBool,
    closing: AtomicBool,
    error: AtomicI32,
    notices: Option<Publisher>,
}
// SAFETY: AAudio documents callbacks on a given stream never run
// simultaneously. Only data_callback mutably touches Consumer; owner and
// error callback access atomics or signal an optional nonblocking eventfd.\n// Owner frees state only after
// successful AAudioStream_close, which deletes native stream resources.
unsafe impl<T: PcmSample> Sync for CallbackState<T> {}

impl<T: PcmSample> CallbackState<T> {
    fn report_invalid_buffer(&self) {
        self.input_close.close();
        // A queue must not retain an old permit after a terminal callback fault.
        if let Some(gate) = &self.gate { gate.detach(); }
        self.invalid_buffer.store(true, Ordering::Release);
        if let Some(publisher) = &self.notices {
            publisher.fault(AudioCallbackFault::InvalidDataBuffer);
        }
    }

    fn report_native_error(&self, error: i32) {
        if error == OK {
            return;
        }
        // Reject fresh old-queue audio before broadcasting the terminal fault.
        self.input_close.close();
        // This only withdraws the local render permit. Stream closure
        // and any explicit rebuild remain on the app's control thread.
        if let Some(gate) = &self.gate { gate.detach(); }
        self.error.store(error, Ordering::Release);
        if let Some(publisher) = &self.notices {
            publisher.fault(AudioCallbackFault::Native(error));
        }
    }

    fn begin_retirement(&self) {
        self.input_close.close();
        self.closing.store(true, Ordering::Release);
        if let Some(gate) = &self.gate { gate.detach(); }
        if let Some(publisher) = &self.notices {
            publisher.retire();
        }
    }
}

unsafe extern "C" fn data_callback<T: PcmSample, const FIXED: bool>(
    _stream: *mut Stream,
    user: *mut c_void,
    data: *mut c_void,
    frames: i32,
) -> i32 {
    let Some(state) = NonNull::new(user.cast::<CallbackState<T>>()) else {
        return STOP;
    };
    // SAFETY: stable boxed state owned until successful native close.
    let state = unsafe { state.as_ref() };
    if state.closing.load(Ordering::Acquire) {
        return STOP;
    }
    if FIXED && frames != state.fixed_frames {
        state.report_invalid_buffer();
        return STOP;
    }
    let valid = usize::try_from(frames)
        .ok()
        .and_then(|n| n.checked_mul(state.channels));
    let Some(samples) = valid.filter(|n| *n <= isize::MAX as usize / core::mem::size_of::<T>())
    else {
        state.report_invalid_buffer();
        return STOP;
    };
    if data.is_null() || !data.cast::<T>().is_aligned() {
        state.report_invalid_buffer();
        return STOP;
    }
    // SAFETY: AAudio callback guarantees a buffer of frames * negotiated
    // channels in the exact negotiated data format. We verify this before
    // starting callback delivery. Only this callback accesses its buffer.
    let out = unsafe { core::slice::from_raw_parts_mut(data.cast::<T>(), samples) };
    // SAFETY: native API guarantees sequential callbacks per stream;
    // consumer not touched by owner thread.
    let consumer = unsafe { &mut *state.consumer.get() };
    if let Some(gate) = &state.gate {
        if !gate.allow(consumer, frames as usize) {
            out.fill(T::ZERO);
            state.callbacks.fetch_add(1, Ordering::Relaxed);
            return CONTINUE;
        }
    }
    match consumer.render(out) {
        Ok(rendered) => {
            state.callbacks.fetch_add(1, Ordering::Relaxed);
            state
                .missing_frames
                .fetch_add(frames as usize - rendered, Ordering::Relaxed);
            CONTINUE
        }
        Err(_) => {
            out.fill(T::ZERO);
            state.report_invalid_buffer();
            STOP
        }
    }
}
unsafe extern "C" fn error_callback<T: PcmSample>(
    _stream: *mut Stream,
    user: *mut c_void,
    error: i32,
) {
    if let Some(state) = NonNull::new(user.cast::<CallbackState<T>>()) {
        // SAFETY: same stable native callback context. No close, allocation,
        // lock, log or retry on native audio/error thread.
        let state = unsafe { state.as_ref() };
        state.report_native_error(error);
    }
}
/// Native counters are platform snapshots; software counters wrap at usize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackStats {
    pub callbacks: usize,
    pub missing_frames: usize,
    pub hardware_xruns: i32,
    pub frames_written: i64,
    pub frames_read: i64,
    pub buffer_size_frames: i32,
}
/// Outcome of one explicit control-thread observation. This is not a
/// latency measurement, and a native buffer may clamp the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferTune {
    Inactive,
    CounterUnavailable { native_value: i32 },
    Baseline,
    NoNewXRun,
    AtLimit,
    RequestCompleted { requested: u32, actual: u32 },
}

/// A growth-only controller for one app-owned output stream. Holding the
/// exclusive borrow prevents changing app stream state concurrently.
pub struct OutputBufferTuner<'stream, T: PcmSample> {
    stream: &'stream mut AudioOutputStream<T>,
    max_request: core::num::NonZeroU32,
    history: super::buffer_growth::XRunHistory,
}

impl<T: PcmSample> OutputBufferTuner<'_, T> {
    /// Grow by up to one negotiated burst for each increase observed in
    /// the device xrun counter. No automatic scheduling, waits or work on
    /// the real-time callback. Do not use software-ring misses as xruns.
    pub fn tune_once(&mut self) -> Result<BufferTune, AudioError> {
        use super::buffer_growth::{next_request, CounterChange};
        let stream = &mut self.stream;
        if let Some(error) = stream.callback_error() {
            return Err(error);
        }
        if stream.state()? != PlaybackState::Started {
            self.history.reset();
            return Ok(BufferTune::Inactive);
        }
        let raw = stream.pointer()?.as_ptr();
        // SAFETY: the guard keeps the stream live and exclusive on its
        // control thread, outside the native real-time callback.
        let count = unsafe { AAudioStream_getXRunCount(raw) };
        let Ok(count) = u32::try_from(count) else {
            self.history.reset();
            return Ok(BufferTune::CounterUnavailable {
                native_value: count,
            });
        };
        match self.history.observe(count) {
            CounterChange::Baseline => return Ok(BufferTune::Baseline),
            CounterChange::Unchanged => return Ok(BufferTune::NoNewXRun),
            CounterChange::Advanced => {}
        }
        let positive = |value| {
            u32::try_from(value)
                .ok()
                .and_then(core::num::NonZeroU32::new)
                .ok_or(AudioError::NegotiationMismatch)
        };
        let (current, burst, capacity) = unsafe {
            (
                positive(AAudioStream_getBufferSizeInFrames(raw))?,
                positive(AAudioStream_getFramesPerBurst(raw))?,
                positive(AAudioStream_getBufferCapacityInFrames(raw))?,
            )
        };
        let Some(request) = next_request(current, burst, capacity, self.max_request) else {
            return Ok(BufferTune::AtLimit);
        };
        // Record the observed xrun before requesting native change. A failed
        // or clamped request isn't retried for the same observation.
        let actual = stream.set_buffer_size_frames(request.get())?;
        Ok(BufferTune::RequestCompleted {
            requested: request.get(),
            actual,
        })
    }
}

/// Owning stream controller, confined to one Rust control thread. The separate
/// PcmProducer can move to another app-owned thread; the native audio callback
/// consumes without JNI or locks. No capture or recording path.
pub struct AudioOutputStream<T: PcmSample> {
    stream: Option<NonNull<Stream>>,
    callback: Option<super::callback_allocation::CallbackAllocation<CallbackState<T>>>,
    format: OutputFormat,
    effect_session: Option<NonZeroI32>,
    layout: Option<OutputChannelLayout>,
    capture_restriction: Option<OutputCaptureRestriction>,
    spatialization: Option<OutputSpatialization>,
    content_type: Option<OutputContentType>,
    native_buffer_capacity_request: Option<core::num::NonZeroU32>,
    required_output_device: Option<OutputDeviceId>,
}

/// ID of a session newly allocated to this app-owned output stream.
/// It borrows the owning stream and does not enable an effect by itself.
pub struct OutputEffectSession<'stream> {
    id: NonZeroI32,
    _stream: PhantomData<&'stream ()>,
}
impl OutputEffectSession<'_> {
    /// For interoperability with Android AudioEffect. Do not cache or use
    /// this integer after the stream begins release.
    pub fn as_android_id(&self) -> i32 {
        self.id.get()
    }
}

/// Result of an explicit two-phase native output shutdown.
pub enum OutputResourceRelease<T: PcmSample> {
    /// No API 30 release symbol. The original stream is unmodified.
    Unsupported(AudioOutputStream<T>),
    /// Native release succeeded, but the stream still needs final close.
    Released(ReleasedAudioOutput<T>),
}

/// Query/close-only owner after native AAudio release. Legacy output may
/// still have callbacks in flight, so this type retains their context until
/// final native close. It does not expose restarting or buffer configuration.
pub struct ReleasedAudioOutput<T: PcmSample>(AudioOutputStream<T>);

impl<T: PcmSample> ReleasedAudioOutput<T> {
    pub fn state(&self) -> Result<PlaybackState, AudioError> {
        self.0.state()
    }

    pub fn format(&self) -> OutputFormat {
        self.0.format()
    }

    pub fn close(self) -> Result<(), AudioError> {
        self.0.close()
    }
}

impl<T: PcmSample> AudioOutputStream<T> {
    fn pointer(&self) -> Result<NonNull<Stream>, AudioError> {
        self.stream.ok_or(AudioError::Closed)
    }
    pub fn format(&self) -> OutputFormat {
        self.format
    }
    /// Exact native app PCM layout requested and verified at open time.
    /// None indicates count-only configuration; this is not the active
    /// physical speaker arrangement or a guarantee of downstream spatialization.
    pub fn channel_layout(&self) -> Option<OutputChannelLayout> {
        self.layout
    }

    /// Restriction this stream reported at open, when explicitly requested.
    /// Not an observation of app-global policy or any actual capture.
    pub fn capture_restriction(&self) -> Option<OutputCaptureRestriction> {
        self.capture_restriction
    }

    /// The exact explicit per-stream policy confirmed at open, if requested.
    /// This does not report whether spatialization hardware is active.
    pub fn spatialization(&self) -> Option<OutputSpatialization> {
        self.spatialization
    }

    /// The exact explicit content metadata confirmed at open, if requested.
    pub fn content_type(&self) -> Option<OutputContentType> {
        self.content_type
    }

    /// Native capacity requested at open, in frames. This is not the actual
    /// device capacity or a latency measurement. Use format() for the result.
    /// Read this stream's current reported output. Android can reroute or
    /// disconnect an existing stream later; do not cache the result as policy.
    pub fn output_device_status(&self) -> Result<OutputDeviceStatus, AudioError> {
        let stream = self.pointer()?;
        let id = unsafe { AAudioStream_getDeviceId(stream.as_ptr()) };
        classify_device(self.required_output_device, id).map_err(|()| AudioError::InvalidOutputDevice)
    }

    fn check_required_output_device(&self) -> Result<(), AudioError> {
        if self.required_output_device.is_some()
            && !matches!(self.output_device_status()?, OutputDeviceStatus::Confirmed(_))
        {
            return Err(AudioError::OutputDeviceNotConfirmed);
        }
        Ok(())
    }

    /// Report how this app-owned native stream is tagged.
    /// `None` means the getter is unavailable, not an untagged stream;
    /// Android's explicit unspecified value is returned separately.
    /// This is a control-thread observation; it does not change policy or start playback.
    pub fn reported_usage(&self) -> Result<Option<ReportedOutputUsage>, AudioError> {
        static API: std::sync::OnceLock<Option<ReadOutputAttribute>> = std::sync::OnceLock::new();
        self.read_attribute(c"AAudioStream_getUsage", &API)
            .map(|value| value.map(ReportedOutputUsage::from_ndk))
    }

    /// Read the exact content type reported by AAudio, including
    /// default or implicit voice attributes when no explicit application
    /// override was supplied. This does not start or reroute playback.
    /// None means the symbol is unavailable, not that Android returned zero.
    pub fn reported_content_type(&self) -> Result<Option<ReportedOutputContentType>, AudioError> {
        static API: std::sync::OnceLock<Option<ReadOutputAttribute>> = std::sync::OnceLock::new();
        self.read_attribute(c"AAudioStream_getContentType", &API)
            .map(|value| value.map(ReportedOutputContentType::from_ndk))
    }

    fn read_attribute(
        &self,
        getter: &'static CStr,
        cache: &std::sync::OnceLock<Option<ReadOutputAttribute>>,
    ) -> Result<Option<i32>, AudioError> {
        let stream = self.pointer()?;
        let resolved = cache.get_or_init(|| {
            let symbol = crate::native::lookup_native_symbol(c"libaaudio.so", getter)?;
            // SAFETY: the private call sites supply exact public int32
            // stream attribute getters. The symbol loader retains libaaudio.
            Some(unsafe { core::mem::transmute::<*mut c_void, ReadOutputAttribute>(symbol.as_ptr()) })
        });
        // SAFETY: this stream is still owned during the non-mutating query.
        Ok(resolved.map(|get| unsafe { get(stream.as_ptr()) }))
    }

    /// AAudio's negotiated fixed callback size, or None if sizes can vary.
    /// This is not the device's native burst size.
    pub fn callback_frames(&self) -> Result<Option<core::num::NonZeroU32>, AudioError> {
        let stream = self.pointer()?;
        let frames = unsafe { AAudioStream_getFramesPerDataCallback(stream.as_ptr()) };
        let frames = u32::try_from(frames).map_err(|_| AudioError::NegotiationMismatch)?;
        Ok(core::num::NonZeroU32::new(frames))
    }

    pub fn native_buffer_capacity_request(&self) -> Option<core::num::NonZeroU32> {
        self.native_buffer_capacity_request
    }

    /// The app-local effects session, only if requested when opening.
    pub fn effect_session(&self) -> Option<OutputEffectSession<'_>> {
        self.effect_session.map(|id| OutputEffectSession {
            id,
            _stream: PhantomData,
        })
    }

    /// Query native hardware geometry separately from app PCM.
    ///
    /// `None` means the required public symbols are not available together.
    /// Values describe what AAudio reports for this stream, not latency,
    /// routing identity, or a guarantee about current physical output.
    /// Call from the owner/control thread, never the real-time callback.
    pub fn hardware_format(&self) -> Result<Option<HardwareOutputFormat>, AudioError> {
        let stream = self.pointer()?;
        let Some(library) = AudioLibrary::open() else {
            return Ok(None);
        };
        let rate = library.symbol(c"AAudioStream_getHardwareSampleRate");
        let channels = library.symbol(c"AAudioStream_getHardwareChannelCount");
        let format = library.symbol(c"AAudioStream_getHardwareFormat");
        if rate.is_null() || channels.is_null() || format.is_null() {
            return Ok(None);
        }
        type Read = unsafe extern "C" fn(*mut Stream) -> i32;
        // SAFETY: all three exact signatures are checked against NDK headers.
        // The library is open through the calls, and the borrowed stream
        // cannot be closed by Rust while these non-mutating queries run.
        let (sample_rate_hz, channels, format) = unsafe {
            let rate: Read = core::mem::transmute(rate);
            let channels: Read = core::mem::transmute(channels);
            let format: Read = core::mem::transmute(format);
            (
                rate(stream.as_ptr()),
                channels(stream.as_ptr()),
                format(stream.as_ptr()),
            )
        };
        HardwareOutputFormat::from_native(sample_rate_hz, channels, format)
            .map(Some)
            .ok_or(AudioError::InvalidHardwareGeometry {
                sample_rate_hz,
                channels,
            })
    }
    pub fn callback_error(&self) -> Option<AudioError> {
        let state = self.callback.as_ref()?;
        if state.invalid_buffer.load(Ordering::Acquire) {
            return Some(AudioError::InvalidCallbackBuffer);
        }
        let code = state.error.load(Ordering::Acquire);
        (code != 0).then_some(AudioError::Native {
            operation: "AAudio error callback",
            code,
        })
    }
    fn control(
        &mut self,
        operation: &'static str,
        call: unsafe extern "C" fn(*mut Stream) -> i32,
    ) -> Result<(), AudioError> {
        let stream = self.pointer()?;
        // SAFETY: stream owner serializes control operations and never
        // exposes pointer. No control call from native data callback.
        status(operation, unsafe { call(stream.as_ptr()) })
    }
    pub fn request_start(&mut self) -> Result<(), AudioError> {
        self.check_required_output_device()?;
        if let Some(error) = self.callback_error() {
            return Err(error);
        }
        self.control("AAudioStream_requestStart", AAudioStream_requestStart)
    }
    /// Observe the result of a preceding `request_start` on the serialized
    /// control thread. A zero timeout checks state without waiting. This
    /// never requests another transition or runs on the audio callback.
    /// AAudio can leave Starting for reasons other than successful startup;
    /// expose those states to the app instead of reporting playback ready.
    pub fn wait_for_start(&mut self, timeout: Duration) -> Result<PlaybackStartOutcome, AudioError> {
        if let Some(error) = self.callback_error() {
            return Err(error);
        }
        let state = match self.state()? {
            PlaybackState::Starting if !timeout.is_zero() => {
                match self.wait_state_change(PlaybackState::Starting, timeout) {
                    Ok(state) => state,
                    Err(AudioError::Native { code: TIMEOUT, .. }) => self.state()?,
                    Err(error) => return Err(self.callback_error().unwrap_or(error)),
                }
            }
            state => state,
        };
        if let Some(error) = self.callback_error() {
            return Err(error);
        }
        Ok(PlaybackStartOutcome::from_state(state))
    }
    pub fn request_pause(&mut self) -> Result<(), AudioError> {
        self.control("AAudioStream_requestPause", AAudioStream_requestPause)
    }
    /// Flush the native hardware queue only. This neither requests nor
    /// acknowledges a software discard. Producers can separately use
    /// `PcmProducer::request_discard_queued`; it affects subsequent renders,
    /// not audio already handed to this native stream.
    pub fn request_flush(&mut self) -> Result<(), AudioError> {
        self.control("AAudioStream_requestFlush", AAudioStream_requestFlush)
    }
    pub fn request_stop(&mut self) -> Result<(), AudioError> {
        self.control("AAudioStream_requestStop", AAudioStream_requestStop)
    }
    pub fn state(&self) -> Result<PlaybackState, AudioError> {
        let stream = self.pointer()?;
        Ok(PlaybackState::from_raw(unsafe {
            AAudioStream_getState(stream.as_ptr())
        }))
    }
    /// Wait for a state different from the supplied state, bounded by timeout.
    /// Does not assert completion of any particular async lifecycle request.
    pub fn wait_state_change(
        &mut self,
        previous: PlaybackState,
        timeout: Duration,
    ) -> Result<PlaybackState, AudioError> {
        let stream = self.pointer()?;
        let mut next = previous.raw();
        status("AAudioStream_waitForStateChange", unsafe {
            AAudioStream_waitForStateChange(
                stream.as_ptr(),
                previous.raw(),
                &mut next,
                timeout_ns(timeout)?,
            )
        })?;
        Ok(PlaybackState::from_raw(next))
    }
    /// Borrow this stream for opt-in buffer growth. The app controls how
    /// often to poll and the maximum requested size. Drop the guard to
    /// resume calling start/pause/flush/stop through the stream owner.
    pub fn buffer_tuner(&mut self, max_request: core::num::NonZeroU32) -> OutputBufferTuner<'_, T> {
        OutputBufferTuner {
            stream: self,
            max_request,
            history: super::buffer_growth::XRunHistory::default(),
        }
    }
    pub fn set_buffer_size_frames(&mut self, requested: u32) -> Result<u32, AudioError> {
        if requested == 0 || requested > i32::MAX as u32 {
            return Err(AudioError::InvalidConfig);
        }
        let stream = self.pointer()?;
        let result =
            unsafe { AAudioStream_setBufferSizeInFrames(stream.as_ptr(), requested as i32) };
        u32::try_from(result).map_err(|_| AudioError::Native {
            operation: "AAudioStream_setBufferSizeInFrames",
            code: result,
        })
    }
    /// Query the output device timeline on the stream's control thread.
    /// `None` means Android has not published a timestamp in the current
    /// state (including asynchronous startup); other native errors are kept.
    /// Never call from a real-time audio callback. The same clock as native
    /// monotonic frame and timer deadlines is used; it excludes suspend.
    pub fn playback_timestamp(&self) -> Result<Option<PlaybackTimestamp>, AudioError> {
        Ok(self.playback_timestamp_in(PlaybackClock::Monotonic)?.and_then(ClockedPlaybackTimestamp::as_monotonic))
    }

    /// Request one AAudio frame-position sample in a specific native
    /// elapsed clock. BOOTTIME includes suspend and must not be
    /// reinterpreted as the monotonic media clock.
    pub fn playback_timestamp_in(
        &self,
        clock: PlaybackClock,
    ) -> Result<Option<ClockedPlaybackTimestamp>, AudioError> {
        let stream = self.pointer()?;
        let clock_id = match clock {
            PlaybackClock::Monotonic => CLOCK_MONOTONIC,
            PlaybackClock::BootTime => CLOCK_BOOTTIME,
        };
        let mut frame = -1;
        let mut nanos = -1;
        // SAFETY: same live app-owned stream, fixed supported clock ID,
        // and valid writable out-parameters read only on success.
        let result = unsafe {
            AAudioStream_getTimestamp(stream.as_ptr(), clock_id, &mut frame, &mut nanos)
        };
        if result == INVALID_STATE {
            return Ok(None);
        }
        status("AAudioStream_getTimestamp", result)?;
        Ok(Some(ClockedPlaybackTimestamp {
            frame_position: u64::try_from(frame)
                .map_err(|_| AudioError::InvalidPlaybackTimestamp)?,
            elapsed_nanos: u64::try_from(nanos)
                .map_err(|_| AudioError::InvalidPlaybackTimestamp)?,
            clock,
        }))
    }

    /// Read native queue counters in producer-reader-producer order,
    /// independently of the application's software ring.
    pub fn sample_native_queue(&self) -> Result<PlaybackQueueSample, AudioError> {
        let stream = self.pointer()?;
        let raw = stream.as_ptr();
        // SAFETY: same live, app-owned stream for the whole sample. These
        // are public nonblocking frame-position queries, not RT callbacks.
        let before = unsafe { AAudioStream_getFramesWritten(raw) };
        let read = unsafe { AAudioStream_getFramesRead(raw) };
        let after = unsafe { AAudioStream_getFramesWritten(raw) };
        PlaybackQueueSample::checked(before, read, after).ok_or(AudioError::InvalidQueueCounters)
    }

    pub fn stats(&self) -> Result<PlaybackStats, AudioError> {
        let stream = self.pointer()?;
        let state = self.callback.as_ref().ok_or(AudioError::Closed)?;
        let raw = stream.as_ptr();
        // SAFETY: owner has live stream; documented non-blocking query methods.
        Ok(unsafe {
            PlaybackStats {
                callbacks: state.callbacks.load(Ordering::Relaxed),
                missing_frames: state.missing_frames.load(Ordering::Relaxed),
                hardware_xruns: AAudioStream_getXRunCount(raw),
                frames_written: AAudioStream_getFramesWritten(raw),
                frames_read: AAudioStream_getFramesRead(raw),
                buffer_size_frames: AAudioStream_getBufferSizeInFrames(raw),
            }
        })
    }
    /// Begin native resource release without destroying the
    /// stream object. The returned owner is query/close-only, on the same
    /// control thread. This may block and is never a callback operation.
    ///
    /// A native error consumes the stream and attempts final close via Drop
    /// rather than assuming the partially released stream can be reused.
    pub fn release_resources(self) -> Result<OutputResourceRelease<T>, AudioError> {
        let Some(library) = AudioLibrary::open() else {
            return Ok(OutputResourceRelease::Unsupported(self));
        };
        let release = library.symbol(c"AAudioStream_release");
        if release.is_null() {
            return Ok(OutputResourceRelease::Unsupported(self));
        }
        let stream = self.pointer()?;
        if let Some(state) = &self.callback {
            state.begin_retirement();
        }
        // SAFETY: the fixed public symbol has the NDK ABI below, library
        // and sole stream owner remain live through the call, and the native
        // callback context is not freed here even on native success.
        type Release = unsafe extern "C" fn(*mut Stream) -> i32;
        let release: Release = unsafe { core::mem::transmute(release) };
        status("AAudioStream_release", unsafe { release(stream.as_ptr()) })?;
        Ok(OutputResourceRelease::Released(ReleasedAudioOutput(self)))
    }

    pub fn close(mut self) -> Result<(), AudioError> {
        self.release()
    }
    fn release(&mut self) -> Result<(), AudioError> {
        let Some(stream) = self.stream.take() else {
            return Ok(());
        };
        if let Some(state) = &self.callback {
            state.begin_retirement();
        }
        // SAFETY: sole owner; callback receives STOP signal and native close
        // releases stream resources. No simultaneous app control/I/O calls.
        let code = unsafe { AAudioStream_close(stream.as_ptr()) };
        if code == OK {
            self.callback.take();
        } else if let Some(state) = self.callback.take() {
            // Never free a callback context if native close could have failed.
            // Preserve memory safety over guessing whether native retained it.
            core::mem::forget(state);
        }
        status("AAudioStream_close", code)
    }
}
impl<T: PcmSample> Drop for AudioOutputStream<T> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
/// Open a shared, low-latency-requested output stream and its preallocated
/// SPSC producer. This never starts playback; the app chooses when to start
/// after its own explicit media/call audio lifecycle and focus handling.
/// Voice usage is required for voice config (API28 public setters), not
/// silently replaced by media usage. Android chooses the actual device and
/// performance mode. No microphone input or capture is involved.
pub fn open_output<T: PcmSample>(
    config: OutputConfig,
) -> Result<(PcmProducer<T>, AudioOutputStream<T>), AudioError> {
    open_output_inner(config, OpenExtensions::default())
}

/// Open an output with a newly allocated app audio effect session.
/// This is explicit because Android can change the stream's performance
/// mode or latency when a session is allocated. It never starts playback
/// or attaches an effect, and does not accept an arbitrary session ID.
pub fn open_output_with_effect_session<T: PcmSample>(
    config: OutputConfig,
) -> Result<(PcmProducer<T>, AudioOutputStream<T>), AudioError> {
    open_output_inner(config, OpenExtensions {
        effects: Some(EffectSessionApi::load()?),
        ..OpenExtensions::default()
    })
}

/// Open ordinary app-owned output with optional pollable error/retirement
/// notices. The normal PCM callback does not write to the descriptor.
/// This does not start playback or arrange any automatic recovery.
pub fn open_output_with_notices<T: PcmSample>(
    config: OutputConfig,
) -> Result<(PcmProducer<T>, AudioOutputStream<T>, AudioOutputNotices), AudioError> {
    let (publisher, notices) = stream_notices::channel()
        .map_err(|error| AudioError::NoticeIo(error.raw_os_error()))?;
    let (producer, stream) = open_output_inner(config, OpenExtensions {
        notices: Some(publisher),
        ..OpenExtensions::default()
    })?;
    Ok((producer, stream, notices))
}

/// Open an app-owned stream with an explicit Android positional PCM mask.
/// Requires the API 32 setter and getter. Fails if the mask's capacity
/// disagrees with config.channels or if Android negotiates a different mask.
pub fn open_output_with_channel_layout<T: PcmSample>(
    config: OutputConfig,
    layout: OutputChannelLayout,
) -> Result<(PcmProducer<T>, AudioOutputStream<T>), AudioError> {
    if config.channels != layout.channels() {
        return Err(AudioError::InvalidConfig);
    }
    open_output_inner(config, OpenExtensions {
        layout: Some((layout, ChannelLayoutApi::load()?)),
        ..OpenExtensions::default()
    })
}

/// Open app-owned output with an explicit playback-capture opt-out.
/// Requires both API 29 symbols; rejects a weaker or unrecognized policy.
/// Does not start playback or recording and does not change global policy.
pub fn open_output_with_capture_restriction<T: PcmSample>(
    config: OutputConfig,
    restriction: OutputCaptureRestriction,
) -> Result<(PcmProducer<T>, AudioOutputStream<T>), AudioError> {
    open_output_inner(config, OpenExtensions {
        capture_restriction: Some((restriction, CaptureRestrictionApi::load()?)),
        ..OpenExtensions::default()
    })
}

/// Own the opened output stream, its PCM producer and optional Looper
/// control notices. Creation never issues an AAudio start request.
pub struct OpenedAudioOutput<T: PcmSample> {
    pub producer: PcmProducer<T>,
    pub stream: AudioOutputStream<T>,
    pub notices: Option<AudioOutputNotices>,
}

/// Compose explicit app AAudio options without silently dropping any of
/// them. Unsupported requested options fail before playback can start.
/// Android may still reject the combined device configuration.
pub fn open_output_with_options<T: PcmSample>(
    config: OutputConfig,
    options: AudioOutputOptions,
) -> Result<OpenedAudioOutput<T>, AudioError> {
    open_output_options_inner(config, options, None)
}

/// Open a gated output initially emitting silence, with its control handle.
/// This never starts a stream, requests focus, or modifies Android routing.
pub fn open_gated_output_with_options<T: PcmSample>(
    config: OutputConfig,
    options: AudioOutputOptions,
) -> Result<(OpenedAudioOutput<T>, AudioRenderControl), AudioError> {
    let (control, gate) = render_gate();
    let opened = open_output_options_inner(config, options, Some(gate))?;
    Ok((opened, control))
}

fn open_output_options_inner<T: PcmSample>(
    config: OutputConfig,
    options: AudioOutputOptions,
    gate: Option<AudioRenderGate>,
) -> Result<OpenedAudioOutput<T>, AudioError> {
    if options.native_buffer_capacity.is_some_and(|n| n.get() > i32::MAX as u32)
        || options.channel_layout.is_some_and(|layout| layout.channels() != config.channels)
    {
        return Err(AudioError::InvalidConfig);
    }
    let layout = options.channel_layout
        .map(|layout| ChannelLayoutApi::load().map(|api| (layout, api)))
        .transpose()?;
    let capture_restriction = options.capture_restriction
        .map(|restriction| CaptureRestrictionApi::load().map(|api| (restriction, api)))
        .transpose()?;
    let spatialization = options.spatialization
        .map(|behavior| SpatializationApi::load().map(|api| (behavior, api)))
        .transpose()?;
    if config.usage == AudioUsage::VoiceCommunication
        && options.content_type.is_some_and(|content| content != OutputContentType::Speech)
    {
        return Err(AudioError::InvalidConfig);
    }
    let content_type = options.content_type
        .map(|content| OutputContentTypeApi::load().map(|api| (content, api)))
        .transpose()?;
    let effects = options.allocate_effect_session.then(EffectSessionApi::load).transpose()?;
    let (publisher, notices) = if options.notices {
        let (send, receive) = stream_notices::channel()
            .map_err(|error| AudioError::NoticeIo(error.raw_os_error()))?;
        (Some(send), Some(receive))
    } else {
        (None, None)
    };
    let (producer, stream) = open_output_inner(config, OpenExtensions {
        effects,
        gate,
        notices: publisher,
        layout,
        capture_restriction,
        spatialization,
        content_type,
        native_buffer_capacity: options.native_buffer_capacity,
        fixed_callback_frames: options.fixed_callback_frames,
        required_output_device: options.required_output_device,
        performance: options.performance,
        sharing: options.sharing,
        platform_sample_rate: options.platform_sample_rate,
    })?;
    Ok(OpenedAudioOutput { producer, stream, notices })
}

#[derive(Default)]
struct OpenExtensions {
    gate: Option<AudioRenderGate>,
    effects: Option<EffectSessionApi>,
    notices: Option<Publisher>,
    layout: Option<(OutputChannelLayout, ChannelLayoutApi)>,
    capture_restriction: Option<(OutputCaptureRestriction, CaptureRestrictionApi)>,
    spatialization: Option<(OutputSpatialization, SpatializationApi)>,
    content_type: Option<(OutputContentType, OutputContentTypeApi)>,
    native_buffer_capacity: Option<core::num::NonZeroU32>,
    fixed_callback_frames: Option<core::num::NonZeroU32>,
    required_output_device: Option<OutputDeviceId>,
    performance: OutputPerformancePreference,
    sharing: OutputSharingPreference,
    platform_sample_rate: bool,
}
fn open_output_inner<T: PcmSample>(
    config: OutputConfig,
    extensions: OpenExtensions,
) -> Result<(PcmProducer<T>, AudioOutputStream<T>), AudioError> {
    let OpenExtensions {
        effects: effect_api, gate, notices, layout, capture_restriction, spatialization, content_type, native_buffer_capacity, fixed_callback_frames, required_output_device, performance, sharing, platform_sample_rate,
    } = extensions;
    let fixed_frames = fixed_callback_frames
        .map(|frames| {
            if frames.get() as usize > config.ring_frames {
                return Err(AudioError::InvalidConfig);
            }
            i32::try_from(frames.get()).map_err(|_| AudioError::InvalidConfig)
        })
        .transpose()?;
    let requested_capacity = native_buffer_capacity
        .map(|frames| i32::try_from(frames.get()).map_err(|_| AudioError::InvalidConfig))
        .transpose()?;
    let requested_rate = if platform_sample_rate {
        None
    } else {
        let rate = i32::try_from(config.sample_rate_hz)
            .ok().filter(|&rate| rate > 0).ok_or(AudioError::InvalidConfig)?;
        Some(rate)
    };
    let (producer, consumer) = pcm_ring::<T>(config.ring_frames, config.channels)?;
    // Own the raw allocation before creating the later-dropping builder.
    // Moving the stream owner does not move a Box after exposing its pointer.
    let callback = super::callback_allocation::CallbackAllocation::new(CallbackState {
        consumer: UnsafeCell::new(consumer),
        input_close: producer.input_close_handle(),
        gate,
        fixed_frames: fixed_frames.unwrap_or(0),
        channels: config.channels,
        callbacks: AtomicUsize::new(0),
        missing_frames: AtomicUsize::new(0),
        invalid_buffer: AtomicBool::new(false),
        closing: AtomicBool::new(false),
        error: AtomicI32::new(0),
        notices,
    });
    let mut builder = ptr::null_mut();
    // SAFETY: valid writable native builder out pointer.
    status("AAudio_createStreamBuilder", unsafe {
        AAudio_createStreamBuilder(&mut builder)
    })?;
    let builder = StreamBuilder(NonNull::new(builder).ok_or(AudioError::NullBuilder)?);
    let ptr = builder.0.as_ptr();
    // SAFETY: exact public NDK builder declarations with validated config.
    unsafe {
        AAudioStreamBuilder_setDirection(ptr, OUTPUT);
        if let Some(device) = required_output_device {
            AAudioStreamBuilder_setDeviceId(ptr, device.android_id());
        }
        AAudioStreamBuilder_setFormat(ptr, T::FORMAT);
        if let Some((layout, api)) = &layout {
            // Do not set both int channels and a mask: the last setter wins.
            (api.set)(ptr, layout.mask());
        } else {
            AAudioStreamBuilder_setChannelCount(ptr, config.channels as i32);
        }
        if let Some(rate) = requested_rate {
            AAudioStreamBuilder_setSampleRate(ptr, rate);
        }
        if let Some(frames) = fixed_frames {
            AAudioStreamBuilder_setFramesPerDataCallback(ptr, frames);
        }
        if let Some(frames) = requested_capacity {
            AAudioStreamBuilder_setBufferCapacityInFrames(ptr, frames);
        }
        AAudioStreamBuilder_setSharingMode(ptr, sharing as i32);
        AAudioStreamBuilder_setPerformanceMode(ptr, performance as i32);
    }
    if config.usage == AudioUsage::VoiceCommunication {
        voice_usage(builder.0)?;
    } else if let Some((content, api)) = &content_type {
        // SAFETY: exact public API-28 setter on the unopened app builder.
        unsafe { (api.set)(ptr, *content as i32) };
    }
    if let Some(api) = &effect_api {
        // SAFETY: this builder is exclusively owned and not yet opened.
        unsafe { (api.set)(ptr, ALLOCATE_EFFECT_SESSION) };
    }
    if let Some((restriction, api)) = &capture_restriction {
        // SAFETY: matching setter on the exclusive unopened builder.
        unsafe { (api.set)(ptr, restriction.raw()) };
    }
    if let Some((behavior, api)) = &spatialization {
        // SAFETY: one unopened builder and a live matching API-32 symbol.
        unsafe { (api.set)(ptr, *behavior as i32) };
    }
    // Use the pointer returned by Box::into_raw directly, without deriving
    // one from a mutable Box borrow or later recreating Box while native owns
    // the callback address. Builder drops first on an unsuccessful open.
    let user = callback.as_user_data();
    unsafe {
        let callback = if fixed_frames.is_some() {
            data_callback::<T, true>
        } else {
            data_callback::<T, false>
        };
        AAudioStreamBuilder_setDataCallback(ptr, Some(callback), user);
        AAudioStreamBuilder_setErrorCallback(ptr, Some(error_callback::<T>), user);
    }
    let mut out = ptr::null_mut();
    status("AAudioStreamBuilder_openStream", unsafe {
        AAudioStreamBuilder_openStream(ptr, &mut out)
    })?;
    let stream = NonNull::new(out).ok_or(AudioError::NullStream)?;
    let raw = stream.as_ptr();
    // SAFETY: stream is live but not started; read negotiated values before any PCM callbacks.
    let format = unsafe {
        OutputFormat {
            sample_rate_hz: AAudioStream_getSampleRate(raw),
            channels: AAudioStream_getChannelCount(raw),
            aaudio_format: AAudioStream_getFormat(raw),
            frames_per_burst: AAudioStream_getFramesPerBurst(raw),
            buffer_capacity_frames: AAudioStream_getBufferCapacityInFrames(raw),
            sharing_mode: AAudioStream_getSharingMode(raw),
            performance_mode: AAudioStream_getPerformanceMode(raw),
        }
    };
    let mut owned = AudioOutputStream {
        stream: Some(stream),
        callback: Some(callback),
        format,
        effect_session: None,
        layout: None,
        capture_restriction: None,
        spatialization: None,
        content_type: None,
        native_buffer_capacity_request: native_buffer_capacity,
        required_output_device,
    };
    if owned.format.sample_rate_hz <= 0
        || requested_rate.is_some_and(|rate| rate != owned.format.sample_rate_hz)
        || owned.format.channels != config.channels as i32
        || owned.format.aaudio_format != T::FORMAT
        || unsafe { AAudioStream_getDirection(raw) } != OUTPUT
        || !sharing.accepts(owned.format.negotiated_sharing())
        || (requested_capacity.is_some() && owned.format.buffer_capacity_frames <= 0)
        || fixed_frames.is_some_and(|expected| unsafe { AAudioStream_getFramesPerDataCallback(raw) } != expected)
    {
        return Err(AudioError::NegotiationMismatch);
    }
    owned.check_required_output_device()?;
    if let Some((requested, api)) = layout {
        // SAFETY: exact public getter and live stream. An error closes the
        // constructed owner before any PCM callback can start.
        if unsafe { (api.get)(raw) } != requested.mask() {
            return Err(AudioError::NegotiationMismatch);
        }
        owned.layout = Some(requested);
    }
    if let Some((requested, api)) = capture_restriction {
        // SAFETY: query the actual unstarted stream while its owner is live.
        let actual = unsafe { (api.get)(raw) };
        owned.capture_restriction = Some(requested.confirmed(actual)
            .ok_or(AudioError::CaptureRestrictionMismatch { requested, actual })?);
    }
    if let Some((requested, api)) = spatialization {
        // SAFETY: exact getter on the owned unstarted output.
        let actual = unsafe { (api.get)(raw) };
        if !requested.confirms(actual) {
            return Err(AudioError::SpatializationMismatch { requested, actual });
        }
        owned.spatialization = Some(requested);
    }
    if let Some((requested, api)) = content_type {
        // SAFETY: matching API-28 getter on the owned unstarted output.
        let actual = unsafe { (api.get)(raw) };
        if !requested.confirms(actual) {
            return Err(AudioError::OutputContentTypeMismatch { requested, actual });
        }
        owned.content_type = Some(requested);
    }
    if let Some(api) = &effect_api {
        // SAFETY: only query the exact newly opened stream. A failed result
        // drops the already constructed owner through normal native close.
        let id = unsafe { (api.get)(raw) };
        owned.effect_session = Some(
            NonZeroI32::new(id)
                .filter(|id| id.get() > 0)
                .ok_or(AudioError::InvalidEffectSession(id))?,
        );
    }
    Ok((producer, owned))
}
