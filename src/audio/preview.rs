use super::Pcm16Source;
use std::io;

/// Play a selection of interleaved mono or stereo PCM16 on a worker thread (Android API 26+).
///
/// Pass just the selected samples, at their original sample rate in Hz. The stream
/// must accept that exact format. No permission or Cargo feature is required;
/// the caller manages audio focus. This does not change device volume.
///
/// Both callbacks run on the calling thread and should return promptly. `progress`
/// receives increasing frame counts relative to the start of the slice, not the
/// number queued. It conservatively tracks the presentation timestamp, falling
/// back to the output endpoint's read position when unavailable. Underruns can
/// delay progress. Normal completion reports the full frame count.
///
/// An empty selection or cancellation returns `Ok(())` without forcing a final
/// progress update. Playback stalls time out. Non-Android playback returns
/// [`io::ErrorKind::Unsupported`]. See [`play_pcm16_stream`] for on-demand rendering.
#[doc(alias = "preview")]
#[doc(alias = "playback")]
pub fn play_pcm16(
    sample_rate: u32,
    channels: u16,
    samples: &[i16],
    canceled: impl Fn() -> bool,
    progress: impl FnMut(u64),
) -> io::Result<()> {
    play(
        sample_rate,
        channels,
        Pcm16Source::Slice(samples),
        canceled,
        progress,
    )
}

/// Plays mono or stereo PCM16 rendered in blocks on a worker thread (Android API 26+).
///
/// Supply the sample rate in Hz and total output `frames`. `render` receives the
/// first output frame (starting at zero) and a zeroed slice of whole interleaved
/// frames. Calls are consecutive, advancing by `block.len() / channels` frames.
/// Rendering runs ahead of playback with bounded storage. All callbacks run on
/// the calling thread, never on the real-time audio thread. Return promptly to
/// avoid underruns. A render error ends playback and is returned to the caller.
///
/// As in [`play_pcm16`], `progress` tracks played frames, not queued frames.
/// Empty input or cancellation returns `Ok(())` without forcing a final update.
/// Playback stalls time out; non-Android playback returns [`io::ErrorKind::Unsupported`].
/// No permission or Cargo feature is required. The caller manages audio focus.
///
/// ```no_run
/// use lutin_android_bridge::{audio::{mix_stereo_pcm16, play_pcm16_stream, PcmLayer}, task::TaskContext};
///
/// fn preview(layers: &[PcmLayer<'_>], frames: u64, ctx: &TaskContext<u64>) -> std::io::Result<()> {
///     play_pcm16_stream(48_000, 2, frames,
///         |start, pcm| mix_stereo_pcm16(layers, 48_000, start, pcm),
///         || ctx.canceled(), |played| { ctx.progress(played); })
/// }
/// ```
#[doc(alias = "preview")]
#[doc(alias = "streaming")]
pub fn play_pcm16_stream(
    sample_rate: u32,
    channels: u16,
    frames: u64,
    mut render: impl FnMut(u64, &mut [i16]) -> io::Result<()>,
    canceled: impl Fn() -> bool,
    progress: impl FnMut(u64),
) -> io::Result<()> {
    play(
        sample_rate,
        channels,
        Pcm16Source::stream(frames, &mut render),
        canceled,
        progress,
    )
}

fn play(
    sample_rate: u32,
    channels: u16,
    source: Pcm16Source<'_>,
    canceled: impl Fn() -> bool,
    progress: impl FnMut(u64),
) -> io::Result<()> {
    let channels = usize::from(channels);
    if sample_rate == 0 || sample_rate > i32::MAX as u32 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "PCM16 needs a positive sample rate that fits in an AAudio int32",
        ));
    }
    if !matches!(channels, 1 | 2) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "provide whole interleaved PCM16 frames with one or two channels",
        ));
    }
    let frames = source.frames(channels)?;
    if frames == 0 || canceled() {
        return Ok(());
    }
    #[cfg(target_os = "android")]
    {
        play_android(sample_rate, channels, frames, source, canceled, progress)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = progress;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "PCM16 playback requires Android API 26+",
        ))
    }
}

// Limit each pass to the initial free space so even a slow renderer returns
// control to the playback clock. A false result means cancellation.
#[cfg(any(target_os = "android", test))]
fn refill(
    producer: &mut super::PcmProducer<i16>,
    source: &mut Pcm16Source<'_>,
    total: u64,
    submitted: &mut u64,
    canceled: &impl Fn() -> bool,
) -> io::Result<bool> {
    let mut room = producer.free_frames();
    while *submitted < total && room != 0 {
        if canceled() {
            return Ok(false);
        }
        let block = source.block(*submitted, producer.channels())?;
        if canceled() {
            return Ok(false);
        }
        let written = producer.push(block).map_err(io::Error::other)?;
        if written == 0 {
            break;
        }
        *submitted += written as u64;
        room = room.saturating_sub(written);
    }
    Ok(true)
}

#[cfg(target_os = "android")]
fn play_android(
    sample_rate: u32,
    channels: usize,
    total: u64,
    mut source: Pcm16Source<'_>,
    canceled: impl Fn() -> bool,
    mut progress: impl FnMut(u64),
) -> io::Result<()> {
    use super::{open_output, AudioError, AudioUsage, OutputConfig, PlaybackState};
    use std::time::{Duration, Instant};

    const POLL: Duration = Duration::from_millis(10);
    const STALL: Duration = Duration::from_secs(3);
    let (mut producer, mut stream) = open_output::<i16>(OutputConfig {
        sample_rate_hz: sample_rate,
        channels,
        ring_frames: 16_384,
        usage: AudioUsage::Media,
    })
    .map_err(io::Error::other)?;
    let mut submitted = 0;
    if !refill(&mut producer, &mut source, total, &mut submitted, &canceled)? || canceled() {
        return stream.close().map_err(io::Error::other);
    }
    stream.request_start().map_err(io::Error::other)?;
    let mut head = Playhead::default();
    let mut reported = 0;
    let mut advanced = Instant::now();
    while !canceled() {
        if let Some(error) = stream.callback_error() {
            return Err(io::Error::other(error));
        }
        // getState alone need not refresh the client state from the server.
        let state = stream
            .wait_state_change(PlaybackState::Unknown, Duration::ZERO)
            .map_err(io::Error::other)?;
        match state {
            PlaybackState::Stopped if reported == total => break,
            PlaybackState::Stopping if reported == total => {}
            // Stop was requested. Some HALs (MMAP, vendor) still report the
            // started state briefly; wait for the transition, bounded by STALL.
            PlaybackState::Starting | PlaybackState::Started if reported == total => {}
            PlaybackState::Starting | PlaybackState::Started if reported < total => {
                if !refill(&mut producer, &mut source, total, &mut submitted, &canceled)? {
                    break;
                }
                let queued = producer.capacity_frames() - producer.free_frames();
                // A concurrent callback fault can close the ring and zero free_frames.
                let rendered = submitted.saturating_sub(queued as u64);
                let queue = stream.sample_native_queue().map_err(io::Error::other)?;
                let played = match stream.playback_timestamp() {
                    Ok(Some(stamp)) => stamp.frame_position,
                    // AAUDIO_ERROR_UNIMPLEMENTED and AAUDIO_ERROR_UNAVAILABLE.
                    Ok(None)
                    | Err(AudioError::Native {
                        code: -890 | -889, ..
                    }) => queue.frames_read,
                    Err(error) => return Err(io::Error::other(error)),
                };
                let position = head.position(total, rendered, queue.frames_written_after, played);
                if state == PlaybackState::Started && position > reported {
                    reported = position;
                    advanced = Instant::now();
                    progress(position);
                    if reported == total {
                        stream.request_stop().map_err(io::Error::other)?;
                    }
                }
            }
            _ => {
                return Err(io::Error::other(format!(
                    "unexpected AAudio state: {state:?}"
                )))
            }
        }
        if advanced.elapsed() >= STALL {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "AAudio playback or stop stalled for three seconds",
            ));
        }
        std::thread::sleep(POLL);
    }
    if reported < total {
        // Stop would drain queued audio on cancellation. Pause and retire instead.
        let _ = stream.request_pause();
    }
    stream.close().map_err(io::Error::other)
}

#[cfg(any(target_os = "android", test))]
#[derive(Default)]
struct Playhead {
    rendered: u64,
    confirmed: u64,
    written: u64,
}

#[cfg(any(target_os = "android", test))]
impl Playhead {
    fn position(&mut self, total: u64, rendered: u64, written: u64, played: u64) -> u64 {
        // The callback releases ring space before AAudio counts its write. A later
        // write advance covers at least the previous ring observation. Freeze that
        // boundary at EOF: subsequent callbacks keep writing silence indefinitely.
        if self.confirmed < total && written > self.written {
            self.confirmed = self.rendered;
            self.written = written;
        }
        self.rendered = rendered;
        // At most this many of the confirmed PCM frames are still pending. Padding
        // in the native queue may delay the estimate but never adds source frames.
        self.confirmed
            .saturating_sub(self.written.saturating_sub(played))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_format_before_opening_and_honors_early_cancel() {
        for (rate, channels) in [(0, 1), (u32::MAX, 1), (48000, 0), (48000, 3), (48000, 2)] {
            let error = play_pcm16(rate, channels, &[1, 2, 3], || false, |_| panic!()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
        play_pcm16(48000, 2, &[1, 2], || true, |_| panic!()).unwrap();
        play_pcm16(48000, 1, &[], || false, |_| panic!()).unwrap();
        play_pcm16_stream(48000, 2, u64::MAX, |_, _| panic!(), || true, |_| panic!()).unwrap();
        play_pcm16_stream(48000, 1, 0, |_, _| panic!(), || false, |_| panic!()).unwrap();
    }

    #[test]
    fn short_ring_pushes_keep_the_unwritten_stereo_tail_across_wraps() {
        let (mut producer, mut consumer) = crate::audio::pcm_ring(1024, 2).unwrap();
        let total = 4103;
        let mut next = 0;
        let mut render = |start, block: &mut [i16]| {
            assert_eq!(start, next);
            assert!(block.len().is_multiple_of(2));
            for (i, sample) in block.iter_mut().enumerate() {
                *sample = (start as usize * 2 + i + 1) as i16;
            }
            next += (block.len() / 2) as u64;
            Ok(())
        };
        let mut source = Pcm16Source::stream(total, &mut render);
        let mut submitted = 0;
        let mut output = vec![0; total as usize * 2];
        for chunk in output.chunks_mut(613 * 2) {
            assert!(refill(&mut producer, &mut source, total, &mut submitted, &|| false).unwrap());
            assert_eq!(consumer.render(chunk).unwrap(), chunk.len() / 2);
        }
        assert_eq!((submitted, next), (total, total));
        assert!(output.into_iter().eq(1..=2 * total as i16));
    }

    #[test]
    fn cancel_during_render_does_not_publish_the_block() {
        let (mut producer, _consumer) = crate::audio::pcm_ring(8, 1).unwrap();
        let canceled = std::cell::Cell::new(false);
        let mut render = |_, _: &mut [i16]| {
            canceled.set(true);
            Ok(())
        };
        let mut source = Pcm16Source::stream(u64::MAX, &mut render);
        let mut submitted = 0;
        assert!(!refill(
            &mut producer,
            &mut source,
            u64::MAX,
            &mut submitted,
            &|| canceled.get()
        )
        .unwrap());
        assert_eq!(submitted, 0);
        assert_eq!(producer.free_frames(), 8);
    }

    #[test]
    fn progress_excludes_in_flight_pcm_and_underruns_and_drains_a_fixed_tail() {
        let mut head = Playhead::default();
        assert_eq!(head.position(100, 40, 0, 0), 0);
        assert_eq!(head.position(100, 40, 40, 10), 10);
        assert_eq!(head.position(100, 40, 80, 80), 40);
        assert_eq!(head.position(100, 100, 80, 80), 40);
        assert_eq!(head.position(100, 100, 150, 110), 60);
        assert_eq!(head.position(100, 100, 190, 149), 99);
        assert_eq!(head.position(100, 100, 230, 150), 100);
    }
}
