//! Translate Rust PCM requests for read-only framework audio profile inspection.
use super::{OutputChannelLayout, PcmSample};
use crate::raw::android::{AudioProfileChannels, AudioProfileRequest};

impl AudioProfileRequest {
    /// Compare an explicit Rust PCM request to framework output advertisements.
    ///
    /// Does not open a stream or imply that AAudio can use this format without
    /// conversion, nor that a given device will be selected. This requires a
    /// positional output layout; a channel count alone cannot identify it.
    /// Returns `None` for default (zero) or unrepresentable sample rates.
    pub const fn for_pcm<T: PcmSample>(
        sample_rate_hz: u32,
        layout: OutputChannelLayout,
    ) -> Option<Self> {
        if sample_rate_hz == 0 || sample_rate_hz > i32::MAX as u32 {
            return None;
        }
        Some(Self {
            format: T::FRAMEWORK_ENCODING,
            encapsulation: 0, // AudioProfile.AUDIO_ENCAPSULATION_TYPE_NONE
            sample_rate_hz: sample_rate_hz as i32,
            channels: AudioProfileChannels::PositionMask(layout.framework_position_mask()),
        })
    }
}

#[cfg(test)]
#[test]
fn pcm_request_uses_framework_encoding_and_position_bits() {
    use OutputChannelLayout::*;
    for (layout, expected) in [
        (Mono, 0x4),
        (Stereo, 0xc),
        (QuadBack, 0xcc),
        (Surround51Back, 0xfc),
        (Surround51Side, 0x183c),
        (Surround71, 0x18fc),
    ] {
        let int = AudioProfileRequest::for_pcm::<i16>(48_000, layout).unwrap();
        let float = AudioProfileRequest::for_pcm::<f32>(44_100, layout).unwrap();
        assert_eq!(
            (int.format, int.encapsulation, int.sample_rate_hz, int.channels),
            (2, 0, 48_000, AudioProfileChannels::PositionMask(expected)),
        );
        assert_eq!(
            (float.format, float.encapsulation, float.sample_rate_hz, float.channels),
            (4, 0, 44_100, AudioProfileChannels::PositionMask(expected)),
        );
    }
    assert!(AudioProfileRequest::for_pcm::<i16>(0, Stereo).is_none());
    assert!(AudioProfileRequest::for_pcm::<f32>(i32::MAX as u32 + 1, Stereo).is_none());
}
