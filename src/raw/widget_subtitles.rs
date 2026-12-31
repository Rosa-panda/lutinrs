use crate::native::SubtitleCue;
use std::{io, ops::Range};

#[cfg(target_os = "android")]
use crate::raw::android::{with_ui_env, CaptionBitmap, CaptionStyle};
#[cfg(target_os = "android")]
use std::sync::Arc;

// Bound both directions so scrubbing backwards never reuses a later caption.
fn visible_text(cues: &[SubtitleCue], time_us: u64) -> io::Result<(Range<u64>, String)> {
    let mut valid = 0..u64::MAX;
    let mut text = String::new();
    for cue in cues {
        if cue.start_us > time_us {
            valid.end = valid.end.min(cue.start_us);
        } else if cue.end_us <= time_us {
            valid.start = valid.start.max(cue.end_us);
        } else {
            valid.start = valid.start.max(cue.start_us);
            valid.end = valid.end.min(cue.end_us);
            if !text.is_empty() {
                text.push('\n');
            }
            if cue.text.len() > 8192usize.saturating_sub(text.len()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "overlapping subtitles exceed 8192 UTF-8 bytes; split the cues",
                ));
            }
            text.push_str(&cue.text);
        }
    }
    Ok((valid, text))
}

/// Burn timed subtitles into video frames on a `ui_app!` worker (API 26+).
///
/// Call [`Self::draw`] after drawing each new frame, for both preview and export.
/// Android shapes and wraps Unicode text. Overlapping cues appear in slice order,
/// separated by a newline. Only the current bitmap is cached, including while
/// scrubbing backwards. No permissions or Cargo features are needed.
#[cfg(target_os = "android")]
#[doc(alias = "burn in captions")]
pub struct SubtitleOverlay {
    cues: Arc<[SubtitleCue]>,
    size: (u32, u32),
    style: CaptionStyle,
    bottom_px: u32,
    valid: Range<u64>,
    bitmap: Option<CaptionBitmap>,
}

#[cfg(target_os = "android")]
impl SubtitleOverlay {
    /// Center cues above a bottom margin on a fixed `(width, height)` canvas.
    /// All dimensions are pixels. Cue times are absolute microseconds on the
    /// composition timeline. The cue slice may be shared between workers.
    pub fn new(
        cues: Arc<[SubtitleCue]>,
        size: (u32, u32),
        style: CaptionStyle,
        bottom_px: u32,
    ) -> io::Result<Self> {
        if size.0 > i32::MAX as u32
            || size.1 > i32::MAX as u32
            || bottom_px >= size.1
            || style.max_width > size.0
            || style.max_width == 0
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "caption must fit the canvas",
            ));
        }
        if cues
            .iter()
            .any(|c| c.start_us >= c.end_us || c.text.trim().is_empty())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "provide nonempty subtitle text and intervals",
            ));
        }
        Ok(Self {
            cues,
            size,
            style,
            bottom_px,
            valid: 0..0,
            bitmap: None,
        })
    }

    /// Composite the current text over a tightly packed premultiplied RGBA8 frame.
    /// Returns `false` in a gap. The frame is untouched on failure, including
    /// when the active text exceeds 8192 UTF-8 bytes or is too tall to fit.
    /// Pass the original timeline time even when exporting just a selection.
    pub fn draw(&mut self, time_us: u64, rgba: &mut [u8]) -> io::Result<bool> {
        let (w, h) = self.size;
        if u64::from(w) * u64::from(h) * 4 != rgba.len() as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a complete RGBA8 frame",
            ));
        }
        if !self.valid.contains(&time_us) {
            let (valid, text) = visible_text(&self.cues, time_us)?;
            let bitmap = if text.is_empty() {
                None
            } else {
                let layer = with_ui_env(|env| env.caption_rgba(&text, self.style))
                    .map_err(io::Error::other)?
                    .map_err(io::Error::other)?;
                if layer.height > h - self.bottom_px {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "subtitles are too tall; reduce text size or split the cues",
                    ));
                }
                Some(layer)
            };
            self.bitmap = bitmap;
            self.valid = valid;
        }
        let Some(layer) = &self.bitmap else {
            return Ok(false);
        };
        let x = (w - layer.width) / 2;
        let y = h - self.bottom_px - layer.height;
        crate::native::overlay_rgba(
            &layer.rgba,
            (layer.width, layer.height),
            rgba,
            self.size,
            (x as i32, y as i32),
        )?;
        Ok(true)
    }
}

#[cfg(test)]
#[test]
fn caption_cache_bounds_follow_overlaps_cuts_and_reverse_seeks() {
    let cue = |start_us, end_us, text: &str| SubtitleCue {
        start_us,
        end_us,
        text: text.into(),
    };
    let cues = [cue(2, 8, "a"), cue(4, 6, "字"), cue(8, 9, "b")];
    for (at, expected, text) in [
        (8, 8..9, "b"),
        (7, 6..8, "a"),
        (4, 4..6, "a\n字"),
        (1, 0..2, ""),
    ] {
        assert_eq!(visible_text(&cues, at).unwrap(), (expected, text.into()));
    }
    assert_eq!(cues[0].clipped(3..7), Some(cue(0, 4, "a")));
    assert_eq!(cues[2].clipped(3..8), None);
}
