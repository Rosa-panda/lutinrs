//! Native audio data-plane primitives for app-owned media and calling.
//! No telephony interception, network transport, or UI policy.
#[cfg(any(target_os = "android", test))]
mod buffer_growth;
mod media_clock;
pub use media_clock::{AudioMediaClock, MediaClockError, PlaybackTimestamp};
mod ring;
pub use ring::{pcm_ring, PcmConsumer, PcmProducer, PcmRingError, PcmSample};

#[cfg(target_os = "android")]
mod aaudio;
#[cfg(any(target_os = "android", test))]
mod hardware_format;
#[cfg(target_os = "android")]
pub use aaudio::{
    open_output, open_output_with_effect_session, AudioError, AudioOutputStream, AudioUsage,
    BufferTune, OutputBufferTuner, OutputConfig, OutputEffectSession, OutputFormat,
    OutputResourceRelease, PlaybackStartOutcome, PlaybackState, PlaybackStats, ReleasedAudioOutput,
};
#[cfg(target_os = "android")]
pub use hardware_format::{HardwareOutputFormat, HardwareSampleFormat};
