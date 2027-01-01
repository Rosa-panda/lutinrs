use std::fmt;
use std::ops::Range;

const BLOCK: usize = 64;
type Peak = (i16, i16);
const EMPTY: Peak = (i16::MAX, i16::MIN);

fn merge(a: Peak, b: Peak) -> Peak {
    (a.0.min(b.0), a.1.max(b.1))
}

fn scan(samples: &[i16]) -> Peak {
    samples.iter().fold(EMPTY, |(min, max), &sample| {
        (min.min(sample), max.max(sample))
    })
}

/// Invalid PCM data or display bounds for a waveform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WaveformError {
    InvalidChannels,
    InvalidSamples,
    LengthMismatch,
    InvalidRange,
    InvalidColumns,
}

impl fmt::Display for WaveformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidChannels => f.write_str("specify at least one PCM channel"),
            Self::InvalidSamples => f.write_str("provide one or more complete interleaved frames"),
            Self::LengthMismatch => f.write_str("pass the full PCM buffer used to build the index"),
            Self::InvalidRange => {
                f.write_str("select a nonempty frame range inside the PCM buffer")
            }
            Self::InvalidColumns => {
                write!(f, "request 1 to {} columns", WaveformIndex::MAX_COLUMNS)
            }
        }
    }
}

impl std::error::Error for WaveformError {}

/// Indexes interleaved PCM16 for drawing, panning and zooming an audio waveform.
///
/// The index stores extrema, not a copy of the audio. Keep the original samples
/// for [`Self::peaks`] and rebuild the index after editing them.
#[doc(alias = "envelope")]
#[derive(Debug)]
pub struct WaveformIndex {
    channels: usize,
    sample_count: usize,
    tree: Vec<Peak>,
}

impl WaveformIndex {
    /// Maximum width of a single query, bounding the result to 256 KiB.
    pub const MAX_COLUMNS: usize = 65_536;

    /// Builds an index in one linear pass over complete 64-frame blocks.
    ///
    /// `channels` must be positive and `samples` must contain at least one
    /// frame and no partial frames. Each frame holds one sample per channel.
    /// The tree uses eight bytes per full block. Build it on a worker for long clips.
    pub fn new(samples: &[i16], channels: u16) -> Result<Self, WaveformError> {
        let channels = usize::from(channels);
        if channels == 0 {
            return Err(WaveformError::InvalidChannels);
        }
        if samples.is_empty() || !samples.len().is_multiple_of(channels) {
            return Err(WaveformError::InvalidSamples);
        }

        // Compact segment tree: leaves start at `blocks`, index zero is unused.
        // The final partial block is always handled by the query's edge scan.
        let chunks = samples.chunks_exact(BLOCK * channels);
        let blocks = chunks.len();
        let mut tree = Vec::with_capacity(2 * blocks);
        tree.resize(blocks, EMPTY);
        tree.extend(chunks.map(scan));
        for i in (1..blocks).rev() {
            tree[i] = merge(tree[2 * i], tree[2 * i + 1]);
        }
        Ok(Self {
            channels,
            sample_count: samples.len(),
            tree,
        })
    }

    /// Returns the exact `(minimum, maximum)` across all channels for each column.
    ///
    /// Pass the full, unchanged `samples` used by [`Self::new`]. Only the length
    /// is checked; a same-length edit can leave stale extrema in the tree.
    /// `frames` is a nonempty, in-bounds, half-open range of frames, not samples.
    /// Request at least one column and at most [`Self::MAX_COLUMNS`].
    ///
    /// Column boundaries are `start + floor(i * frame_count / columns)`. When
    /// two boundaries coincide, the column repeats the frame at that position.
    /// Each column scans at most 126 edge frames and combines a logarithmic
    /// number of tree entries for the full blocks between them.
    pub fn peaks(
        &self,
        samples: &[i16],
        frames: Range<u64>,
        columns: usize,
    ) -> Result<Vec<(i16, i16)>, WaveformError> {
        if samples.len() != self.sample_count {
            return Err(WaveformError::LengthMismatch);
        }
        if frames.is_empty() || frames.end > (self.sample_count / self.channels) as u64 {
            return Err(WaveformError::InvalidRange);
        }
        if !(1..=Self::MAX_COLUMNS).contains(&columns) {
            return Err(WaveformError::InvalidColumns);
        }

        // Carry the fractional width rather than multiplying large frame offsets.
        let mut start = frames.start as usize;
        let count = frames.end as usize - start;
        if count <= columns / 2 {
            return Ok(self.repeated_peaks(samples, start, count, columns));
        }
        let width = count / columns;
        let remainder = count % columns;
        let mut carry = 0;
        let mut peaks = Vec::with_capacity(columns);
        for _ in 0..columns {
            let mut end = start + width;
            carry += remainder;
            if carry >= columns {
                carry -= columns;
                end += 1;
            }
            peaks.push(self.column(samples, start, end.max(start + 1)));
            start = end;
        }
        Ok(peaks)
    }

    // In a deeply zoomed window the floor boundaries repeat each source
    // frame. Emit its exact ceil-boundary run after reading it once.
    #[cold]
    #[inline(never)]
    fn repeated_peaks(&self, samples: &[i16], start: usize, count: usize, columns: usize) -> Vec<Peak> {
        let base = columns / count;
        let extra = columns % count;
        let mut carry = count - 1;
        let mut peaks = Vec::with_capacity(columns);
        let frames = &samples[start * self.channels..(start + count) * self.channels];
        for frame in frames.chunks_exact(self.channels) {
            carry += extra;
            let mut copies = base;
            if carry >= count {
                carry -= count;
                copies += 1;
            }
            peaks.resize(peaks.len() + copies, scan(frame));
        }
        peaks
    }

    fn column(&self, samples: &[i16], start: usize, end: usize) -> Peak {
        let first = start.div_ceil(BLOCK);
        let last = end / BLOCK;
        let edge = |a, b| scan(&samples[a * self.channels..b * self.channels]);
        if first >= last {
            return edge(start, end);
        }
        let mut peak = merge(edge(start, first * BLOCK), edge(last * BLOCK, end));
        let blocks = self.tree.len() / 2;
        let mut left = blocks + first;
        let mut right = blocks + last;
        // Consume unpaired boundary nodes before moving up to their parents.
        while left < right {
            if left % 2 == 1 {
                peak = merge(peak, self.tree[left]);
                left += 1;
            }
            if right % 2 == 1 {
                right -= 1;
                peak = merge(peak, self.tree[right]);
            }
            left /= 2;
            right /= 2;
        }
        peak
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_columns_match_direct_scan_across_tree_and_edges() {
        let frames = 17 * BLOCK + 13;
        let mut pcm: Vec<i16> = (0..frames).flat_map(|i| [i as i16, -(i as i16)]).collect();
        pcm[2 * BLOCK - 1] = i16::MIN;
        pcm[2 * BLOCK] = i16::MAX;
        let index = WaveformIndex::new(&pcm, 2).unwrap();
        for (start, end) in [(0, frames), (3, frames - 1), (BLOCK, 16 * BLOCK), (62, 66)] {
            for columns in [1, 2, 7, 19, 8192] {
                let peaks = index
                    .peaks(&pcm, start as u64..end as u64, columns)
                    .unwrap();
                assert_eq!(peaks.len(), columns);
                for (i, peak) in peaks.into_iter().enumerate() {
                    let a = start + i * (end - start) / columns;
                    let b = start + (i + 1) * (end - start) / columns;
                    let slice = &pcm[2 * a..2 * b.max(a + 1)];
                    assert_eq!(
                        peak,
                        (*slice.iter().min().unwrap(), *slice.iter().max().unwrap())
                    );
                }
            }
        }
    }

    #[test]
    fn short_clip_repeats_frames_without_inserting_silence() {
        let pcm = [9, -4, 8];
        let index = WaveformIndex::new(&pcm, 1).unwrap();
        assert_eq!(
            index.peaks(&pcm, 1..3, 5).unwrap(),
            [(-4, -4), (-4, -4), (-4, -4), (8, 8), (8, 8)]
        );
    }

    #[test]
    fn rejects_invalid_pcm_and_query_bounds() {
        assert!(WaveformIndex::new(&[1], 0).is_err());
        assert!(WaveformIndex::new(&[], 1).is_err());
        assert!(WaveformIndex::new(&[1], 2).is_err());
        let pcm = [1, 2];
        let index = WaveformIndex::new(&pcm, 2).unwrap();
        assert!(index.peaks(&[1], 0..1, 1).is_err());
        assert!(index.peaks(&pcm, 0..0, 1).is_err());
        assert!(index.peaks(&pcm, 0..u64::MAX, 1).is_err());
        assert!(index.peaks(&pcm, 0..1, 0).is_err());
        assert!(index.peaks(&pcm, 0..1, usize::MAX).is_err());
    }


    #[test]
    fn zoomed_runs_match_floor_columns_for_all_small_counts_and_offsets() {
        for channels in [1u16, 2, 6] {
            let channels = usize::from(channels);
            let mut seed = 11u32;
            let pcm: Vec<i16> = (0..(80 * channels)).map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as i16
            }).collect();
            let index = WaveformIndex::new(&pcm, channels as u16).unwrap();
            for start in [0usize, 3, 15] {
                for count in 1..=64usize {
                    for columns in 1..=129usize {
                        let peaks = index.peaks(&pcm, start as u64..(start + count) as u64, columns).unwrap();
                        assert_eq!(peaks.len(), columns);
                        for (i, peak) in peaks.into_iter().enumerate() {
                            let a = start + i * count / columns;
                            let b = start + (i + 1) * count / columns;
                            assert_eq!(peak, scan(&pcm[a * channels..b.max(a + 1) * channels]));
                        }
                    }
                }
                for count in [1usize, 3, 17] {
                    let columns = WaveformIndex::MAX_COLUMNS;
                    let peaks = index.peaks(&pcm, start as u64..(start + count) as u64, columns).unwrap();
                    assert_eq!(peaks.len(), columns);
                    for (i, peak) in peaks.into_iter().enumerate() {
                        let a = start + i * count / columns;
                        assert_eq!(peak, scan(&pcm[a * channels..(a + 1) * channels]));
                    }
                }
            }
        }
    }
}
