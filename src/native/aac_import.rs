use crate::audio::WavPcm16;
use std::io::{self, ErrorKind};

#[cfg(target_os = "android")]
use super::{
    AacAudioConfig, AacDecodeInput, AacMediaExtractor, CodecFormat, CodecOutput, InputResult,
    MediaCodec,
};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

/// Decode the first AAC track of a local M4A or MP4 file to interleaved PCM16.
///
/// Requires `media-codec`. Run on a worker. The entire
/// regular file is read from offset zero, regardless of its cursor. `None`
/// means Android found tracks but no audio. Unsupported audio, missing data,
/// decoder errors and changes in the negotiated PCM format are errors.
///
/// The result uses the decoder's sample rate and one or two channels. Trims
/// encoder delay and padding when reported. For video, adds silence or drops
/// early audio to align with the first video timestamp (clamped to zero for
/// preroll); later timestamp gaps are not reconstructed. An empty video track
/// needs no alignment. An encrypted or unreadable first sample is an error.
/// `max_pcm_bytes` bounds both the decoded PCM before trimming and the
/// aligned result, not Android's internal codec buffers.
/// Cancellation returns `Interrupted`; stalled decoder polling returns `TimedOut`.
#[cfg(target_os = "android")]
#[doc(alias = "m4a")]
#[doc(alias = "import")]
pub fn decode_aac_pcm16(
    file: std::fs::File,
    max_pcm_bytes: usize,
    canceled: impl Fn() -> bool,
) -> io::Result<Option<WavPcm16>> {
    use std::time::{Duration, Instant};

    let check = || {
        if canceled() {
            Err(io::Error::new(ErrorKind::Interrupted, "AAC import canceled"))
        } else {
            Ok(())
        }
    };
    check()?;
    let length = file.metadata()?.len();
    let mut extractor = AacMediaExtractor::new(file, 0, length).map_err(|error| match error {
        super::MediaContainerError::DeviceUnsupported { .. } => io::Error::new(ErrorKind::Unsupported, error),
        _ => io::Error::other(error),
    })?;
    let mut aac = None;
    let mut other_audio = false;
    let mut video = None;
    for index in 0..extractor.track_count() {
        check()?;
        let mut format = extractor.track_format(index).map_err(io::Error::other)?;
        let mime = format.mime().ok_or_else(|| invalid("missing track MIME type"))?;
        match mime.to_bytes() {
            b"audio/mp4a-latm" if aac.is_none() => aac = Some(index),
            m if m.starts_with(b"audio/") => other_audio = true,
            m if m.starts_with(b"video/") && video.is_none() => video = Some((index, mime.to_owned())),
            m if !m.contains(&b'/') => return Err(invalid("invalid track MIME type")),
            _ => {}
        }
        if aac.is_some() && video.is_some() {
            break;
        }
    }
    let Some(index) = aac else {
        return if other_audio {
            Err(io::Error::new(ErrorKind::Unsupported, "audio track is not AAC"))
        } else {
            Ok(None)
        };
    };
    check()?;
    let video_us = match video {
        Some((index, mime)) => extractor.probe_start_us(index, &mime).map_err(io::Error::other)?,
        None => None,
    };
    let track = extractor.select_aac_track(index).map_err(io::Error::other)?;
    let (sample_rate, channels) = layout(&track)?;
    let timing = Timing {
        sample_rate,
        audio_us: extractor.sample_time_us().map_err(io::Error::other)?,
        video_us,
        delay: u32::try_from(track.int(c"encoder-delay").unwrap_or(0))
            .map_err(|_| invalid("negative AAC encoder delay"))?,
        padding: u32::try_from(track.int(c"encoder-padding").unwrap_or(0))
            .map_err(|_| invalid("negative AAC encoder padding"))?,
        duration_us: track.reported_duration().map_err(io::Error::other)?
            .filter(|d| !d.is_zero()).map(|d| d.as_micros() as u64),
    };
    let csd = track.buffer(c"csd-0", 1024).map_err(io::Error::other)?
        .filter(|bytes| bytes.len() >= 2)
        .ok_or_else(|| invalid("missing or incomplete AAC AudioSpecificConfig"))?;
    let config = AacAudioConfig {
        sample_rate,
        channels: channels as u8,
        bitrate: 64_000, // Validated by AacAudioConfig, used only for encoding.
    };
    check()?;
    let mut decoder = MediaCodec::aac_decoder(config, &csd).map_err(io::Error::other)?;
    let mut pcm = None;
    let mut last_us = None;
    let mut sent_eos = false;
    let mut progress = Instant::now();
    loop {
        check()?;
        let mut fed = false;
        if !sent_eos {
            // Extractor and codec both use microseconds. Rebase the first
            // access unit to zero, including any negative-PTS preroll.
            match extractor.queue_sample_from(&mut decoder, timing.audio_us, Duration::ZERO)
                .map_err(io::Error::other)?
            {
                AacDecodeInput::Queued(sample) => {
                    let pts = u64::try_from(sample.presentation_time_us)
                        .map_err(|_| invalid("negative rebased AAC timestamp"))?;
                    if last_us.is_some_and(|last| last > pts) {
                        return Err(invalid("AAC timestamps went backwards"));
                    }
                    last_us = Some(pts);
                    fed = true;
                }
                AacDecodeInput::WouldBlock => {}
                AacDecodeInput::EndOfStream => {
                    let time = last_us.and_then(|last| last.checked_add(1))
                        .filter(|&t| t <= i64::MAX as u64)
                        .ok_or_else(|| invalid("empty AAC track or timestamp overflow"))?;
                    sent_eos = decoder.queue(&[], time, true, Duration::ZERO)
                        .map_err(io::Error::other)? == InputResult::Queued;
                    fed = sent_eos;
                }
            }
        }
        let wait = if fed { Duration::ZERO } else { Duration::from_millis(10) };
        match decoder.output(wait).map_err(io::Error::other)? {
            CodecOutput::FormatChanged(format) => accept_format(&mut pcm, &format)?,
            CodecOutput::BuffersChanged | CodecOutput::WouldBlock => {}
            CodecOutput::Packet(packet) => {
                let info = packet.info();
                // EOS can accompany the last nonempty PCM buffer.
                if !info.is_config() && !packet.bytes().is_empty() {
                    if pcm.is_none() {
                        let format = packet.buffer_format().map_err(io::Error::other)?
                            .ok_or_else(|| invalid("missing AAC decoder output format"))?;
                        accept_format(&mut pcm, &format)?;
                    }
                    let output = pcm.as_mut().ok_or_else(|| invalid("missing AAC PCM format"))?;
                    append(output, packet.bytes(), max_pcm_bytes)?;
                    progress = Instant::now();
                }
                packet.release().map_err(io::Error::other)?;
                if info.is_eos() {
                    if !sent_eos {
                        return Err(invalid("AAC decoder ended before input EOS"));
                    }
                    break;
                }
            }
        }
        if progress.elapsed() >= Duration::from_secs(5) {
            return Err(io::Error::new(ErrorKind::TimedOut, "AAC decoder stopped producing PCM or EOS"));
        }
    }
    decoder.close().map_err(io::Error::other)?;
    check()?;
    let pcm = pcm.ok_or_else(|| invalid("AAC decoder returned no PCM"))?;
    let last_us = last_us.ok_or_else(|| invalid("empty AAC track"))?;
    timing.finish(pcm, last_us, max_pcm_bytes).map(Some)
}

#[cfg(target_os = "android")]
fn layout(format: &CodecFormat) -> io::Result<(u32, u16)> {
    let rate = format.int(c"sample-rate").filter(|&n| n > 0)
        .ok_or_else(|| invalid("invalid audio sample rate"))?;
    let channels = format.int(c"channel-count").filter(|&n| matches!(n, 1 | 2))
        .ok_or_else(|| invalid("expected mono or stereo audio"))?;
    Ok((rate as u32, channels as u16))
}

#[cfg(target_os = "android")]
fn accept_format(pcm: &mut Option<WavPcm16>, format: &CodecFormat) -> io::Result<()> {
    // MediaFormat.KEY_PCM_ENCODING defaults to ENCODING_PCM_16BIT (2).
    if !format.has_mime(c"audio/raw") || format.int(c"pcm-encoding").unwrap_or(2) != 2 {
        return Err(invalid("AAC decoder did not output PCM16"));
    }
    let (sample_rate, channels) = layout(format)?;
    let wav = pcm.get_or_insert_with(|| WavPcm16 { sample_rate, channels, samples: Vec::new() });
    if (wav.sample_rate, wav.channels) != (sample_rate, channels) {
        return Err(invalid("AAC decoder changed PCM format"));
    }
    Ok(())
}

fn reserve(samples: &mut Vec<i16>, len: usize, max_bytes: usize) -> io::Result<()> {
    let limit = max_bytes / 2;
    if len > limit {
        return Err(invalid("AAC PCM exceeds max_pcm_bytes"));
    }
    if len > samples.capacity() {
        let target = len.max(samples.capacity().saturating_mul(2)).min(limit);
        samples.try_reserve_exact(target - samples.len()).map_err(io::Error::other)?;
    }
    Ok(())
}

fn append(pcm: &mut WavPcm16, bytes: &[u8], max_bytes: usize) -> io::Result<()> {
    if !bytes.len().is_multiple_of(2 * usize::from(pcm.channels)) {
        return Err(invalid("AAC decoder returned a partial PCM16 frame"));
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let len = pcm.samples.len().saturating_add(pairs.len());
    reserve(&mut pcm.samples, len, max_bytes)?;
    pcm.samples.extend(pairs.iter().copied().map(i16::from_ne_bytes));
    Ok(())
}

struct Timing {
    sample_rate: u32,
    audio_us: i64,
    video_us: Option<i64>,
    delay: u32,
    padding: u32,
    duration_us: Option<u64>,
}

impl Timing {
    fn finish(self, mut pcm: WavPcm16, last_us: u64, max_bytes: usize) -> io::Result<WavPcm16> {
        let frames = |ticks: u64, scale: u32| {
            let n = u128::from(ticks) * u128::from(pcm.sample_rate) + u128::from(scale / 2);
            usize::try_from(n / u128::from(scale)).map_err(|_| invalid("AAC timeline overflow"))
        };
        let micros = |us| frames(us, 1_000_000);
        let channels = usize::from(pcm.channels);
        let total = pcm.samples.len() / channels;
        // Only csd-0, not the extractor's gapless keys, was passed to the
        // codec. Negative PTS and encoder-delay can describe the same edit.
        let preroll = micros(self.audio_us.min(0).unsigned_abs())?;
        let delay = frames(self.delay.into(), self.sample_rate)?.max(preroll);
        let padding = frames(self.padding.into(), self.sample_rate)?;
        let mut end = total.saturating_sub(padding);
        let audio = self.audio_us.max(0);
        if let Some(us) = self.duration_us {
            let duration = micros(us)?;
            let last = micros(last_us)?;
            // NDK advance cannot distinguish EOF from a failed read. Allow
            // final packet rounding and track offsets, but not a missing suffix.
            let coverage = total.max(last).saturating_add(micros(audio as u64)?);
            if duration > coverage.saturating_add(4096) {
                return Err(invalid("AAC track ended well before its declared duration"));
            }
            // AOSP can report either media duration (mdhd, includes priming)
            // or edited duration (tkhd). Only shorten a partial final unit;
            // never synthesize a tail from a header or subtract priming twice.
            let audible = end.saturating_sub(delay);
            if duration < audible && duration.saturating_add(delay).saturating_add(padding) > last {
                end = delay + duration;
            } else if duration > last && duration < total && duration > audible
                && (padding == 0 || duration - audible > micros(1000)?)
            {
                // A millisecond movie timescale can round the edited end up.
                // Do not cut explicit padding again for that rounding error.
                end = duration.saturating_sub(padding);
            }
        }
        let video = self.video_us.unwrap_or(audio).max(0);
        let offset = micros(audio.abs_diff(video))?;
        let mut start = delay;
        let mut silence = 0;
        if audio < video {
            start = start.saturating_add(offset);
        } else {
            silence = offset;
        }
        if start >= end {
            return Err(invalid("AAC track contains no usable PCM frames"));
        }
        let len = (end - start).saturating_add(silence).saturating_mul(channels);
        let samples = &mut pcm.samples;
        reserve(samples, len, max_bytes)?;
        if len > samples.len() {
            samples.resize(len, 0);
        }
        samples.copy_within(start * channels..end * channels, silence * channels);
        samples.truncate(len);
        samples[..silence * channels].fill(0);
        Ok(pcm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo(frames: usize) -> WavPcm16 {
        WavPcm16 {
            sample_rate: 48_000,
            channels: 2,
            samples: (0..frames * 2).map(|n| n as i16).collect(),
        }
    }

    #[test]
    fn trims_preroll_once_and_handles_media_or_edited_duration() {
        for us in [101_333, 80_000] {
            let timing = Timing {
                sample_rate: 48_000, audio_us: -21_333, video_us: Some(0),
                delay: 1024, padding: 0, duration_us: Some(us),
            };
            let pcm = timing.finish(stereo(5120), 85_333, 20_480).unwrap();
            assert_eq!(pcm.samples, &stereo(5120).samples[2048..9728]);
        }
    }

    #[test]
    fn aligns_stereo_in_frames_and_counts_silence_against_budget() {
        let timing = |video| Timing {
            sample_rate: 48_000, audio_us: 1000, video_us: Some(video),
            delay: 1, padding: 2, duration_us: None,
        };
        let late = timing(0).finish(stereo(64), 0, 436).unwrap();
        assert_eq!(&late.samples[..96], &[0; 96]);
        assert_eq!(&late.samples[96..], &stereo(64).samples[2..124]);
        assert!(timing(0).finish(stereo(64), 0, 435).is_err());
        let early = timing(2000).finish(stereo(64), 0, 256).unwrap();
        assert_eq!(early.samples, &stereo(64).samples[98..124]);
        assert!(timing(i64::MAX).finish(stereo(64), 0, 256).is_err());
    }

    #[test]
    fn accepts_only_whole_native_pcm_frames_within_budget() {
        let mut pcm = stereo(0);
        let bytes = [i16::MIN.to_ne_bytes(), 42_i16.to_ne_bytes()].concat();
        assert!(append(&mut pcm, &bytes[..2], 4).is_err());
        append(&mut pcm, &bytes, 4).unwrap();
        assert!(append(&mut pcm, &bytes, 7).is_err());
        assert_eq!(pcm.samples, [i16::MIN, 42]);
    }
}
