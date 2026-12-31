//! Sequential video edits on a fixed-size, opaque RGBA canvas.
use std::{fs::File, io};

/// One trimmed, unencrypted H.264 input for [`AvcSequence`]. Time is in
/// microseconds. The source stays readable and unchanged until the sequence
/// is dropped. Use a fresh file handle per segment, even for repeated sources.
pub struct AvcSegment {
    pub file: File,
    pub start_us: u64,
    pub duration_us: u64,
}

/// Draw a series of clips, without requiring the cuts to be keyframes.
///
/// Use on a worker with `media-codec`, API 28+. Only one decoder is retained;
/// seeking between segments opens a new decoder. The decoder handles rotation.
/// Pictures are fitted to the requested size with opaque black letterboxing.
/// This is a video-only timeline: mix audio separately. No HDR conversion.
#[doc(alias = "concatenate")]
#[doc(alias = "video editing")]
pub struct AvcSequence {
    clips: Vec<AvcSegment>,
    ends: Vec<u64>,
    size: (u32, u32),
    decoder: Option<(usize, super::AvcPreview)>,
}

impl AvcSequence {
    /// Concatenate nonempty cuts in order. The output is tightly packed RGBA8,
    /// between 1 and 4096 pixels per edge. Source formats are probed lazily.
    pub fn new(clips: Vec<AvcSegment>, size: (u32, u32)) -> io::Result<Self> {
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
            decoder: None,
        })
    }

    pub fn duration_us(&self) -> u64 {
        *self.ends.last().expect("nonempty sequence")
    }

    /// Draw the frame covering `time_us` on the joined timeline. The right edge
    /// belongs to the next segment. Beyond the last clip, draw opaque black so
    /// callers can let a soundtrack continue after the picture ends. Within
    /// each cut, [`super::AvcPreview`] holds the source's first and last frame.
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
            let decoder =
                super::AvcPreview::open(clip.file.try_clone()?, self.size.0.max(self.size.1))?;
            self.decoder = Some((index, decoder));
        }
        let decoder = &mut self.decoder.as_mut().expect("decoder opened above").1;
        let frame = decoder.frame_at(source_time, canceled)?;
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
