use std::io::{self, ErrorKind};

pub(super) mod edit;

const AAC_FRAMES: u64 = 1024;
// AOSP C2SoftAacEnc opens FDK with the default modules. In libAACenc/src,
// aacenc_lib.cpp's DELAY_AAC is 1024 + 576; metadata_main.cpp's
// FDK_MetadataEnc_Init adds 448 to reach the next frame boundary even in
// metadata mode 0. Codec2 copies confBuf but not nDelay and stamps the first
// output with the first input PTS. This is NOT a general AAC-LC constant.
const C2_LC_DELAY: u64 = 2 * AAC_FRAMES;

/// Encode interleaved mono or stereo PCM16 as a single AAC-LC track in an M4A file.
///
/// Android API 21+, Cargo feature `media-codec`. No permission is needed for an
/// app-private file. On a worker thread, pass a nonempty slice and an exclusively
/// owned, empty regular file opened for reading and writing, not appending. Use
/// `create_new(true)` for a new destination. Discard the file on any error.
///
/// The encoder uses the input sample rate (standard AAC rates through 48 kHz)
/// and requests up to 64 kbit/s per channel. For reported priming or the
/// Android Codec2 software AAC-LC encoder, a standard MP4 edit starts playback
/// at the first input frame. Decoder preroll stays in the file and may have
/// negative timestamps. Unknown delay, other muxer layouts, rounding or players
/// ignoring edits can leave priming or padding. This is not a gapless guarantee.
///
/// Both callbacks run on the calling thread. `progress` reports cumulative PCM
/// frames accepted by the encoder, not completion of the file. Cancellation
/// returns [`ErrorKind::Interrupted`]. Stalled codec queues time out. Only
/// `Ok(())` means that the encoder drained and the file was finalized and synced.
/// To render PCM in blocks instead of holding the whole mix, use [`encode_aac_m4a_stream`].
#[cfg(target_os = "android")]
#[doc(alias = "export")]
#[doc(alias = "pcm16")]
pub fn encode_aac_m4a(
    file: std::fs::File,
    sample_rate: u32,
    channels: u16,
    samples: &[i16],
    canceled: impl Fn() -> bool,
    progress: impl FnMut(u64),
) -> io::Result<()> {
    let frames = match channels {
        1 => samples.len(),
        2 if samples.len().is_multiple_of(2) => samples.len() / 2,
        _ => 0, // Reject partial frames with the same check as empty input.
    };
    encode_aac_m4a_stream(
        file,
        sample_rate,
        channels,
        frames as u64,
        |start, block| {
            let offset = start as usize * usize::from(channels);
            block.copy_from_slice(&samples[offset..offset + block.len()]);
            Ok(())
        },
        canceled,
        progress,
    )
}

/// Render mono or stereo PCM16 in blocks and encode it as AAC-LC in an M4A file.
///
/// Android API 21+, Cargo feature `media-codec`. No permission is needed for an
/// app-private file. Pass an exclusively owned, empty regular file opened for
/// reading and writing without append. Sample rates, timing and finalization
/// follow [`encode_aac_m4a`]. Discard the file on any error.
///
/// Run this blocking function on a worker, never on a real-time audio thread.
/// All callbacks run on the calling thread. `frames` is the nonzero number of
/// output frames, not individual samples. `render(start, block)` receives the
/// zero-based output frame index and a zeroed, interleaved slice of up to 1024
/// whole frames. Blocks are consecutive, without retries or padding, and reuse
/// a fixed PCM buffer. For stereo, `start` and `block` can be passed directly
/// to [`crate::audio::mix_stereo_pcm16`]. A render error is returned unchanged.
///
/// `progress` counts cumulative real frames accepted by the encoder, not file
/// completion. Cancellation returns [`ErrorKind::Interrupted`]. Only `Ok(())`
/// indicates that the file has been finalized and synced.
///
/// ```no_run
/// use lutin_android_bridge::{audio::{mix_stereo_pcm16, PcmLayer}, native::encode_aac_m4a_stream};
/// use std::{fs::File, io};
///
/// fn export(file: File, layers: &[PcmLayer<'_>], frames: u64) -> io::Result<()> {
///     encode_aac_m4a_stream(file, 48_000, 2, frames,
///         |start, pcm| mix_stereo_pcm16(layers, 48_000, start, pcm),
///         || false, |_| {})
/// }
/// ```
#[cfg(target_os = "android")]
#[doc(alias = "pcm16")]
#[doc(alias = "mix")]
pub fn encode_aac_m4a_stream(
    file: std::fs::File,
    sample_rate: u32,
    channels: u16,
    frames: u64,
    mut render: impl FnMut(u64, &mut [i16]) -> io::Result<()>,
    canceled: impl Fn() -> bool,
    mut progress: impl FnMut(u64),
) -> io::Result<()> {
    use super::{
        AacAudioConfig, AacMp4Muxer, CodecOutput, InputResult, MediaCodecError, NativeAudioCodec,
    };
    use std::time::{Duration, Instant};

    const POLL: Duration = Duration::from_millis(10);
    const STALL: Duration = Duration::from_secs(5);
    let check_cancel = || {
        if canceled() {
            Err(io::Error::new(
                ErrorKind::Interrupted,
                "AAC export canceled",
            ))
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    if !matches!(channels, 1 | 2) || frames == 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "provide one or more whole mono or stereo PCM16 frames",
        ));
    }
    check_destination(&file)?;
    let config = AacAudioConfig {
        sample_rate,
        channels: channels as u8,
        bitrate: sample_rate.min(32_000) * 2 * u32::from(channels),
    };
    let mut encoder = NativeAudioCodec::aac_encoder(config).map_err(|error| match error {
        MediaCodecError::InvalidConfig => io::Error::new(
            ErrorKind::InvalidInput,
            "use a standard AAC sample rate from 8000 to 48000 Hz",
        ),
        _ => io::Error::other(error),
    })?;
    let stride = usize::from(channels) * size_of::<i16>();
    let android_c2 = encoder
        .component_name()
        .ok()
        .flatten()
        .is_some_and(|name| name.as_c_str() == c"c2.android.aac.encoder");
    let mut input = PcmInput::new(frames, channels, sample_rate, android_c2)?;
    let mut submitted = 0;
    let mut slot_frames = AAC_FRAMES as usize;
    let mut sent_eos = false;
    let mut file = Some(file);
    let mut muxer = None;
    let mut csd = Vec::new();
    let mut reported_delay = None;
    let mut delay_frames = 0;
    let mut timeline = Timeline::default();
    let mut last_submit = Instant::now();
    loop {
        check_cancel()?;
        // Bound both input starvation and the final drain, even if a broken
        // component keeps reporting format or buffer changes instead of EOS.
        if last_submit.elapsed() >= STALL {
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                "AAC encoder stalled while queuing PCM or draining EOS",
            ));
        }
        let mut wait = POLL;
        if !sent_eos {
            let samples = input.pending(submitted, slot_frames, |start, block| {
                render(start, block)?;
                check_cancel()?;
                // Time spent rendering a new block is not a codec stall.
                last_submit = Instant::now();
                Ok(())
            })?;
            // SAFETY: i16 has no padding, the view only borrows initialized samples,
            // and MediaCodec accepts interleaved PCM16 in native byte order.
            let pcm = unsafe {
                std::slice::from_raw_parts(samples.as_ptr().cast::<u8>(), size_of_val(samples))
            };
            let count = (pcm.len() / stride) as u64;
            let pts = time_us(submitted, sample_rate)? as u64;
            match encoder.queue(pcm, pts, count == 0, Duration::ZERO) {
                Ok(InputResult::Queued) => {
                    last_submit = Instant::now();
                    wait = Duration::ZERO;
                    sent_eos = count == 0;
                    if submitted < frames {
                        progress((submitted + count).min(frames));
                        check_cancel()?;
                    }
                    submitted += count;
                }
                Ok(InputResult::WouldBlock) => {}
                Err(MediaCodecError::InputTooLarge { capacity }) => {
                    // The codec retains this exact slot for a smaller retry.
                    slot_frames = frames_in_slot(capacity, stride)?;
                    continue;
                }
                Err(error) => return Err(io::Error::other(error)),
            }
        }
        match encoder.output(wait).map_err(io::Error::other)? {
            CodecOutput::WouldBlock | CodecOutput::BuffersChanged => {}
            CodecOutput::FormatChanged(format) => {
                // Android puts the AAC AudioSpecificConfig in the track format,
                // not in the stream of MP4 samples. Wait for a complete format.
                let next = format
                    .buffer(c"csd-0", 1024)
                    .map_err(io::Error::other)?
                    .unwrap_or_default();
                if !format.is_aac()
                    || format.int(c"sample-rate") != Some(sample_rate as i32)
                    || format.int(c"channel-count") != Some(i32::from(channels))
                    || (muxer.is_some() && csd != next)
                {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "AAC encoder changed the track configuration",
                    ));
                }
                if timeline.first.is_none() {
                    reported_delay = format.int(c"encoder-delay").or(reported_delay);
                }
                if next.is_empty() {
                    continue;
                }
                if let Some(file) = file.take() {
                    // The first five AudioSpecificConfig bits identify AAC-LC (2).
                    if next.len() < 2 || next[0] >> 3 != 2 {
                        return Err(io::Error::new(
                            ErrorKind::InvalidData,
                            "expected AAC-LC configuration",
                        ));
                    }
                    muxer = Some(AacMp4Muxer::new(file, &format).map_err(io::Error::other)?);
                    csd = next;
                }
            }
            CodecOutput::Packet(packet) => {
                let info = packet.info();
                if !info.is_config() && !packet.bytes().is_empty() {
                    let track = muxer.as_mut().ok_or_else(|| {
                        io::Error::new(
                            ErrorKind::InvalidData,
                            "AAC encoder did not provide a track format with csd-0",
                        )
                    })?;
                    // The standard two-byte LC config has frameLengthFlag = 0.
                    let c2_lc = android_c2 && csd.len() == 2 && csd[1] & 7 == 0;
                    if timeline.first.is_none() {
                        delay_frames = priming(
                            c2_lc,
                            reported_delay,
                            info.presentation_time_us,
                            sample_rate,
                        );
                    }
                    // Newer C2 revisions also drain on EOS. Consume those packets
                    // but don't extend the file with our own extra silence.
                    if !c2_lc || timeline.packets < (frames + delay_frames).div_ceil(AAC_FRAMES) {
                        let pts = timeline.packet(info.presentation_time_us)?;
                        track
                            .write_sample(packet.bytes(), pts, true)
                            .map_err(io::Error::other)?;
                    }
                }
                // EOS can be on the last real access unit or on a separate empty buffer.
                packet.release().map_err(io::Error::other)?;
                if info.is_eos() {
                    if !sent_eos {
                        return Err(io::Error::new(
                            ErrorKind::UnexpectedEof,
                            "AAC encoder ended before input EOS",
                        ));
                    }
                    break;
                }
            }
        }
    }
    check_cancel()?;
    encoder.close().map_err(io::Error::other)?;
    let end = timeline.end(frames, delay_frames, sample_rate)?;
    let mut muxer =
        muxer.ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "missing AAC track"))?;
    if super::mp4_explicit_track_end_supported() {
        muxer.end_at(end).map_err(io::Error::other)?;
    }
    let mut file = muxer.finish().map_err(io::Error::other)?;
    check_cancel()?;
    if delay_frames != 0 {
        // Do not apply an edit to a stream too short to cover the whole input.
        let needed = frames + delay_frames;
        if timeline.packets >= needed.div_ceil(AAC_FRAMES) && end >= time_us(needed, sample_rate)? {
            edit::apply(
                &mut file,
                time_us(delay_frames, sample_rate)? as u64,
                time_us(frames, sample_rate)? as u64,
            )?;
        } else if android_c2 {
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "AAC encoder did not drain the input tail",
            ));
        }
    }
    file.sync_all()?;
    check_cancel()
}

#[cfg(target_os = "android")]
fn check_destination(file: &std::fs::File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn fcntl(fd: i32, command: i32, ...) -> i32;
    }
    const F_GETFL: i32 = 3;
    const O_ACCMODE: i32 = 3;
    const O_RDWR: i32 = 2;
    const O_APPEND: i32 = 0x400;
    // SAFETY: F_GETFL takes no variadic argument; the file owns a live fd.
    let flags = unsafe { fcntl(file.as_raw_fd(), F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() != 0 || flags & (O_ACCMODE | O_APPEND) != O_RDWR {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "provide an empty regular file opened read/write without append",
        ));
    }
    Ok(())
}

struct PcmInput {
    frames: u64,
    padded: u64,
    channels: usize,
    block_end: u64,
    block: [i16; 2 * AAC_FRAMES as usize],
}

impl PcmInput {
    fn new(frames: u64, channels: u16, rate: u32, android_c2: bool) -> io::Result<Self> {
        // Android 15 C2SoftAacEnc does not flush the FDK delay line on empty
        // EOS. Also cover clips shorter than the delay, before we have a format.
        let padded = frames
            .checked_next_multiple_of(AAC_FRAMES)
            .and_then(|n| n.checked_add(if android_c2 { C2_LC_DELAY } else { 0 }))
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "AAC frame count overflow"))?;
        time_us(padded, rate)?; // Check the EOS timestamp before rendering anything.
        Ok(Self {
            frames,
            padded,
            channels: usize::from(channels),
            block_end: 0,
            block: [0; 2 * AAC_FRAMES as usize],
        })
    }

    // Advance only on accepted input. WouldBlock and smaller slot retries
    // must reuse the same samples even when the renderer consumes a stream.
    fn pending(
        &mut self,
        submitted: u64,
        slot_frames: usize,
        render: impl FnOnce(u64, &mut [i16]) -> io::Result<()>,
    ) -> io::Result<&[i16]> {
        if submitted == self.padded {
            return Ok(&[]);
        }
        if submitted == self.block_end {
            self.block.fill(0);
            let real = self.frames.saturating_sub(submitted).min(AAC_FRAMES);
            if real != 0 {
                render(submitted, &mut self.block[..real as usize * self.channels])?;
            }
            self.block_end += AAC_FRAMES;
        }
        let offset = (submitted % AAC_FRAMES) as usize;
        let count = slot_frames.min(AAC_FRAMES as usize - offset);
        Ok(&self.block[offset * self.channels..(offset + count) * self.channels])
    }
}

fn frames_in_slot(capacity: usize, stride: usize) -> io::Result<usize> {
    let frames = capacity / stride;
    if frames == 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "AAC input slot cannot hold one PCM frame",
        ));
    }
    Ok(frames)
}

fn time_us(frames: u64, sample_rate: u32) -> io::Result<i64> {
    i64::try_from(u128::from(frames) * 1_000_000 / u128::from(sample_rate)).map_err(|_| {
        io::Error::new(
            ErrorKind::InvalidInput,
            "PCM duration exceeds the codec timestamp range",
        )
    })
}

fn priming(c2_lc: bool, reported: Option<i32>, first: i64, rate: u32) -> u64 {
    // MediaFormat.KEY_ENCODER_DELAY counts decoded frames, not samples
    // across all channels. A negative PTS relative to our zero input origin
    // can describe the same delay; never add the two. Explicit zero wins.
    match reported {
        Some(frames) => frames.max(0) as u64,
        None if first < 0 => {
            let frames =
                (u128::from(first.unsigned_abs()) * u128::from(rate) + 500_000) / 1_000_000;
            i32::try_from(frames).unwrap_or(0) as u64
        }
        None if c2_lc && first == 0 => C2_LC_DELAY,
        None => 0,
    }
}

#[derive(Default)]
struct Timeline {
    first: Option<i64>,
    last: i64,
    packets: u64,
}

impl Timeline {
    fn packet(&mut self, pts: i64) -> io::Result<i64> {
        // Keep priming packets. Clamping negative PTS individually would give
        // both the priming packet and the next packet the same timestamp.
        if let Some(first) = self.first {
            self.last = pts
                .checked_sub(first)
                .filter(|&t| t > self.last)
                .ok_or_else(|| {
                    io::Error::new(
                        ErrorKind::InvalidData,
                        "AAC packet timestamps must increase",
                    )
                })?;
        } else {
            self.first = Some(pts);
        }
        self.packets += 1;
        Ok(self.last)
    }

    fn end(&self, frames: u64, delay: u64, rate: u32) -> io::Result<i64> {
        self.first.ok_or_else(|| {
            io::Error::new(
                ErrorKind::UnexpectedEof,
                "AAC encoder returned no audio packets",
            )
        })?;
        let end = time_us(frames + delay, rate)?;
        let full = self
            .last
            .checked_add(time_us(AAC_FRAMES, rate)?)
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "AAC end timestamp overflow"))?;
        // A one-microsecond rounding difference at the input boundary can
        // otherwise turn the last delayed access unit into a zero-tick sample.
        let frame = time_us(1, rate)?;
        Ok(if end - self.last >= frame && end - full < frame {
            end
        } else {
            full
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_reuse_rendered_pcm_and_padding_stays_silent() {
        let mut input = PcmInput::new(1025, 2, 48_000, true).unwrap();
        let mut calls = Vec::new();
        let mut render = |start, block: &mut [i16]| {
            calls.push((start, block.len()));
            assert!(block.iter().all(|&s| s == 0));
            for (i, frame) in block.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let value = (start + i as u64 + 1) as i16;
                frame.copy_from_slice(&[value, -value]);
            }
            Ok(())
        };
        // The first slot did not accept the block. Retry from zero in smaller slots.
        assert_eq!(input.pending(0, 1024, &mut render).unwrap().len(), 2048);
        let mut submitted = 0;
        while submitted < 4096 {
            let pcm = input.pending(submitted, 511, &mut render).unwrap();
            assert!((2..=1022).contains(&pcm.len()) && pcm.len().is_multiple_of(2));
            for &frame in pcm.as_chunks::<2>().0 {
                let value = if submitted < 1025 {
                    submitted as i16 + 1
                } else {
                    0
                };
                assert_eq!(frame, [value, -value]);
                submitted += 1;
            }
        }
        assert!(input.pending(4096, 511, &mut render).unwrap().is_empty());
        assert_eq!(calls, [(0, 2048), (1024, 2)]);
    }

    #[test]
    fn one_frame_render_errors_and_oversized_durations_are_not_hidden() {
        let mut input = PcmInput::new(1, 1, 48_000, false).unwrap();
        let error = input
            .pending(0, 1024, |start, block| {
                assert_eq!(start, 0);
                assert_eq!(block, [0]);
                Err(io::Error::new(ErrorKind::UnexpectedEof, "missing PCM"))
            })
            .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
        assert_eq!(error.to_string(), "missing PCM");
        assert!(PcmInput::new(u64::MAX, 1, 48_000, true).is_err());
        assert!(PcmInput::new(u64::MAX / 2, 1, 48_000, false).is_err());
    }

    #[test]
    fn small_slots_never_split_a_stereo_frame() {
        assert_eq!(frames_in_slot(2047, 4).unwrap(), 511);
        assert!(frames_in_slot(3, 4).is_err());
    }

    #[test]
    fn uses_one_delay_source_and_covers_even_a_one_frame_clip() {
        let delay = |c2, tag, pts| priming(c2, tag, pts, 48_000);
        assert_eq!(delay(false, None, 0), 0);
        assert_eq!(delay(true, None, 0), 2048);
        assert_eq!(delay(true, Some(0), 0), 0);
        assert_eq!(delay(true, Some(960), 0), 960);
        assert_eq!(delay(false, None, -21_333), 1024);
        assert_eq!(delay(true, Some(1024), -21_333), 1024);
        let mut track = Timeline::default();
        for pts in [0, 21_333, 42_666] {
            assert_eq!(track.packet(pts).unwrap(), pts);
        }
        assert_eq!(track.end(1, C2_LC_DELAY, 48_000).unwrap(), 42_687);
        assert_eq!(track.end(1024, C2_LC_DELAY, 48_000).unwrap(), 64_000);
    }

    #[test]
    fn keeps_priming_and_delayed_output_without_doubling_the_delay() {
        let mut track = Timeline::default();
        assert!(track.end(1024, 0, 48_000).is_err());
        assert_eq!(track.packet(-21_333).unwrap(), 0);
        assert_eq!(track.packet(0).unwrap(), 21_333);
        assert_eq!(track.end(480, 1024, 48_000).unwrap(), 31_333);
        assert_eq!(track.packet(21_333).unwrap(), 42_666);
        assert_eq!(track.end(1024, 0, 48_000).unwrap(), 63_999);
        assert!(track.packet(21_333).is_err());
        // Last packet one microsecond before the nominal end (63,999 us).
        assert_eq!(track.packet(42_665).unwrap(), 63_998);
        assert_eq!(track.end(2048, 0, 48_000).unwrap(), 85_331);
    }
}
