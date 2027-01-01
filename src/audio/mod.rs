//! Native audio data-plane primitives for app-owned media and calling.
//! No telephony interception, network transport, or UI policy.
#[cfg(any(target_os = "android", test))]
mod buffer_growth;
mod media_clock;
mod mix;
pub use mix::{mix_stereo_pcm16, PcmLayer};
mod preview;
pub use preview::{play_pcm16, play_pcm16_stream};
mod output_device;
pub use output_device::{OutputDeviceId, OutputDeviceStatus};
#[cfg(any(target_os = "android", test))]
mod output_options;
#[cfg(any(target_os = "android", test))]
mod spatialization;
#[cfg(any(target_os = "android", test))]
pub use spatialization::OutputSpatialization;
#[cfg(any(target_os = "android", test))]
pub use output_options::{
    AudioOutputOptions, OutputContentType, OutputPerformanceMode, OutputPerformancePreference,
    OutputSharingMode, OutputSharingPreference, ReportedOutputContentType,
};
#[cfg(any(target_os = "android", test))]
mod capture_restriction;
#[cfg(any(target_os = "android", test))]
pub use capture_restriction::OutputCaptureRestriction;
mod channel_layout;
#[cfg(any(target_os = "android", test))]
mod profile_request;
pub use channel_layout::OutputChannelLayout;
pub use media_clock::{AudioMediaClock, ClockedPlaybackTimestamp, MediaClockError, PlaybackClock, PlaybackTimestamp};
mod queue_depth;
pub use queue_depth::{PendingFrameBounds, PlaybackQueueSample};
mod waveform;
pub use waveform::{WaveformError, WaveformIndex};
mod wav;
pub use wav::{write_wav_pcm16, write_wav_pcm16_stream, WavPcm16};
mod ring;
#[cfg(any(target_os = "android", test))]
mod render_gate;
#[cfg(target_os = "android")]
pub use render_gate::{AppOutputPermit, AudioRenderControl};
#[cfg(target_os = "android")]
pub(crate) use render_gate::SessionRenderGate;
pub use ring::{
    pcm_ring, PcmConsumer, PcmDiscardObservation, PcmDiscardReceipt, PcmDiscardRequestError,
    PcmGenerateError, PcmProducer, PcmRingError, PcmSample,
};

#[cfg(any(target_os = "android", all(test, target_os = "linux")))]
mod stream_notices;
#[cfg(target_os = "android")]
pub use stream_notices::{AudioCallbackFault, AudioNoticeSnapshot, AudioOutputNotices};
#[cfg(any(target_os = "android", test))]
mod callback_allocation;
#[cfg(target_os = "android")]
mod aaudio;
#[cfg(any(target_os = "android", test))]
mod hardware_format;
#[cfg(target_os = "android")]
pub use aaudio::{
    AudioInputStream, open_output, open_output_with_effect_session, open_output_with_notices, open_output_with_channel_layout, open_output_with_capture_restriction, AudioError, AudioOutputStream, AudioUsage,
    BufferTune, OutputBufferTuner, OutputConfig, OutputEffectSession, OutputFormat,
    open_gated_output_with_options, open_output_with_options, OpenedAudioOutput, OutputResourceRelease, PlaybackStartOutcome,
    PlaybackState, PlaybackStats, ReleasedAudioOutput, ReportedOutputUsage,
};
#[cfg(target_os = "android")]
#[allow(deprecated)]
pub use aaudio::VoiceInput;
#[cfg(target_os = "android")]
pub use hardware_format::{HardwareOutputFormat, HardwareSampleFormat};

use std::io;

// Keep slice inputs borrowed; only a renderer needs a reusable PCM block.
enum Pcm16Source<'a> {
    Slice(&'a [i16]),
    Stream {
        frames: u64,
        render: &'a mut dyn FnMut(u64, &mut [i16]) -> io::Result<()>,
        block: Vec<i16>,
        end: u64,
    },
}

impl<'a> Pcm16Source<'a> {
    fn stream(frames: u64, render: &'a mut impl FnMut(u64, &mut [i16]) -> io::Result<()>) -> Self {
        Self::Stream {
            frames,
            render,
            block: Vec::new(),
            end: 0,
        }
    }

    fn frames(&self, channels: usize) -> io::Result<u64> {
        match self {
            Self::Stream { frames, .. } => Ok(*frames),
            Self::Slice(samples) if samples.len().is_multiple_of(channels) => {
                Ok((samples.len() / channels) as u64)
            }
            Self::Slice(_) => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected complete PCM16 frames",
            )),
        }
    }

    // `start` advances only by frames the sink actually accepted. After a short
    // push, return the unwritten suffix without calling a stateful renderer again.
    fn block(&mut self, start: u64, channels: usize) -> io::Result<&[i16]> {
        match self {
            Self::Slice(samples) => Ok(&samples[start as usize * channels..]),
            Self::Stream {
                frames,
                render,
                block,
                end,
            } => {
                if start == *end {
                    // About 8 KiB, or one whole frame for very wide WAV layouts.
                    let count = (*frames - start).min((4096 / channels).max(1) as u64);
                    block.clear();
                    block.resize(count as usize * channels, 0);
                    render(start, block)?;
                    *end += count;
                }
                let remaining = (*end - start) as usize * channels;
                Ok(&block[block.len() - remaining..])
            }
        }
    }
}
