//! Sequential video edits on a fixed-size, opaque RGBA canvas.
use std::{fs::File, io};

/// One unencrypted input cut for [`VideoSequence`]. Times are absolute source
/// microseconds; see [`super::video_clip_window`]. Keep the file unchanged and
/// use a fresh handle per segment, even for repeated sources. The older
/// `AvcSegment` name is an alias for use with [`AvcSequence`].
pub struct VideoSegment {
    pub file: File,
    pub start_us: u64,
    pub duration_us: u64,
}

/// Join H.264 clips using only the first AVC track in each file (API 28+, feature `media-codec`).
/// Use [`VideoSequence`] to include H.265 clips.
pub struct AvcSequence(VideoSequence);

impl AvcSequence {
    /// Concatenate AVC cuts in order, selecting the first AVC track per file.
    pub fn new(clips: Vec<VideoSegment>, size: (u32, u32)) -> io::Result<Self> {
        VideoSequence::build(clips, size, true).map(Self)
    }

    /// Total duration of the joined cuts in microseconds.
    pub fn duration_us(&self) -> u64 {
        self.0.duration_us()
    }

    /// Draw a frame to RGBA8. See [`VideoSequence::render`] for timing and bounds.
    pub fn render(
        &mut self,
        time_us: u64,
        rgba: &mut [u8],
        canceled: impl Fn() -> bool,
    ) -> io::Result<Option<u64>> {
        self.0.render(time_us, rgba, canceled)
    }
}

/// Join H.264 (AVC) and H.265 (HEVC) video clips at arbitrary cut points.
///
/// Use on a worker with `media-codec`, API 28+. No permissions are needed
/// for open regular files. Only one [`super::VideoPreview`] decoder is retained;
/// changing segments opens a new one. Rotation is applied before fitting the
/// image with opaque black letterboxing. Mix audio separately. No HDR conversion.
///
/// ```no_run
/// use lutin_android_bridge::native::{video_clip_window, VideoSegment, VideoSequence};
/// use std::{fs::File, io};
/// fn join(files: Vec<File>) -> io::Result<VideoSequence> {
///     let mut cuts = Vec::new();
///     for file in files {
///         let (_, visible) = video_clip_window(file.try_clone()?)?;
///         cuts.push(VideoSegment { file, start_us: visible.start,
///             duration_us: visible.end - visible.start });
///     }
///     VideoSequence::new(cuts, (640, 360))
/// }
/// ```
#[doc(alias = "concatenate")]
#[doc(alias = "video editing")]
pub struct VideoSequence {
    clips: Vec<VideoSegment>,
    ends: Vec<u64>,
    size: (u32, u32),
    avc_only: bool,
    decoder: Option<(usize, super::VideoPreview)>,
}

impl VideoSequence {
    /// Concatenate nonempty cuts in order. The output is tightly packed RGBA8,
    /// between 1 and 4096 pixels per edge. Source formats are probed lazily.
    pub fn new(clips: Vec<VideoSegment>, size: (u32, u32)) -> io::Result<Self> {
        Self::build(clips, size, false)
    }

    fn build(clips: Vec<VideoSegment>, size: (u32, u32), avc_only: bool) -> io::Result<Self> {
        if clips.is_empty() || !(1..=4096).contains(&size.0) || !(1..=4096).contains(&size.1) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid video sequence geometry or empty sequence",
            ));
        }
        let mut ends = Vec::with_capacity(clips.len());
        let mut end = 0u64;
        for clip in &clips {
            if clip.duration_us == 0 || clip.start_us.checked_add(clip.duration_us).is_none() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "invalid source time range",
                ));
            }
            end = end.checked_add(clip.duration_us).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "sequence duration overflow")
            })?;
            ends.push(end);
        }
        Ok(Self {
            clips,
            ends,
            size,
            avc_only,
            decoder: None,
        })
    }

    pub fn duration_us(&self) -> u64 {
        *self.ends.last().expect("nonempty sequence")
    }

    /// Draw the frame covering `time_us` on the joined timeline. The right edge
    /// belongs to the next segment. Beyond the last clip, draw opaque black so
    /// callers can let a soundtrack continue after the picture ends. Within
    /// each cut, [`super::VideoPreview`] holds the source's first and last frame.
    /// The returned timestamp, if present, is the decoded **source** PTS.
    pub fn render(
        &mut self,
        time_us: u64,
        rgba: &mut [u8],
        canceled: impl Fn() -> bool,
    ) -> io::Result<Option<u64>> {
        if rgba.len() != self.size.0 as usize * self.size.1 as usize * 4 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected one complete RGBA frame",
            ));
        }
        if canceled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let index = self.ends.partition_point(|&end| end <= time_us);
        let Some(clip) = self.clips.get(index) else {
            rgba.as_chunks_mut::<4>().0.fill([0, 0, 0, 255]);
            return Ok(None);
        };
        let start = self.ends[index] - clip.duration_us;
        let source_time = clip.start_us + (time_us - start);
        if self
            .decoder
            .as_ref()
            .is_none_or(|(previous, _)| *previous != index)
        {
            self.decoder = None;
            let decoder = super::VideoPreview::open_source(
                clip.file.try_clone()?, self.size.0.max(self.size.1), self.avc_only,
            )?;
            self.decoder = Some((index, decoder));
        }
        let decoder = &mut self.decoder.as_mut().expect("decoder opened above").1;
        let frame = decoder.frame_ref_at(source_time, canceled)?;
        super::fit_rgba(
            &frame.rgba,
            (frame.width, frame.height),
            rgba,
            self.size,
            [0, 0, 0, 255],
        )?;
        Ok(Some(frame.time_us))
    }
}
