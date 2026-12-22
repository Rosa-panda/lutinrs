//! Native audio data-plane primitives for app-owned media and calling.
//! No telephony interception, network transport, or UI policy.
mod media_clock;
pub use media_clock::{AudioMediaClock, MediaClockError, PlaybackTimestamp};
mod ring;
pub use ring::{pcm_ring, PcmConsumer, PcmProducer, PcmRingError, PcmSample};

#[cfg(target_os = "android")]
mod aaudio;
#[cfg(target_os = "android")]
pub use aaudio::{
    open_output, AudioError, AudioOutputStream, AudioUsage, OutputConfig, OutputFormat,
    PlaybackState, PlaybackStats,
};
