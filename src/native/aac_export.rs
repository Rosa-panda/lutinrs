use std::io::{self, ErrorKind};

const AAC_FRAMES: usize = 1024;

/// Encode interleaved mono or stereo PCM16 as a single AAC-LC track in an M4A file.
///
/// Android API 21+, Cargo feature `media-codec`. No permission is needed for an
/// app-private file. On a worker thread, pass a nonempty slice and an exclusively
/// owned, empty regular file opened for reading and writing, not appending. Use
/// `create_new(true)` for a new destination. Discard the file on any error.
///
/// The encoder uses the input sample rate (standard AAC rates through 48 kHz)
/// and requests up to 64 kbit/s per channel. The first audio packet starts at
/// zero. Encoder priming and padding can make playback longer than the input;
/// this is not a gapless export.
///
/// Both callbacks run on the calling thread. `progress` reports cumulative PCM
/// frames accepted by the encoder, not completion of the file. Cancellation
/// returns [`ErrorKind::Interrupted`]. Stalled codec queues time out. Only
/// `Ok(())` means that the encoder drained and the file was finalized and synced.
#[cfg(target_os = "android")]
#[doc(alias = "export")]
#[doc(alias = "pcm16")]
pub fn encode_aac_m4a(
    file: std::fs::File,
    sample_rate: u32,
    channels: u16,
    samples: &[i16],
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
    if !matches!(channels, 1 | 2)
        || samples.is_empty()
        || !samples.len().is_multiple_of(usize::from(channels))
    {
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
    // SAFETY: i16 has no padding, the view only borrows initialized samples,
    // and MediaCodec accepts interleaved PCM16 in native byte order.
    let pcm =
        unsafe { std::slice::from_raw_parts(samples.as_ptr().cast::<u8>(), size_of_val(samples)) };
    let total = pcm.len() / stride;
    // Some Android AAC encoders do not flush a partial access unit on EOS.
    // Complete it with silence, never counted as input progress.
    let padded = total.next_multiple_of(AAC_FRAMES);
    let mut submitted = 0;
    let mut slot_frames = AAC_FRAMES;
    let mut sent_eos = false;
    let mut file = Some(file);
    let mut muxer = None;
    let mut csd = Vec::new();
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
            let count = slot_frames.min(padded - submitted);
            let remaining = &pcm[submitted.min(total) * stride..];
            let pts = time_us(submitted, sample_rate)? as u64;
            let queued = if let Some(bytes) = remaining.get(..count * stride) {
                encoder.queue(bytes, pts, count == 0, Duration::ZERO)
            } else {
                encoder.queue_generated(count * stride, pts, false, Duration::ZERO, |i| {
                    remaining.get(i).copied().unwrap_or(0)
                })
            };
            match queued {
                Ok(InputResult::Queued) => {
                    last_submit = Instant::now();
                    wait = Duration::ZERO;
                    sent_eos = count == 0;
                    if submitted < total {
                        progress((submitted + count).min(total) as u64);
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
                    delay_frames = format.int(c"encoder-delay").unwrap_or(0).max(0) as usize;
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
                    let pts = timeline.packet(info.presentation_time_us)?;
                    track
                        .write_sample(packet.bytes(), pts, true)
                        .map_err(io::Error::other)?;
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
    let end = timeline.end(total, delay_frames, sample_rate)?;
    let mut muxer =
        muxer.ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "missing AAC track"))?;
    if super::mp4_explicit_track_end_supported() {
        muxer.end_at(end).map_err(io::Error::other)?;
    }
    muxer.finish().map_err(io::Error::other)?.sync_all()?;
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

fn time_us(frames: usize, sample_rate: u32) -> io::Result<i64> {
    i64::try_from(frames as u128 * 1_000_000 / u128::from(sample_rate)).map_err(|_| {
        io::Error::new(
            ErrorKind::InvalidInput,
            "PCM duration exceeds the codec timestamp range",
        )
    })
}

#[derive(Default)]
struct Timeline {
    first: Option<i64>,
    last: i64,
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
        Ok(self.last)
    }

    fn end(&self, frames: usize, delay: usize, rate: u32) -> io::Result<i64> {
        let first = self.first.ok_or_else(|| {
            io::Error::new(
                ErrorKind::UnexpectedEof,
                "AAC encoder returned no audio packets",
            )
        })?;
        // Some encoders expose delay in the format, some in negative PTS.
        // Do not count it twice or cut off a flush packet for unreported delay.
        let priming = time_us(delay, rate)?.max(first.saturating_neg());
        let end = time_us(frames, rate)?.saturating_add(priming);
        let full = self
            .last
            .checked_add(time_us(AAC_FRAMES, rate)?)
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "AAC end timestamp overflow"))?;
        // A one-microsecond rounding difference at the input boundary can
        // otherwise turn the last delayed access unit into a zero-tick sample.
        Ok(if end - self.last >= time_us(1, rate)? {
            end.min(full)
        } else {
            full
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_slots_never_split_a_stereo_frame() {
        assert_eq!(frames_in_slot(2047, 4).unwrap(), 511);
        assert!(frames_in_slot(3, 4).is_err());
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
