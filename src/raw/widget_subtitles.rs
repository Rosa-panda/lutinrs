use crate::native::SubtitleCue;
use std::{io, ops::Range};

#[cfg(target_os = "android")]
use crate::raw::android::{with_ui_env, CaptionBitmap, CaptionStyle};
#[cfg(target_os = "android")]
use std::sync::Arc;

// Bound both directions so scrubbing backwards never reuses a later caption.
#[inline]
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


// Keep the direct scan for small/short-lived overlays. A lazy index is
// worthwhile after several interval changes on a large caption timeline.
// Parsed SRT is capped at 10,000 cues; larger caller-created timelines
// retain the original no-index behavior.
const MIN_INDEXED_CUES: usize = 256;
const MAX_INDEXED_CUES: usize = 10_000;
const INDEX_AFTER: u8 = 32;
const MAX_INDEXED_ACTIVE: usize = 64;

struct CueIndex {
    starts: Vec<usize>,
    ends: Vec<u64>,
    max_end: Vec<u64>,
    leaves: usize,
}

impl CueIndex {
    fn new(cues: &[SubtitleCue]) -> Option<Self> {
        if !(MIN_INDEXED_CUES..=MAX_INDEXED_CUES).contains(&cues.len()) {
            return None;
        }
        let mut starts = Vec::new();
        let mut ends = Vec::new();
        starts.try_reserve_exact(cues.len()).ok()?;
        ends.try_reserve_exact(cues.len()).ok()?;
        for (id, cue) in cues.iter().enumerate() {
            if cue.start_us >= cue.end_us || cue.text.is_empty() {
                return None;
            }
            starts.push(id);
            ends.push(cue.end_us);
        }
        starts.sort_unstable_by_key(|&id| (cues[id].start_us, id));
        ends.sort_unstable();
        // A timeline that ever has a very dense overlap keeps the original
        // direct scan. Check the half-open peak once using the sorted ends,
        // before allocating the tree. Ordinary cues never need this path.
        let mut finished = 0;
        for (i, &id) in starts.iter().enumerate() {
            let start = cues[id].start_us;
            while finished < ends.len() && ends[finished] <= start {
                finished += 1;
            }
            if i + 1 - finished > MAX_INDEXED_ACTIVE {
                return None;
            }
        }
        let leaves = cues.len().next_power_of_two();
        let mut max_end = Vec::new();
        max_end.try_reserve_exact(2 * leaves).ok()?;
        max_end.resize(2 * leaves, 0);
        for (i, &id) in starts.iter().enumerate() {
            max_end[leaves + i] = cues[id].end_us;
        }
        for i in (1..leaves).rev() {
            max_end[i] = max_end[2 * i].max(max_end[2 * i + 1]);
        }
        Some(Self { starts, ends, max_end, leaves })
    }

    fn collect(
        &self, node: usize, span: Range<usize>, prefix: usize,
        time_us: u64, active: &mut [usize; MAX_INDEXED_ACTIVE], len: &mut usize,
    ) {
        let (left, right) = (span.start, span.end);
        if left >= prefix || self.max_end[node] <= time_us {
            return;
        }
        if right - left == 1 {
            active[*len] = self.starts[left];
            *len += 1;
        } else {
            let mid = left + (right - left) / 2;
            self.collect(node * 2, left..mid, prefix, time_us, active, len);
            self.collect(node * 2 + 1, mid..right, prefix, time_us, active, len);
        }
    }

    fn visible(&self, cues: &[SubtitleCue], time_us: u64) -> io::Result<(Range<u64>, String)> {
        let started = self.starts.partition_point(|&id| cues[id].start_us <= time_us);
        let ended = self.ends.partition_point(|&end| end <= time_us);
        // The validated half-open peak bounds this active stack.
        let count = started - ended;
        debug_assert!(count <= MAX_INDEXED_ACTIVE);
        let start = started.checked_sub(1).map_or(0, |i| cues[self.starts[i]].start_us)
            .max(ended.checked_sub(1).map_or(0, |i| self.ends[i]));
        let end = self.starts.get(started).map_or(u64::MAX, |&id| cues[id].start_us)
            .min(self.ends.get(ended).copied().unwrap_or(u64::MAX));
        if count == 0 {
            return Ok((start..end, String::new()));
        }
        let mut active = [0; MAX_INDEXED_ACTIVE];
        let mut len = 0;
        self.collect(1, 0..self.leaves, started, time_us, &mut active, &mut len);
        debug_assert_eq!(len, count);
        // Interval tree order is by time, but overlapping subtitle text
        // must have exactly the original caller's slice order.
        active[..len].sort_unstable();
        let mut text = String::new();
        for &id in &active[..len] {
            let cue = &cues[id];
            if !text.is_empty() { text.push('\n'); }
            if cue.text.len() > 8192usize.saturating_sub(text.len()) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput,
                    "overlapping subtitles exceed 8192 UTF-8 bytes; split the cues"));
            }
            text.push_str(&cue.text);
        }
        Ok((start..end, text))
    }
}

#[derive(Default)]
struct CueLookup {
    misses: u8,
    index: Option<CueIndex>,
}

impl CueLookup {
    fn visible(&mut self, cues: &[SubtitleCue], time_us: u64) -> io::Result<(Range<u64>, String)> {
        if let Some(index) = &self.index {
            return index.visible(cues, time_us);
        }
        if self.misses == INDEX_AFTER {
            // Attempt only on a subsequent miss and never retry a failed
            // allocation. A short scrub alone needs no index.
            self.misses += 1;
            self.index = CueIndex::new(cues);
            if let Some(index) = &self.index {
                return index.visible(cues, time_us);
            }
        }
        let result = visible_text(cues, time_us)?;
        if self.misses < INDEX_AFTER && (MIN_INDEXED_CUES..=MAX_INDEXED_CUES).contains(&cues.len()) {
            self.misses += 1;
        }
        Ok(result)
    }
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
    lookup: Option<CueLookup>,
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
        let lookup = (MIN_INDEXED_CUES..=MAX_INDEXED_CUES).contains(&cues.len()).then(CueLookup::default);
        Ok(Self {
            cues,
            size,
            style,
            bottom_px,
            valid: 0..0,
            lookup,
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
            let (valid, text) = if let Some(lookup) = &mut self.lookup {
                lookup.visible(&self.cues, time_us)?
            } else {
                visible_text(&self.cues, time_us)?
            };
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

#[cfg(test)]
#[test]
fn indexed_caption_text_preserves_exact_intervals_and_slice_order() {
    let mut seed = 0x754b23a1u32;
    let mut rand = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed
    };
    for n in [256, 257, 511, 1024, 10000] {
        for mode in 0..4 {
            let cues: Vec<_> = (0..n).map(|i| {
                let start = match mode {
                    0 => (i * 4) as u64,
                    1 => ((n - i) * 3) as u64,
                    2 => u64::from(rand()) % (n as u64 * 8),
                    _ => (i % 7) as u64,
                };
                let length = match mode {
                    0 => 3,
                    1 => 5,
                    2 => 1 + u64::from(rand()) % 31,
                    _ => n as u64,
                };
                SubtitleCue { start_us: start, end_us: start + length,
                    text: format!("cue {i} 字😀") }
            }).collect();
            let index = CueIndex::new(&cues);
            if mode == 3 { assert!(index.is_none()); } else { assert!(index.is_some()); }
            let mut lookup = CueLookup::default();
            let compare = |got: io::Result<(Range<u64>, String)>, expected: io::Result<(Range<u64>, String)>| {
                match (got, expected) {
                    (Ok(a), Ok(b)) => assert_eq!(a,b),
                    (Err(a), Err(b)) => { assert_eq!(a.kind(),b.kind()); assert_eq!(a.to_string(),b.to_string()); }
                    (a,b) => panic!("{a:?} != {b:?}"),
                }
            };
            for _ in 0..2000 {
                let at = u64::from(rand()) % (n as u64 * 9);
                if let Some(index) = &index { compare(index.visible(&cues,at), visible_text(&cues,at)); }
                compare(lookup.visible(&cues,at), visible_text(&cues,at));
            }
            for at in [0,1, u64::MAX-1,u64::MAX] {
                if let Some(index) = &index { compare(index.visible(&cues,at),visible_text(&cues,at)); }
            }
        }
    }
    let mut cues: Vec<_> = (0..MIN_INDEXED_CUES).map(|i| SubtitleCue {start_us: i as u64 * 3,end_us: i as u64 * 3 + 1,text:"字".into()}).collect();
    cues[0] = SubtitleCue {start_us: u64::MAX-2,end_us:u64::MAX,text:"last".into()};
    let index = CueIndex::new(&cues).unwrap();
    for at in [u64::MAX-3,u64::MAX-2,u64::MAX-1,u64::MAX] {
        assert_eq!(index.visible(&cues,at).unwrap(),visible_text(&cues,at).unwrap());
    }
    let mut lookup = CueLookup::default();
    for _ in 0..INDEX_AFTER {
        lookup.visible(&cues,0).unwrap();
        assert!(lookup.index.is_none());
    }
    lookup.visible(&cues,0).unwrap();
    assert!(lookup.index.is_some());
}

#[cfg(test)]
#[test]
fn indexed_overlap_peak_is_half_open_and_dense_rejection_is_terminal() {
    let mut cues: Vec<_> = (0..MIN_INDEXED_CUES).map(|i| SubtitleCue {
        start_us: if i < MAX_INDEXED_ACTIVE { 0 } else { 2 },
        end_us: if i < MAX_INDEXED_ACTIVE { 2 } else { 3 },
        text: format!("{i}"),
    }).collect();
    // Only one group of up to 64 cues may overlap. Split the later
    // group into sequential intervals, starting at the touching endpoint.
    for (i,cue) in cues.iter_mut().enumerate().skip(MAX_INDEXED_ACTIVE) {
        cue.start_us = (i - MAX_INDEXED_ACTIVE) as u64 + 2;
        cue.end_us = cue.start_us + 1;
    }
    let index = CueIndex::new(&cues).unwrap();
    for at in [0,1,2,3,u64::MAX] {
        assert_eq!(index.visible(&cues,at).unwrap(),visible_text(&cues,at).unwrap());
    }
    cues[0].text = "x".repeat(8193);
    let index = CueIndex::new(&cues).unwrap();
    let a = index.visible(&cues,0).unwrap_err();
    let b = visible_text(&cues,0).unwrap_err();
    assert_eq!(a.kind(),b.kind());
    assert_eq!(a.to_string(),b.to_string());

    cues[0].text = "first".into();
    cues[MAX_INDEXED_ACTIVE].start_us = 1;
    assert!(CueIndex::new(&cues).is_none());
    let mut lookup = CueLookup::default();
    for _ in 0..INDEX_AFTER + 8 {
        assert_eq!(lookup.visible(&cues,1).unwrap(),visible_text(&cues,1).unwrap());
        assert!(lookup.index.is_none());
    }
    assert_eq!(lookup.misses, INDEX_AFTER + 1);
}
