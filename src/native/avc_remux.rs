//! Inspect video tracks or copy a sync-aligned H.264 selection and premixed AAC without decoding.

use super::CodecColorTransfer;
use std::{io, ops::Range};

/// Compression format of the video track selected by [`video_clip_window`].
/// Android API 28+, feature `media-codec`. This does not imply decoder availability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VideoCodec {
    /// H.264 / AVC (`video/avc`).
    Avc,
    /// H.265 / HEVC (`video/hevc`).
    Hevc,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn unsupported(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, message)
}

fn check_video_format(
    codec: VideoCodec,
    profile: Option<i32>,
    transfer: Option<CodecColorTransfer>,
) -> io::Result<()> {
    // MediaCodecInfo profile numbers are codec-specific: 2 is HEVC Main 10
    // but also ordinary AVC Main. An absent profile does not imply Main 10.
    const HEVC_PROFILE_MAIN: i32 = 1;
    if codec == VideoCodec::Hevc && profile.is_some_and(|p| p > 0 && p != HEVC_PROFILE_MAIN) {
        return Err(unsupported("expected HEVC Main (8-bit SDR), not Main 10 or another profile"));
    }
    if matches!(transfer, Some(CodecColorTransfer::Pq | CodecColorTransfer::Hlg)) {
        return Err(unsupported("HDR video requires tone mapping; use an SDR source"));
    }
    Ok(())
}

fn reordered() -> io::Error {
    invalid("AVC timestamps must increase strictly; re-encode reordered B-frames before remuxing")
}

// Android reports the duration of the coded media, but the extractor
// reports its samples on the edited presentation clock. A negative first
// timestamp belongs to decoder preroll; a positive one is a leading gap.
fn picture_window(duration_us: u64, first_us: i64) -> io::Result<Range<u64>> {
    let start = first_us.max(0) as u64;
    let end = duration_us.checked_add_signed(first_us)
        .filter(|&end| end > start && end <= i64::MAX as u64)
        .ok_or_else(|| invalid("video has no visible duration or its timestamps overflow"))?;
    Ok(start..end)
}

fn audio_preroll(first: i64, delay: Option<i32>, rate: u64, span: u64) -> io::Result<u64> {
    // Android can expose the same edit as negative PTS, encoder-delay or both.
    if first > 0 {
        return Err(invalid("the AAC presentation must start at zero"));
    }
    let frames = u64::try_from(delay.unwrap_or(0)).map_err(|_| invalid("negative AAC delay"))?;
    let tagged = frames * 1_000_000 / rate;
    let early = first.unsigned_abs();
    if tagged != 0 && early != 0 && tagged.abs_diff(early) > 1 {
        return Err(invalid("inconsistent AAC preroll and encoder delay"));
    }
    let preroll = tagged.max(early);
    if preroll > i64::MAX as u64 - span {
        return Err(invalid("AAC media duration overflow"));
    }
    Ok(preroll)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Track {
    Video,
    Audio,
}

#[derive(Default)]
struct Timeline {
    video_count: u64,
    video_last: u64,
    video_step: u64,
    audio_last: Option<u64>,
    preroll_us: u64,
}

impl Timeline {
    // The video clock is absolute. The AAC media clock includes decoder
    // preroll, but its presentation clock and progress start at the cut.
    fn next(
        &mut self,
        range: &Range<u64>,
        video: Option<u64>,
        audio: Option<u64>,
        max_audio_step: u64,
    ) -> io::Result<Option<(Track, u64)>> {
        let duration = range.end - range.start;
        let v = video
            .unwrap_or(range.end)
            .checked_sub(range.start)
            .ok_or_else(reordered)?;
        let audio_end = duration + self.preroll_us;
        let a = audio.unwrap_or(audio_end).min(audio_end);
        if let Some(last) = self.audio_last {
            if a <= last {
                return Err(invalid("AAC timestamps must increase strictly"));
            }
            if a - last > max_audio_step {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "AAC has a gap or ends before the selected range is covered",
                ));
            }
        }
        if v >= duration && a >= audio_end {
            return Ok(None);
        }
        if v + self.preroll_us <= a {
            if self.video_count != 0 && v <= self.video_last {
                return Err(reordered());
            }
            // A first frame after zero (a track starting at 33 ms) is not
            // a frame interval; it must not widen the EOF tolerance.
            self.video_step = if self.video_count == 0 { 0 } else { v - self.video_last };
            self.video_last = v;
            self.video_count += 1;
            Ok(Some((Track::Video, v)))
        } else {
            self.audio_last = Some(a);
            Ok(Some((Track::Audio, a)))
        }
    }

    // NDK advance reports both EOF and read failures as false. Where available,
    // use MP4's exact frame count for a walk from zero. For a suffix, reject an
    // unexplained gap rather than making a truncated stream appear complete.
    fn check_video_eof(
        &self,
        range: &Range<u64>,
        duration_us: u64,
        frames: Option<i32>,
        fps: Option<i32>,
    ) -> io::Result<()> {
        let frames = frames.filter(|&n| n > 0);
        let complete = if let Some(count) = frames.filter(|_| range.start == 0) {
            self.video_count == count as u64
        } else {
            let nominal = match (frames, fps.filter(|&n| n > 0)) {
                (Some(n), _) => duration_us.div_ceil(n as u64),
                (_, Some(n)) => 1_000_000u64.div_ceil(n as u64),
                _ => 0,
            };
            let tail = range.end - range.start - self.video_last;
            tail <= self.video_step.max(nominal).saturating_mul(2)
        };
        if !complete {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "AVC ended before the selected range was covered",
            ));
        }
        Ok(())
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::{check_video_format, invalid, reordered, unsupported, Timeline, Track, VideoCodec};
    use crate::native::{
        mp4_explicit_track_end_supported, AacMediaExtractor, AtomicAvcAacMp4Muxer,
        AvcMediaExtractor, AvcSyncSeek, CodecFormat, ExtractedSample, MediaContainerError,
        Mp4VideoOrientation,
    };
    use std::{ffi::OsStr, fs::File, io, ops::Range, time::Duration};

    /// Coded dimensions, reported duration and clockwise playback rotation of an AVC track.
    /// Android API 28+, feature `media-codec`. Width and height are not swapped for rotation.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct AvcClipInfo {
        pub width: u32,
        pub height: u32,
        /// Android track duration, including any pre-zero reference pictures.
        /// For a visible edit range use [`avc_clip_window`].
        pub duration_us: u64,
        /// Clockwise degrees: 0, 90, 180 or 270.
        pub rotation: i32,
    }

    /// Coded dimensions, duration, rotation and codec of the first video track.
    /// Android API 28+, feature `media-codec`. Width and height are not swapped for rotation.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct VideoClipInfo {
        pub width: u32,
        pub height: u32,
        /// Android track duration, including any pre-zero reference pictures.
        /// Use the interval from [`video_clip_window`] for the visible duration.
        pub duration_us: u64,
        /// Clockwise degrees: 0, 90, 180 or 270.
        pub rotation: i32,
        pub codec: VideoCodec,
    }

    fn container(error: MediaContainerError) -> io::Error {
        match error {
            MediaContainerError::Io(error) => error,
            MediaContainerError::Unsupported => io::Error::new(
                io::ErrorKind::Unsupported,
                "Android media extractor (API 28+) or MP4 muxer unavailable",
            ),
            MediaContainerError::InvalidFile => invalid("expected a nonempty regular media file"),
            MediaContainerError::InvalidTimestamp => io::Error::new(
                io::ErrorKind::InvalidInput,
                "the requested time must fit in signed 64-bit microseconds",
            ),
            MediaContainerError::InvalidFormat => {
                invalid("invalid container or incompatible AVC/AAC track format")
            }
            MediaContainerError::EncryptedSample => {
                invalid("expected unencrypted media samples")
            }
            MediaContainerError::InvalidPacket => {
                invalid("invalid media sample, timestamp or video framing")
            }
            other => io::Error::other(other),
        }
    }

    fn select_first_avc(source: &mut AvcMediaExtractor) -> Result<Option<CodecFormat>, MediaContainerError> {
        for index in 0..source.track_count() {
            match source.select_avc_track(index) {
                Ok(format) => return Ok(Some(format)),
                Err(MediaContainerError::InvalidFormat) => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    fn open_video(file: File) -> io::Result<(AvcMediaExtractor, CodecFormat)> {
        let len = file.metadata()?.len();
        let mut source = AvcMediaExtractor::new(file, 0, len).map_err(container)?;
        let format = select_first_avc(&mut source).map_err(container)?
            .ok_or_else(|| invalid("expected an MP4 with an AVC (H.264) video track"))?;
        Ok((source, format))
    }

    // Legacy preview looks for the first AVC track. Otherwise use the first
    // video/* track, even if unsupported: decode_aac_pcm16 aligns to that track.
    pub(in crate::native) fn open_video_source(
        file: File,
        avc_only: bool,
    ) -> io::Result<(AvcMediaExtractor, CodecFormat, VideoCodec)> {
        let len = file.metadata()?.len();
        let mut source = AvcMediaExtractor::new(file, 0, len).map_err(io::Error::other)?;
        if avc_only {
            let format = select_first_avc(&mut source).map_err(io::Error::other)?
                .ok_or_else(|| unsupported("file has no H.264 video track"))?;
            return Ok((source, format, VideoCodec::Avc));
        }
        for index in 0..source.track_count() {
            let mut track = source.track_format(index).map_err(io::Error::other)?;
            let mime = track.mime().ok_or_else(|| invalid("missing track MIME type"))?;
            let (format, codec) = match mime.to_bytes() {
                b"video/avc" => (source.select_avc_track(index), VideoCodec::Avc),
                b"video/hevc" => (source.select_hevc_track(index), VideoCodec::Hevc),
                m if m.starts_with(b"video/") => {
                    return Err(unsupported("expected AVC or HEVC as the first video track"));
                }
                m if !m.contains(&b'/') => return Err(invalid("invalid track MIME type")),
                _ => continue,
            };
            let format = format.map_err(io::Error::other)?;
            check_video_format(codec, format.int(c"profile"), format.video_color().transfer)?;
            return Ok((source, format, codec));
        }
        Err(unsupported("file has no video track"))
    }

    fn open_audio(file: File) -> io::Result<(AacMediaExtractor, CodecFormat)> {
        let len = file.metadata()?.len();
        let mut source = AacMediaExtractor::new(file, 0, len).map_err(container)?;
        for index in 0..source.track_count() {
            if source.track_format(index).map_err(container)?.is_aac() {
                let format = source.select_aac_track(index).map_err(container)?;
                return Ok((source, format));
            }
        }
        Err(invalid("expected an M4A with an AAC audio track"))
    }

    fn duration(format: &CodecFormat) -> io::Result<u64> {
        format
            .reported_duration()
            .map_err(io::Error::other)?
            .filter(|d| !d.is_zero())
            .map(|d| d.as_micros() as u64)
            .ok_or_else(|| invalid("expected a positive MP4 track duration"))
    }

    fn orientation(format: &CodecFormat) -> io::Result<Mp4VideoOrientation> {
        match format.int(c"rotation-degrees").unwrap_or(0).rem_euclid(360) {
            0 => Ok(Mp4VideoOrientation::Deg0),
            90 => Ok(Mp4VideoOrientation::Deg90),
            180 => Ok(Mp4VideoOrientation::Deg180),
            270 => Ok(Mp4VideoOrientation::Deg270),
            _ => Err(invalid("MP4 rotation must be a multiple of 90 degrees")),
        }
    }

    /// Read the first AVC track's size, coded duration and rotation from a regular MP4 file.
    /// Android API 28+, feature `media-codec`; no permission needed for an open file.
    /// Reads metadata only. Use [`avc_clip_window`] to place the clip on a timeline.
    #[doc(alias = "video info")]
    pub fn avc_clip_info(file: File) -> io::Result<AvcClipInfo> {
        let (_, format) = open_video(file)?;
        clip_info(&format)
    }

    /// Read AVC metadata and the visible source interval in absolute microseconds.
    /// Android API 28+, feature `media-codec`; no permission needed for an open file.
    /// On a worker, pass a regular MP4 file with an unencrypted first video sample.
    /// The interval assumes one continuous edit at normal speed: Android's coded
    /// duration shifted by the first PTS, with any pre-zero part excluded. It
    /// does not reconstruct multi-edit timelines or verify a truncated tail.
    /// Add `visible.start` to relative cursor times before seeking or remuxing.
    ///
    /// ```no_run
    /// use lutin_android_bridge::native::{avc_clip_window, AvcSegment};
    /// use std::{fs::File, io};
    /// fn whole_clip(file: File) -> io::Result<AvcSegment> {
    ///     let (_, visible) = avc_clip_window(file.try_clone()?)?;
    ///     Ok(AvcSegment { file, start_us: visible.start,
    ///         duration_us: visible.end - visible.start })
    /// }
    /// ```
    #[doc(alias = "video timeline")]
    pub fn avc_clip_window(file: File) -> io::Result<(AvcClipInfo, Range<u64>)> {
        let (video, format) = open_video(file)?;
        let info = clip_info(&format)?;
        Ok((info, visible_window(video, info.duration_us)?))
    }

    /// Read AVC (H.264) or HEVC (H.265) metadata and the visible range in absolute microseconds.
    /// Android API 28+, feature `media-codec`; no permission needed for an open file.
    /// On a worker, pass a regular MP4 file with an unencrypted first video sample.
    /// Uses the first `video/*` track, as in [`crate::native::decode_aac_pcm16`];
    /// an unsupported first video track is an error, not a reason to try the next.
    ///
    /// For SDR video. Rejects PQ/HLG transfer and HEVC profiles other than Main
    /// (8-bit) when reported by Android. Missing profile or transfer metadata
    /// is allowed. This does not inspect the bitstream to verify bit depth or
    /// dynamic range, or check whether the device can decode the track.
    ///
    /// As with [`avc_clip_window`], the range assumes one continuous normal-speed
    /// edit. It shifts the coded duration by the first presentation timestamp
    /// and excludes pre-zero pictures. Add `visible.start` to relative seek times.
    ///
    /// ```no_run
    /// use lutin_android_bridge::native::{video_clip_window, VideoCodec};
    /// use std::{fs::File, io};
    /// fn inspect(file: File) -> io::Result<(VideoCodec, u64)> {
    ///     let (info, visible) = video_clip_window(file)?;
    ///     Ok((info.codec, visible.end - visible.start))
    /// }
    /// ```
    #[doc(alias = "hevc")]
    #[doc(alias = "h265")]
    #[doc(alias = "video metadata")]
    pub fn video_clip_window(file: File) -> io::Result<(VideoClipInfo, Range<u64>)> {
        let (video, format, codec) = super::open_video_source(file, false)?;
        let info = video_info(&format, codec)?;
        Ok((info, visible_window(video, info.duration_us)?))
    }

    fn visible_window(mut video: AvcMediaExtractor, duration_us: u64) -> io::Result<Range<u64>> {
        let first = video.peek_sample().map_err(container)?
            .ok_or_else(|| invalid("video track has no samples"))?;
        super::picture_window(duration_us, first.presentation_time_us)
    }

    fn clip_info(format: &CodecFormat) -> io::Result<AvcClipInfo> {
        let info = video_info(format, VideoCodec::Avc)?;
        Ok(AvcClipInfo {
            width: info.width,
            height: info.height,
            duration_us: info.duration_us,
            rotation: info.rotation,
        })
    }

    fn video_info(format: &CodecFormat, codec: VideoCodec) -> io::Result<VideoClipInfo> {
        let dimension = |key| {
            format
                .int(key)
                .filter(|&v| v > 0)
                .map(|v| v as u32)
                .ok_or_else(|| invalid("missing or invalid video dimensions"))
        };
        Ok(VideoClipInfo {
            width: dimension(c"width")?,
            height: dimension(c"height")?,
            duration_us: duration(format)?,
            rotation: orientation(format)? as i32,
            codec,
        })
    }

    /// Find the actual keyframe time at or before `time_us` on the first AVC track.
    /// Android API 28+, feature `media-codec`; use a regular file on a worker thread.
    /// Returns an error if no nonnegative sync time qualifies. A delayed first
    /// keyframe does not imply a keyframe at zero.
    #[doc(alias = "keyframe")]
    pub fn avc_sync_before(file: File, time_us: u64) -> io::Result<u64> {
        let (mut video, _) = open_video(file)?;
        // Seek directly: negative preroll does not preclude a later cut.
        // Neither a pre-zero sync nor a future frame clamped by Android
        // represents an actual keyframe at the requested position.
        video
            .seek_sync(Duration::from_micros(time_us), AvcSyncSeek::Previous)
            .map_err(container)?
            .and_then(|sample| u64::try_from(sample.presentation_time_us).ok())
            .filter(|&actual| actual <= time_us)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "no AVC keyframe at or before this time",
                )
            })
    }

    // Lossless copying cannot keep samples an MP4 edit list places before
    // zero: the output writer has no edit list for them.
    fn sample_time(sample: ExtractedSample) -> io::Result<u64> {
        u64::try_from(sample.presentation_time_us).map_err(|_| {
            invalid("samples before time zero (MP4 edit list) cannot be copied without re-encoding")
        })
    }

    fn head_time(sample: Option<ExtractedSample>) -> io::Result<Option<u64>> {
        sample.map(sample_time).transpose()
    }

    fn sample_buffer(buffer: &mut Vec<u8>, len: usize) -> io::Result<&mut [u8]> {
        if len > 16 * 1024 * 1024 {
            return Err(invalid(
                "encoded sample exceeds the 16 MiB remux buffer limit",
            ));
        }
        if buffer.len() < len {
            buffer
                .try_reserve_exact(len - buffer.len())
                .map_err(|error| io::Error::new(io::ErrorKind::OutOfMemory, error))?;
            buffer.resize(len, 0);
        }
        Ok(&mut buffer[..len])
    }

    fn check_aac(format: &CodecFormat, first: i64, span: u64) -> io::Result<(u64, u64)> {
        let rate = format
            .int(c"sample-rate")
            .filter(|&r| r > 0)
            .ok_or_else(|| invalid("missing AAC sample rate"))? as u64;
        let config = format
            .buffer_len(c"csd-0", 65_536)
            .map_err(io::Error::other)?;
        if format.int(c"is-adts").unwrap_or(0) != 0
            || !matches!(format.int(c"channel-count"), Some(1 | 2))
            || !matches!(config, Some(2..))
        {
            return Err(invalid(
                "expected mono or stereo AAC with M4A codec configuration",
            ));
        }
        // Mixing rounds to PCM frames; the M4A timescale can round once more.
        let rounding = 2_000_000u64.div_ceil(rate);
        if duration(format)? + rounding < span {
            return Err(invalid("mix AAC for the full selection before remuxing"));
        }
        // AAC-LC covers up to 1024 PCM frames. Allow HE-AAC's doubled output
        // where the extractor does not explicitly identify the LC profile.
        let profile = format
            .int(c"aac-profile")
            .or_else(|| format.int(c"profile"));
        let frames = if profile == Some(2) { 1024u64 } else { 2048 };
        let preroll = super::audio_preroll(first, format.int(c"encoder-delay"), rate, span)?;
        Ok(((frames * 1_000_000).div_ceil(rate) + rounding, preroll))
    }

    /// Trim AVC video and replace its soundtrack with premixed AAC in an atomic MP4 export.
    /// Android API 30+ for explicit track ends, feature `media-codec`. No permission
    /// is needed for app-owned files. Run on a worker with two stable regular files.
    ///
    /// `range_us` is a nonempty, half-open range on the first AVC track. Use
    /// [`avc_sync_before`] to choose an exact keyframe start. A range starting at
    /// zero may include a delay if the first frame is a sync frame inside the
    /// selection. Such an export is published only if Android reads back that
    /// exact first frame timestamp. Pre-zero AVC samples cannot be copied;
    /// start at a nonnegative sync frame instead.
    /// The first AAC track of `audio` must be mono or stereo M4A covering the
    /// selection from zero. Negative-PTS preroll and reported encoder delay are
    /// preserved as one MP4 edit, not decoded or guessed from the audio. Both
    /// presentations end at the selected duration, subject to MP4 timescale
    /// rounding. Reordered AVC B-frames cannot be copied by this writer.
    /// One shared sample buffer is limited to 16 MiB.
    /// Android does not distinguish premature end from EOF. If an exact frame count
    /// is unavailable for the selection, a final video hold longer than twice the
    /// larger of the nominal and last observed frame intervals is rejected.
    ///
    /// `target` is a single name in the open app-private `directory`. Cancellation
    /// before finalization returns `Interrupted` without publishing. `progress` reports
    /// relative microseconds, reaching the duration only after successful publication.
    /// A directory sync failure after publication does not roll back the replacement.
    #[doc(alias = "replace audio")]
    #[doc(alias = "trim video")]
    pub fn remux_avc_with_aac(
        video: File,
        audio: File,
        directory: &File,
        target: &OsStr,
        range_us: Range<u64>,
        canceled: impl Fn() -> bool,
        mut progress: impl FnMut(u64),
    ) -> io::Result<()> {
        let check_cancel = || {
            if canceled() {
                Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "MP4 export canceled",
                ))
            } else {
                Ok(())
            }
        };
        check_cancel()?;
        if !mp4_explicit_track_end_supported() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "precise MP4 trimming requires Android API 30+",
            ));
        }
        let (mut video, video_format) = open_video(video)?;
        let video_duration = duration(&video_format)?;
        let first = video.peek_sample().map_err(container)?
            .ok_or_else(|| invalid("AVC track has no samples"))?;
        let bounds = super::picture_window(video_duration, first.presentation_time_us)?;
        if range_us.is_empty() || range_us.end > bounds.end {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "choose a nonempty range inside the AVC track",
            ));
        }
        let span = range_us.end - range_us.start;
        let mut video_head = Some(first).filter(|s| {
            range_us.start == 0 || u64::try_from(s.presentation_time_us).ok() == Some(range_us.start)
        });
        // Only a freshly selected track can establish a leading gap. Seeking
        // past negative preroll must still land on the exact requested sync.
        let from_start = video_head.is_some_and(|s| s.presentation_time_us >= 0);
        if !from_start {
            video_head = video
                .seek_sync(Duration::from_micros(range_us.start), AvcSyncSeek::Closest)
                .map_err(container)?;
        }
        let video_delay_us = match head_time(video_head.filter(|s| s.is_sync))? {
            Some(time) if time == range_us.start => 0,
            Some(time) if from_start && time < range_us.end => time,
            _ => return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "start on an AVC keyframe; align with avc_sync_before",
            )),
        };
        check_cancel()?;
        let (mut audio, audio_format) = open_audio(audio)?;
        let origin = audio.sample_time_us().map_err(container)?;
        let (max_audio_step, preroll_us) = check_aac(&audio_format, origin, span)?;
        let mut audio_head = audio.peek_sample_from(origin).map_err(container)?;
        check_cancel()?;
        let mut muxer = AtomicAvcAacMp4Muxer::new_with_orientation(
            directory,
            target,
            &video_format,
            &audio_format,
            orientation(&video_format)?,
        )
        .map_err(container)?;
        let mut buffer = Vec::new();
        let mut timeline = Timeline {
            preroll_us,
            ..Timeline::default()
        };
        let mut reported = None;
        while let Some((track, pts)) = timeline.next(
            &range_us,
            head_time(video_head)?,
            head_time(audio_head)?,
            max_audio_step,
        )? {
            check_cancel()?;
            let expected = match track {
                Track::Video => video_head,
                Track::Audio => audio_head,
            }
            .ok_or_else(|| invalid("missing selected sample"))?;
            let bytes = sample_buffer(&mut buffer, expected.len)?;
            let read = match track {
                Track::Video => video.read_sample(bytes),
                Track::Audio => audio.read_sample_from(origin, bytes),
            }
            .map_err(container)?;
            if read != Some(expected) {
                return Err(invalid("media sample changed during export"));
            }
            match track {
                Track::Video => {
                    muxer
                        .write_video_sample(bytes, pts as i64, expected.is_sync)
                        .map_err(container)?;
                    video_head = video.peek_sample().map_err(container)?;
                }
                Track::Audio => {
                    muxer
                        .write_audio_sample(bytes, pts as i64, expected.is_sync)
                        .map_err(container)?;
                    audio_head = audio.peek_sample_from(origin).map_err(container)?;
                }
            }
            let pts = match track {
                Track::Video => pts,
                Track::Audio => pts.saturating_sub(preroll_us),
            };
            if reported != Some(pts) {
                progress(pts);
                reported = Some(pts);
            }
        }
        check_cancel()?;
        if video_head.is_none() {
            timeline.check_video_eof(
                &range_us,
                video_duration,
                // A seek to zero may have skipped negative preroll, in which
                // case the full track count does not describe this selection.
                video_format.int(c"frame-count").filter(|_| from_start || range_us.start != 0),
                video_format.int(c"frame-rate"),
            )?;
        } else {
            // A reference picture beyond the cut can precede in-range B-frames
            // in decode order. Look ahead one AVC decoded picture buffer (up to
            // 16 frames) without staging those payloads or scanning the rest.
            for _ in 0..16 {
                check_cancel()?;
                video.skip_sample().map_err(container)?;
                let Some(sample) = video.peek_sample().map_err(container)? else {
                    break;
                };
                if sample_time(sample)? < range_us.end {
                    return Err(reordered());
                }
                if sample.is_sync {
                    break;
                }
            }
        }
        // The AAC media duration includes the edit's preroll, not a longer movie.
        muxer.end_video_at(span as i64).map_err(container)?;
        muxer
            .end_audio_at((span + preroll_us) as i64)
            .map_err(container)?;
        check_cancel()?;
        muxer
            .finish_with_audio_edit(preroll_us, span, |file| {
                // A muxer may normalize a nonzero first PTS. Check the actual
                // staged movie after the AAC edit, before replacing the target.
                if video_delay_us != 0 {
                    let (mut output, _) = open_video(file)?;
                    let first = output.peek_sample().map_err(container)?;
                    if head_time(first.filter(|s| s.is_sync))? != Some(video_delay_us) {
                        return Err(io::Error::new(
                            io::ErrorKind::Unsupported,
                            "MP4 did not preserve the AVC delay; cut at the first keyframe instead",
                        ));
                    }
                }
                Ok(())
            })
            .map_err(io::Error::other)?;
        progress(span);
        Ok(())
    }
}

#[cfg(target_os = "android")]
pub(super) use android::open_video_source;
#[cfg(target_os = "android")]
pub use android::{
    avc_clip_info, avc_clip_window, avc_sync_before, remux_avc_with_aac, video_clip_window,
    AvcClipInfo, VideoClipInfo,
};

#[cfg(test)]
mod tests {
    use super::{Timeline, Track::*};

    #[test]
    fn profile_numbers_depend_on_codec_and_missing_tags_do_not_imply_hdr() {
        use super::{check_video_format, CodecColorTransfer::*, VideoCodec::*};
        use std::io::ErrorKind::Unsupported;

        check_video_format(Avc, Some(2), Some(SdrVideo)).unwrap();
        check_video_format(Hevc, Some(1), None).unwrap();
        check_video_format(Hevc, None, None).unwrap();
        for profile in [2, 4, 4096, 8192] {
            assert_eq!(check_video_format(Hevc, Some(profile), None).unwrap_err().kind(), Unsupported);
        }
        for transfer in [Pq, Hlg] {
            assert_eq!(check_video_format(Hevc, None, Some(transfer)).unwrap_err().kind(), Unsupported);
        }
    }

    #[test]
    fn visible_window_excludes_reference_frames_and_preserves_delayed_sync_times() {
        use super::picture_window;
        assert_eq!(picture_window(2_250_000, -250_000).unwrap(), 0..2_000_000);
        assert_eq!(picture_window(1_916_666, 120_036).unwrap(), 120_036..2_036_702);
        assert_eq!(picture_window(1_000, 0).unwrap(), 0..1_000);
        assert!(picture_window(1_000, -1_000).is_err());
        assert!(picture_window(1_000, i64::MAX).is_err());
        assert!(picture_window(1_000, i64::MIN).is_err());
    }

    #[test]
    fn merges_relative_times_and_excludes_both_track_ends() {
        let mut t = Timeline::default();
        let range = 100..150;
        for (v, a, expected) in [
            (Some(100), Some(0), Some((Video, 0))),
            (Some(130), Some(0), Some((Audio, 0))),
            (Some(130), Some(20), Some((Audio, 20))),
            (Some(130), Some(40), Some((Video, 30))),
            (Some(150), Some(40), Some((Audio, 40))),
            (Some(150), Some(50), None),
        ] {
            assert_eq!(t.next(&range, v, a, 20).unwrap(), expected);
        }
        assert!(t.check_video_eof(&range, 150, None, None).is_ok());
    }

    #[test]
    fn preroll_is_copied_once_and_does_not_displace_the_last_audio_packet() {
        let offset = |first, tag| super::audio_preroll(first, tag, 48_000, 1_000);
        assert_eq!(offset(-42_666, Some(2048)).unwrap(), 42_666);
        assert_eq!(offset(0, Some(2048)).unwrap(), 42_666);
        assert_eq!(offset(-42_666, None).unwrap(), 42_666);
        assert!(offset(1, None).is_err());
        assert!(offset(-42_666, Some(1024)).is_err());
        let mut t = Timeline {
            preroll_us: 42_666,
            ..Timeline::default()
        };
        let range = 500..1_500;
        for (v, a, expected) in [
            (Some(500), Some(0), Some((Audio, 0))),
            (Some(500), Some(21_333), Some((Audio, 21_333))),
            (Some(500), Some(42_666), Some((Video, 0))),
            (None, Some(42_666), Some((Audio, 42_666))),
            (None, None, None),
        ] {
            assert_eq!(t.next(&range, v, a, 21_334).unwrap(), expected);
        }
    }

    #[test]
    fn first_frame_after_zero_keeps_its_offset_and_eof_tolerance() {
        let mut t = Timeline {
            preroll_us: 21_333,
            ..Timeline::default()
        };
        let range = 0..100_000;
        for (a, expected) in [
            (0, (Audio, 0)),
            (21_333, (Audio, 21_333)),
            (42_666, (Audio, 42_666)),
            (63_999, (Video, 40_000)),
        ] {
            assert_eq!(t.next(&range, Some(40_000), Some(a), 21_334).unwrap(), Some(expected));
        }
        assert_eq!(t.video_step, 0);
        // The leading gap is not evidence that the last frame covers 60 ms.
        assert!(t.check_video_eof(&range, range.end, None, None).is_err());
        assert!(t.check_video_eof(&range, range.end, None, Some(30)).is_ok());
    }

    #[test]
    fn rejects_reordered_frames_and_early_eof() {
        let mut t = Timeline::default();
        let range = 0..1_000_000;
        t.next(&range, Some(0), Some(0), 21_334).unwrap();
        t.next(&range, Some(80_000), Some(0), 21_334).unwrap();
        assert!(t.next(&range, Some(80_000), None, 21_334).is_err());
        t.next(&range, Some(80_000), Some(21_333), 21_334).unwrap();
        assert!(t.next(&range, Some(80_000), Some(21_333), 21_334).is_err());
        let mut t = Timeline::default();
        t.next(&range, Some(0), None, 21_334).unwrap();
        t.next(&range, Some(80_000), None, 21_334).unwrap();
        assert!(t
            .next(&range, Some(40_000), None, 21_334)
            .unwrap_err()
            .to_string()
            .contains("B-frames"));
        assert!(t
            .check_video_eof(&range, range.end, Some(25), Some(25))
            .is_err());
        assert!(t
            .check_video_eof(&range, range.end, None, Some(25))
            .is_err());
    }
}
