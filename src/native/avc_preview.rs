//! Worker-thread video playback and scrubbing into small, owned RGBA frames.
use super::{BufferRotation, Yuv420View, YuvRgbaMatrix};
#[cfg(target_os = "android")]
use super::{
    AppYuvReader, AvcDecodeInput, AvcMediaExtractor, AvcSyncSeek, CodecColorRange,
    CodecColorStandard, CodecFormat, InputResult, MediaCodecError, NativeAvcSurfaceDecoder,
    SurfaceVideoOutput, VideoCodec, YuvFrameWaitError, YuvReaderError,
};
use std::io::{self, Error, ErrorKind};
#[cfg(target_os = "android")]
use std::{
    fs::File,
    time::{Duration, Instant},
};

/// A visible video frame, cropped and rotated for display. Pass `width`,
/// `height` and `rgba` directly to `ui::Picture::from_rgba`.
pub struct VideoPreviewFrame {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA8888 rows with opaque alpha.
    pub rgba: Vec<u8>,
    /// Actual presentation timestamp in microseconds, not the requested time.
    pub time_us: u64,
}

/// Preview only the first H.264 track (API 28+, feature `media-codec`).
/// Use [`VideoPreview`] for files that may contain H.265 instead.
#[cfg(target_os = "android")]
pub struct AvcPreview(VideoPreview);

#[cfg(target_os = "android")]
impl AvcPreview {
    /// Open a regular file on a worker. The first AVC track must be unencrypted.
    /// See [`VideoPreview::open`] for output size and decoder requirements.
    pub fn open(file: File, max_side: u32) -> io::Result<Self> {
        VideoPreview::open_source(file, max_side, true).map(Self)
    }

    /// Read the frame displayed at an absolute source time. See [`VideoPreview::frame_at`].
    pub fn frame_at(&mut self, time_us: u64, canceled: impl Fn() -> bool) -> io::Result<VideoPreviewFrame> {
        self.0.frame_at(time_us, canceled)
    }
}

/// Preview or scrub H.264 (AVC) and H.265 (HEVC) video on a worker (API 28+).
/// Requires `media-codec`, no permission for an open regular file. Reuse the
/// decoder on the same worker. The first video track must be unencrypted and
/// Android must provide a decoder with CPU-readable 8-bit YUV output. Use
/// SDR input: missing color metadata is approximated and HDR is not tone mapped.
/// Pre-zero reference pictures are decoded but never returned.
///
/// ```no_run
/// use lutin_android_bridge::native::{VideoPreview, VideoPreviewFrame};
/// use std::{fs::File, io};
/// fn thumbnail(file: File) -> io::Result<VideoPreviewFrame> {
///     let mut preview = VideoPreview::open(file, 480)?;
///     preview.frame_at(0, || false)
/// }
/// ```
#[cfg(target_os = "android")]
#[doc(alias = "thumbnail")]
#[doc(alias = "scrub")]
#[doc(alias = "H.264")]
#[doc(alias = "H.265")]
#[doc(alias = "HEVC")]
pub struct VideoPreview {
    extractor: AvcMediaExtractor,
    codec: VideoCodec,
    first_seek_us: u64,
    format: CodecFormat,
    matrix: YuvRgbaMatrix,
    rotation: BufferRotation,
    max_side: u32,
    software: bool,
    // The decoder owns its reader. No borrow of the preview or its fields.
    decoder: Option<NativeAvcSurfaceDecoder<'static>>,
    input_ended: bool,
    frames: Frames,
}

// One frame of lookahead gives a display interval even for variable-rate
// video. Never use the extractor's decode order as the presentation order.
#[derive(Default)]
struct Frames {
    current: Option<VideoPreviewFrame>,
    next: Option<VideoPreviewFrame>,
    visible_from: u64,
    origin_us: i64,
    ended: bool,
}

impl Frames {
    fn starting_at(first_us: i64) -> Self {
        // Decode from the actual first sample after open or seek. Shift only
        // negative preroll; a late first frame keeps its container timestamp.
        Self { origin_us: first_us.min(0), ..Self::default() }
    }

    fn display_time(&self, codec_us: i64) -> io::Result<Option<u64>> {
        if codec_us < 0 {
            return Err(Error::new(ErrorKind::InvalidData, "negative video decoder timestamp"));
        }
        // Opposite signs cannot overflow. Pre-zero pictures are references only.
        Ok(u64::try_from(codec_us + self.origin_us).ok())
    }

    fn needs_seek(&self, time: u64) -> bool {
        let latest = self.next.as_ref().or(self.current.as_ref());
        time < self.visible_from
            || (!self.ended && time.saturating_sub(latest.map_or(0, |f| f.time_us)) > 1_000_000)
    }

    fn push(&mut self, frame: VideoPreviewFrame, time: u64) {
        if frame.time_us > time && self.current.is_some() {
            self.next = Some(frame);
        } else {
            // A track can start after zero. Hold its first frame before then.
            self.visible_from = frame.time_us.min(time);
            self.current = Some(frame);
        }
    }

    // Only a frame held over from the previous request can become due here.
    // Its predecessor can back the next lookahead without keeping a spare in Frames.
    fn advance(&mut self, time: u64) -> Option<VideoPreviewFrame> {
        let frame = self.next.take_if(|f| f.time_us <= time)?;
        let previous = self.current.take();
        self.push(frame, time);
        previous
    }

    fn ready(&self, time: u64) -> bool {
        self.ended || self.next.is_some() || self.current.as_ref().is_some_and(|f| f.time_us >= time)
    }

    fn displayed(&self) -> io::Result<&VideoPreviewFrame> {
        self.current.as_ref().ok_or_else(|| {
            Error::new(ErrorKind::UnexpectedEof, "track produced no video frames")
        })
    }

    fn snapshot(&self) -> io::Result<VideoPreviewFrame> {
        let frame = self.displayed()?;
        let mut rgba = Vec::new();
        rgba.try_reserve_exact(frame.rgba.len()).map_err(Error::other)?;
        rgba.extend_from_slice(&frame.rgba);
        Ok(VideoPreviewFrame { rgba, ..*frame })
    }
}

#[cfg(target_os = "android")]
impl VideoPreview {
    /// Open the first video track of a readable, immutable regular file.
    /// The longest output edge is at most `max_side` (nonzero); images are
    /// never enlarged and fit the `Picture` pixel budget. Native decoding is
    /// full size, limited here to 4096 pixels per input edge. Use HEVC Main
    /// for H.265; see [`super::video_clip_window`] for profile checks and time
    /// bounds. Decode a frame to confirm the device returns readable pixels.
    pub fn open(file: File, max_side: u32) -> io::Result<Self> {
        Self::open_source(file, max_side, false)
    }

    pub(super) fn open_source(file: File, max_side: u32, avc_only: bool) -> io::Result<Self> {
        if max_side == 0 {
            return Err(Error::new(ErrorKind::InvalidInput, "max_side must be positive"));
        }
        let (mut extractor, format, codec) = super::avc_remux::open_video_source(file, avc_only)?;
        // The surface decoder configures only geometry and CSD, not rotation.
        let degrees = format.int(c"rotation-degrees").unwrap_or(0).rem_euclid(360);
        let rotation = BufferRotation::from_clockwise_degrees(degrees as u16)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "invalid video rotation"))?;
        let first = extractor.peek_sample().map_err(Error::other)?
            .ok_or_else(|| Error::new(ErrorKind::UnexpectedEof, "empty video track"))?;
        let mut preview = Self {
            extractor,
            codec,
            first_seek_us: u64::try_from(first.presentation_time_us).unwrap_or(0),
            matrix: preview_matrix(&format, None),
            format,
            rotation,
            max_side,
            software: false,
            decoder: None,
            input_ended: false,
            frames: Frames::starting_at(first.presentation_time_us),
        };
        preview.decoder = Some(preview.start()?);
        Ok(preview)
    }

    fn start(&mut self) -> io::Result<NativeAvcSurfaceDecoder<'static>> {
        let size = self.format.video_frame_geometry().map_err(Error::other)?;
        if size.width.max(size.height) > 4096 {
            return Err(Error::new(ErrorKind::Unsupported, "video decoder supports up to 4096 per edge"));
        }
        // YUV_420_888 reader dimensions must be even. Each actual image
        // supplies its own visible crop, independent of these defaults.
        let reader = || {
            AppYuvReader::new(
                size.width.next_multiple_of(2) as i32,
                size.height.next_multiple_of(2) as i32,
                2,
            ).map_err(Error::other)
        };
        let open = |reader, name| NativeAvcSurfaceDecoder::with_yuv_reader(reader, &self.format, name);
        if !self.software {
            match open(reader()?, None) {
                Ok(decoder) => return Ok(decoder),
                Err(MediaCodecError::Unavailable | MediaCodecError::Native { .. }
                    | MediaCodecError::UnsupportedVideoSize { .. }) => self.software = true,
                Err(error) => return Err(Error::other(error)),
            }
        }
        let (component, legacy) = match self.codec {
            VideoCodec::Avc => (c"c2.android.avc.decoder", c"OMX.google.h264.decoder"),
            VideoCodec::Hevc => (c"c2.android.hevc.decoder", c"OMX.google.hevc.decoder"),
        };
        match open(reader()?, Some(component)) {
            Err(MediaCodecError::Unavailable) => open(reader()?, Some(legacy)),
            result => result,
        }.map_err(|error| match error {
            MediaCodecError::Unavailable | MediaCodecError::UnsupportedVideoSize { .. } => {
                Error::new(ErrorKind::Unsupported, format!(
                    "no usable {:?} decoder for {}x{} 8-bit YUV preview: {error}",
                    self.codec, size.width, size.height,
                ))
            }
            other => Error::other(other),
        })
    }

    /// Get the frame displayed at `time_us`, holding the first or last frame
    /// outside the track. Nearby forward requests continue the existing decode;
    /// backward and distant requests seek to a preceding sync sample.
    /// Cancellation returns `Interrupted`. Polling and conversion share a
    /// five-second deadline (`TimedOut`); native calls cannot be interrupted.
    pub fn frame_at(
        &mut self,
        time_us: u64,
        canceled: impl Fn() -> bool,
    ) -> io::Result<VideoPreviewFrame> {
        self.read_at(time_us, canceled, Frames::snapshot)
    }

    // A sequence fits the pixels immediately, before another decode or seek.
    pub(super) fn frame_ref_at(
        &mut self,
        time_us: u64,
        canceled: impl Fn() -> bool,
    ) -> io::Result<&VideoPreviewFrame> {
        self.read_at(time_us, canceled, Frames::displayed)
    }

    fn read_at<'a, T>(
        &'a mut self,
        time_us: u64,
        canceled: impl Fn() -> bool,
        read: impl FnOnce(&'a Frames) -> io::Result<T>,
    ) -> io::Result<T> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let check = || {
            if canceled() {
                Err(Error::new(ErrorKind::Interrupted, "video preview canceled"))
            } else if Instant::now() >= deadline {
                Err(Error::new(ErrorKind::TimedOut, "video preview timed out"))
            } else {
                Ok(())
            }
        };
        loop {
            check()?;
            // On failure, including cancellation during a surface submission,
            // drop the entire pair. A late image can never reach the next seek.
            let mut decoder = self.decoder.take();
            if decoder.is_none() || self.frames.needs_seek(time_us) {
                // A fresh codec has not received any input and must not be flushed.
                if self.frames.current.is_some()
                    && decoder.as_mut().is_some_and(|d| d.flush_for_seek().is_err())
                {
                    decoder = None;
                }
                self.frames = self.seek(time_us)?;
                self.input_ended = false;
                check()?;
            }
            let mut decoder = match decoder {
                Some(decoder) => decoder,
                None => {
                    self.matrix = preview_matrix(&self.format, None);
                    self.start()?
                }
            };
            match self.decode(&mut decoder, time_us, &check) {
                Ok(()) => {
                    let frame = read(&self.frames)?;
                    self.decoder = Some(decoder);
                    check()?;
                    return Ok(frame);
                }
                // Some platform decoders return private buffers despite the
                // flexible YUV request. Retry once on a fresh software surface.
                Err(error) if !self.software && error.kind() == ErrorKind::Unsupported => {
                    self.software = true;
                }
                Err(error) => return Err(error),
            }
        }
    }

    fn seek(&mut self, time_us: u64) -> io::Result<Frames> {
        let duration = self.format.int64(c"durationUs").filter(|&d| d > 0);
        // durationUs counts coded media, not a leading gap on the movie clock.
        let target = duration.map_or(time_us, |d| {
            time_us.min(self.first_seek_us.saturating_add(d as u64 - 1))
        }).max(self.first_seek_us);
        let mut seek = |time| {
            // Seeking before a delayed start can return EOF. Seek to the
            // actual first PTS instead, but never skip ahead to a later GOP.
            let mode = if time == self.first_seek_us && time != 0 {
                AvcSyncSeek::Closest
            } else {
                AvcSyncSeek::Previous
            };
            self.extractor.seek_sync(Duration::from_micros(time), mode)
                .map(|sample| sample.filter(|s| i128::from(s.presentation_time_us) <= i128::from(time)))
                .map_err(Error::other)
        };
        let mut sample = seek(target)?;
        if sample.is_none() && target != self.first_seek_us {
            sample = seek(self.first_seek_us)?;
        }
        let sample = sample.ok_or_else(|| Error::new(ErrorKind::UnexpectedEof, "no video sync sample"))?;
        Ok(Frames::starting_at(sample.presentation_time_us))
    }

    fn decode(
        &mut self,
        decoder: &mut NativeAvcSurfaceDecoder<'_>,
        time: u64,
        check: &impl Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        // Drop preroll at the codec when a better candidate is already queued.
        // B pictures can make input timestamps non-monotonic.
        let mut candidate = 0;
        let mut retired = self.frames.advance(time);
        while !self.frames.ready(time) {
            check()?;
            let mut wait = Duration::from_millis(3);
            if !self.input_ended {
                match self.extractor
                    .queue_sample_from(decoder, self.frames.origin_us, Duration::ZERO)
                    .map_err(Error::other)?
                {
                    AvcDecodeInput::Queued(sample) => {
                        let pts = self.frames.display_time(sample.presentation_time_us)?;
                        if let Some(pts) = pts.filter(|&pts| pts <= time) {
                            candidate = candidate.max(pts);
                        }
                        wait = Duration::ZERO;
                    }
                    AvcDecodeInput::WouldBlock => {}
                    AvcDecodeInput::EndOfStream => {
                        self.input_ended = decoder.finish_input(Duration::ZERO).map_err(Error::other)?
                            == InputResult::Queued;
                    }
                }
            }
            let pts = match decoder.poll_output(wait).map_err(Error::other)? {
                SurfaceVideoOutput::FormatChanged(output) => {
                    self.matrix = preview_matrix(&self.format, Some(&output));
                    continue;
                }
                SurfaceVideoOutput::EndOfStream => {
                    if !self.input_ended {
                        return Err(Error::new(ErrorKind::UnexpectedEof, "video decoder ended before input EOS"));
                    }
                    self.frames.ended = true;
                    break;
                }
                SurfaceVideoOutput::Frame(frame) => {
                    let info = frame.info();
                    if info.is_eos() && !self.input_ended {
                        return Err(Error::new(ErrorKind::UnexpectedEof, "video decoder ended before input EOS"));
                    }
                    self.frames.ended = info.is_eos();
                    let Some(pts) = self.frames.display_time(info.presentation_time_us)? else {
                        frame.discard().map_err(Error::other)?;
                        continue;
                    };
                    if pts < candidate && !info.is_eos() {
                        frame.discard().map_err(Error::other)?;
                        continue;
                    }
                    frame.submit().map_err(Error::other)?;
                    pts
                }
                SurfaceVideoOutput::WouldBlock | SurfaceVideoOutput::BuffersChanged => continue,
            };
            // Exactly one submission at a time. Drain it completely before
            // polling another output, even when it is the final EOS frame.
            // A future picture must not overwrite the one still on display.
            // A failed read discards the decoder and forces a seek on retry.
            let reuse = if pts <= time { self.frames.current.take() } else { retired.take() };
            let frame = self.read_image(decoder, pts, reuse, check)?;
            self.frames.push(frame, time);
        }
        Ok(())
    }

    fn read_image(
        &self,
        decoder: &mut NativeAvcSurfaceDecoder<'_>,
        pts: u64,
        reuse: Option<VideoPreviewFrame>,
        check: &impl Fn() -> io::Result<()>,
    ) -> io::Result<VideoPreviewFrame> {
        fn read_error(error: YuvReaderError) -> Error {
            match error {
                YuvReaderError::Platform { .. } | YuvReaderError::Planes(_) =>
                    Error::new(ErrorKind::Unsupported, error),
                _ => Error::other(error),
            }
        }
        let mut consumer = decoder.yuv_consumer().map_err(Error::other)?;
        let mut pending = loop {
            check()?;
            if let Some(pending) = consumer.try_next_async().map_err(read_error)? {
                break pending;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let mut image = loop {
            check()?;
            match pending.try_into_ready() {
                Ok(image) => break image,
                Err((slot, YuvFrameWaitError::Pending)) => pending = slot,
                Err((_, error)) => return Err(Error::other(format!("video image fence: {error:?}"))),
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let view = image.view().map_err(read_error)?;
        render(view, pts, self.matrix, self.rotation, self.max_side, reuse, check)
    }
}

#[cfg(target_os = "android")]
fn preview_matrix(track: &CodecFormat, output: Option<&CodecFormat>) -> YuvRgbaMatrix {
    let track = track.video_color();
    let color = output.map_or(track, CodecFormat::video_color);
    match (color.standard.or(track.standard), color.range.or(track.range)) {
        (Some(CodecColorStandard::Bt709), Some(CodecColorRange::Full)) => YuvRgbaMatrix::Bt709Full,
        (Some(CodecColorStandard::Bt709), _) => YuvRgbaMatrix::Bt709Limited,
        (_, Some(CodecColorRange::Full)) => YuvRgbaMatrix::Bt601Full,
        _ => YuvRgbaMatrix::Bt601Limited,
    }
}

fn preview_size(width: usize, height: usize, max_side: u32) -> io::Result<(usize, usize)> {
    let (long, short) = (width.max(height), width.min(height));
    if short == 0 || long > 4096 || max_side == 0 {
        return Err(Error::new(ErrorKind::InvalidData, "invalid video image size"));
    }
    // Picture::from_rgba also caps the area. Bound the long edge first so
    // that the rounded-down short edge still preserves the aspect ratio.
    let budget = (4_194_304_u64 * long as u64 / short as u64).isqrt() as usize;
    let edge = long.min(max_side as usize).min(budget);
    Ok(((width * edge / long).max(1), (height * edge / long).max(1)))
}

fn render(
    view: Yuv420View<'_>,
    time_us: u64,
    matrix: YuvRgbaMatrix,
    rotation: BufferRotation,
    max_side: u32,
    reuse: Option<VideoPreviewFrame>,
    check: &impl Fn() -> io::Result<()>,
) -> io::Result<VideoPreviewFrame> {
    use BufferRotation::*;
    let crop = view.crop();
    let (w, h) = (crop.right - crop.left, crop.bottom - crop.top);
    let (sw, sh) = match rotation {
        Identity | Clockwise180 => (w, h),
        Clockwise90 | Clockwise270 => (h, w),
    };
    let (width, height) = preview_size(sw, sh, max_side)?;
    // Don't pin a large previous allocation if the output geometry shrinks.
    let bytes = width * height * 4;
    let mut rgba = reuse.filter(|frame| frame.rgba.len() == bytes)
        .map(|frame| frame.rgba).unwrap_or_default();
    rgba.clear();
    rgba.try_reserve_exact(bytes).map_err(Error::other)?;
    // Sample pixel centers directly in the visible YUV crop. Never allocate
    // a full-resolution RGBA intermediate just to make a thumbnail.
    for row in 0..height {
        if row % 16 == 0 {
            check()?;
        }
        let y = (2 * row + 1) * sh / (2 * height);
        for column in 0..width {
            let x = (2 * column + 1) * sw / (2 * width);
            let (sx, sy) = match rotation {
                Identity => (x, y),
                Clockwise90 => (y, h - 1 - x),
                Clockwise180 => (w - 1 - x, h - 1 - y),
                Clockwise270 => (w - 1 - y, x),
            };
            let sample = view.sample(sx, sy)
                .ok_or_else(|| Error::new(ErrorKind::InvalidData, "missing video image sample"))?;
            rgba.extend_from_slice(&matrix.rgba_sample(sample));
        }
    }
    Ok(VideoPreviewFrame { width: width as u32, height: height as u32, rgba, time_us })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::{YuvCrop, YuvPlaneBytes};

    #[test]
    fn decoder_origin_follows_the_positioned_sample_without_hiding_a_late_start() {
        let mut frames = Frames::starting_at(-40_000);
        assert_eq!(frames.display_time(0).unwrap(), None);
        assert_eq!(frames.display_time(39_999).unwrap(), None);
        assert_eq!(frames.display_time(40_000).unwrap(), Some(0));
        assert_eq!(frames.display_time(80_000).unwrap(), Some(40_000));
        assert!(frames.display_time(-1).is_err());
        frames.ended = true;
        assert!(frames.ready(0));
        assert_eq!(frames.snapshot().err().unwrap().kind(), ErrorKind::UnexpectedEof);

        let frames = Frames::starting_at(33_333);
        assert_eq!(frames.origin_us, 0);
        assert_eq!(frames.display_time(33_333).unwrap(), Some(33_333));
        assert_eq!(frames.display_time(i64::MAX).unwrap(), Some(i64::MAX as u64));
    }

    #[test]
    fn presentation_intervals_cover_repeats_lookahead_and_eos() {
        let frame = |time_us| VideoPreviewFrame { width: 1, height: 1, rgba: vec![255; 4], time_us };
        let mut frames = Frames::default();
        assert!(frames.needs_seek(8_000_000));
        assert_eq!(frames.snapshot().err().unwrap().kind(), ErrorKind::UnexpectedEof);
        let first = frame(10);
        let pixels = first.rgba.as_ptr();
        frames.push(first, 0);
        assert!(frames.ready(0));
        assert!(!frames.needs_seek(5));
        assert!(frames.ready(10));
        assert!(!frames.ready(20));
        frames.push(frame(200_000), 20);
        assert!(frames.advance(199_999).is_none());
        assert!(frames.ready(199_999));
        assert_eq!(frames.displayed().unwrap().rgba.as_ptr(), pixels);
        let mut owned = frames.snapshot().unwrap();
        owned.rgba[0] = 0;
        assert_eq!(frames.displayed().unwrap().rgba[0], 255);
        let retired = frames.advance(200_000).unwrap();
        assert_eq!(retired.rgba.as_ptr(), pixels);
        assert!(frames.ready(200_000));
        assert_eq!(owned.time_us, 10);
        assert_eq!(frames.displayed().unwrap().time_us, 200_000);
        assert!(frames.needs_seek(199_999));
        assert!(!frames.ready(400_000));
        frames.ended = true;
        assert!(!frames.needs_seek(u64::MAX));
        assert!(frames.ready(u64::MAX));
        assert_eq!(frames.snapshot().unwrap().time_us, 200_000);
    }

    #[test]
    fn visible_crop_rotates_clockwise_into_bounded_rgba() {
        use BufferRotation::*;
        let plane = |bytes, row_stride| YuvPlaneBytes { bytes, row_stride, pixel_stride: 1 };
        let view = Yuv420View::new(
            4, 2, YuvCrop { left: 1, top: 0, right: 4, bottom: 2 },
            plane(&[0, 1, 2, 3, 0, 4, 5, 6], 4), plane(&[128; 2], 2), plane(&[128; 2], 2),
        ).unwrap();
        let draw = |rotation, edge, reuse| render(view, 42, YuvRgbaMatrix::Bt601Full, rotation, edge, reuse, &|| Ok(())).unwrap();
        let mut reuse = None;
        for (rotation, width, height, luma) in [
            (Identity, 3, 2, [1, 2, 3, 4, 5, 6]),
            (Clockwise90, 2, 3, [4, 1, 5, 2, 6, 3]),
            (Clockwise180, 3, 2, [6, 5, 4, 3, 2, 1]),
            (Clockwise270, 2, 3, [3, 6, 2, 5, 1, 4]),
        ] {
            let pointer = reuse.as_ref().map(|f: &VideoPreviewFrame| f.rgba.as_ptr());
            let frame = draw(rotation, u32::MAX, reuse);
            if let Some(previous) = pointer {
                assert_eq!(frame.rgba.as_ptr(), previous);
            }
            assert_eq!((frame.width, frame.height, frame.time_us), (width, height, 42));
            assert_eq!(frame.rgba, luma.map(|v| [v, v, v, 255]).concat());
            reuse = Some(frame);
        }
        let small = draw(Identity, 1, reuse);
        assert_eq!(small.rgba, [5, 5, 5, 255]);
        assert_eq!(preview_size(1920, 1080, 640).unwrap(), (640, 360));
        assert_eq!(preview_size(4096, 4096, u32::MAX).unwrap(), (2048, 2048));
        assert_eq!(preview_size(1, 4096, 2).unwrap(), (1, 2));
        assert!(preview_size(3, 2, 0).is_err());
        let canceled = || Err(ErrorKind::Interrupted.into());
        let reuse = Some(draw(Identity, 2, None));
        assert_eq!(render(view, 0, YuvRgbaMatrix::Bt709Limited, Identity, 2, reuse, &canceled)
            .err().unwrap().kind(), ErrorKind::Interrupted);
    }
}
