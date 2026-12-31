use std::io;

/// A complete or trimmed PCM16 clip on the output timeline of [`mix_stereo_pcm16`].
#[derive(Debug, Clone, Copy)]
pub struct PcmLayer<'a> {
    /// Whole interleaved source frames. Keep the same slice across clip splits.
    pub samples: &'a [i16],
    /// One for mono (copied to both sides), two for stereo (left, right).
    pub channels: u16,
    /// Source frames per second, before resampling.
    pub sample_rate: u32,
    /// Output frame at which the trimmed clip starts playing.
    pub start: u64,
    /// Frames to skip in the resampled source, at the output rate.
    pub offset: u64,
    /// Maximum output frames to keep after `offset`, or `None` for the rest.
    pub length: Option<u64>,
    /// Finite, nonnegative linear multiplier. `1.0` preserves the level.
    pub gain: f32,
    /// Linear balance from `-1.0` (left only) to `1.0` (right only).
    /// `0.0` leaves both channels at full gain. Stereo channels never cross over.
    pub pan: f32,
    /// Output frames from silence at the first frame to full gain. Zero disables.
    pub fade_in: u64,
    /// Output frames from full gain to silence at the last frame. Zero disables.
    pub fade_out: u64,
}

/// Mixes a timeline range into interleaved stereo PCM16, overwriting gaps with silence.
///
/// `rate` is the output rate in Hz and `start` is the first output frame. To render
/// in blocks, keep the same layers and advance `start` by `output.len() / 2` per call.
/// Each source resamples to `ceil(source_frames * rate / sample_rate)` frames
/// by linear interpolation, holding its last frame at the right edge. `offset`
/// and `length` trim that result without resetting the interpolation phase.
/// Fades run from the trimmed clip edges; where they overlap, the lower gain wins.
/// Only the final sum is rounded and saturated.
///
/// No Android API, permissions or Cargo features are required. Returns
/// [`io::ErrorKind::InvalidInput`] without changing `output` for zero rates,
/// partial frames, invalid channel counts or out-of-range gain or pan.
#[doc(alias = "multitrack")]
#[doc(alias = "resample")]
pub fn mix_stereo_pcm16(
    layers: &[PcmLayer<'_>],
    rate: u32,
    start: u64,
    output: &mut [i16],
) -> io::Result<()> {
    let invalid = |message: &'static str| io::Error::new(io::ErrorKind::InvalidInput, message);
    let (output, tail) = output.as_chunks_mut::<2>();
    if rate == 0 || !tail.is_empty() {
        return Err(invalid(
            "provide a positive output rate and whole stereo frames",
        ));
    }
    for layer in layers {
        let channels = usize::from(layer.channels);
        if layer.sample_rate == 0
            || !matches!(channels, 1 | 2)
            || !layer.samples.len().is_multiple_of(channels)
        {
            return Err(invalid(
                "provide whole mono or stereo PCM16 frames at a positive rate",
            ));
        }
        if !layer.gain.is_finite() || layer.gain < 0.0 || !(-1.0..=1.0).contains(&layer.pan) {
            return Err(invalid(
                "use a finite nonnegative gain and pan between -1 and 1",
            ));
        }
    }

    // Bound scratch space independently of the length of an export.
    const BLOCK: usize = 256;
    let mut block_start = u128::from(start);
    for block in output.chunks_mut(BLOCK) {
        let mut sum = [[0.0; 2]; BLOCK];
        for layer in layers {
            layer.add_to(rate, block_start, &mut sum[..block.len()]);
        }
        for (frame, &[left, right]) in block.iter_mut().zip(&sum) {
            *frame = [left.round() as i16, right.round() as i16];
        }
        block_start += block.len() as u128;
    }
    Ok(())
}

impl PcmLayer<'_> {
    fn add_to(&self, rate: u32, block_start: u128, block: &mut [[f64; 2]]) {
        if self.fade_in == 0 && self.fade_out == 0 && self.sample_rate.is_multiple_of(rate) {
            self.add_integral_to(self.sample_rate / rate, block_start, block);
        } else {
            self.add_interpolated_to(rate, block_start, block);
        }
    }

    // With an integral step, every untrimmed output boundary lands on an
    // exact source frame. Compute the same ceil length in output frames
    // before applying the original trim and timeline intersection.
    #[inline(never)]
    fn add_integral_to(&self, step: u32, block_start: u128, block: &mut [[f64; 2]]) {
        let start = u128::from(self.start);
        let block_end = block_start + block.len() as u128;
        if start >= block_end || self.gain == 0.0 {
            return;
        }
        let channels = usize::from(self.channels);
        let offset = u128::from(self.offset);
        let total = ((self.samples.len() / channels) as u128).div_ceil(u128::from(step));
        let length = total.saturating_sub(offset)
            .min(self.length.map_or(u128::MAX, u128::from));
        let first = start.max(block_start);
        let last = (start + length).min(block_end);
        if first >= last {
            return;
        }
        let source = (offset + first - start) * u128::from(step);
        let target = &mut block[(first - block_start) as usize..(last - block_start) as usize];
        let pan = f64::from(self.pan);
        let left = f64::from(self.gain) * (1.0 - pan.max(0.0));
        let right = f64::from(self.gain) * (1.0 + pan.min(0.0));
        add_integral_samples(
            &self.samples[source as usize * channels..],
            channels, step as usize, left, right, target,
        );
    }

    #[inline(never)]
    fn add_interpolated_to(&self, rate: u32, block_start: u128, block: &mut [[f64; 2]]) {
        let start = u128::from(self.start);
        let block_end = block_start + block.len() as u128;
        if start >= block_end || self.gain == 0.0 {
            return;
        }

        // Measure phase from the untrimmed source in units of 1/rate source
        // frames. A cut limits playback, not the samples used for interpolation.
        let channels = usize::from(self.channels);
        let first = start.max(block_start);
        let offset = u128::from(self.offset);
        let source_rate = u128::from(self.sample_rate);
        let phase = (offset + (first - start)) * source_rate;
        let mut end_phase = (self.samples.len() / channels) as u128 * u128::from(rate);
        if let Some(length) = self.length {
            end_phase = end_phase.min((offset + u128::from(length)) * source_rate);
        }
        if phase >= end_phase {
            return;
        }
        let end = start + (end_phase.div_ceil(source_rate) - offset);
        let last = end.min(block_end);
        let target = &mut block[(first - block_start) as usize..(last - block_start) as usize];
        let mut source = (phase / u128::from(rate)) as u64;
        let mut fraction = (phase % u128::from(rate)) as u64;
        let step = u64::from(self.sample_rate / rate);
        let remainder = u64::from(self.sample_rate % rate);
        let pan = f64::from(self.pan);
        let left = f64::from(self.gain) * (1.0 - pan.max(0.0));
        let right = f64::from(self.gain) * (1.0 + pan.min(0.0));

        for (time, frame) in (first..last).zip(target) {
            let i = source as usize * channels;
            let j = (i + channels).min(self.samples.len() - channels);
            let t = fraction as f64 / f64::from(rate);
            let sample = |channel: usize| {
                let a = f64::from(self.samples[i + channel]);
                let b = f64::from(self.samples[j + channel]);
                a + (b - a) * t
            };
            let fade = ramp(time - start, self.fade_in).min(ramp(end - 1 - time, self.fade_out));
            frame[0] += sample(0) * left * fade;
            frame[1] += sample(channels - 1) * right * fade;

            source += step;
            fraction += remainder;
            if fraction >= u64::from(rate) {
                fraction -= u64::from(rate);
                source += 1;
            }
        }
    }
}

// Integral source steps with no fades need neither interpolation nor
// per-frame phase/ramp evaluation. Keep each channel's original addition
// and gain multiplication separate, including stereo channel ordering.
#[inline(never)]
fn add_integral_samples(
    samples: &[i16], channels: usize, step: usize, left: f64, right: f64,
    target: &mut [[f64; 2]],
) {
    if channels == 1 {
        if step == 1 {
            for (&sample, frame) in samples.iter().zip(target) {
                let sample = f64::from(sample);
                frame[0] += sample * left;
                frame[1] += sample * right;
            }
        } else {
            for (&sample, frame) in samples.iter().step_by(step).zip(target) {
                let sample = f64::from(sample);
                frame[0] += sample * left;
                frame[1] += sample * right;
            }
        }
    } else {
        let pairs = samples.as_chunks::<2>().0;
        if step == 1 {
            for (&[a, b], frame) in pairs.iter().zip(target) {
                frame[0] += f64::from(a) * left;
                frame[1] += f64::from(b) * right;
            }
        } else {
            for (&[a, b], frame) in pairs.iter().step_by(step).zip(target) {
                frame[0] += f64::from(a) * left;
                frame[1] += f64::from(b) * right;
            }
        }
    }
}

fn ramp(distance: u128, frames: u64) -> f64 {
    if distance < u128::from(frames) {
        distance as f64 / frames as f64
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mono(samples: &[i16]) -> PcmLayer<'_> {
        PcmLayer {
            samples,
            channels: 1,
            sample_rate: 48_000,
            start: 0,
            offset: 0,
            length: None,
            gain: 1.0,
            pan: 0.0,
            fade_in: 0,
            fade_out: 0,
        }
    }

    #[test]
    fn mixes_only_the_overlap_with_resampling_and_balance() {
        let layers = [
            PcmLayer {
                start: 2,
                sample_rate: 2,
                gain: 2.0,
                pan: -0.5,
                ..mono(&[30, 120, 210])
            },
            PcmLayer {
                start: 3,
                channels: 2,
                sample_rate: 6,
                pan: 0.5,
                ..mono(&[20, -30, 999, 999, -40, 50])
            },
        ];
        let mut out = [9; 14];
        mix_stereo_pcm16(&layers, 3, 1, &mut out).unwrap();
        assert_eq!(
            out,
            [0, 0, 60, 30, 190, 60, 280, 200, 420, 210, 420, 210, 0, 0]
        );
    }

    #[test]
    fn rounds_and_clips_only_after_summing() {
        let loud = PcmLayer {
            gain: 4.0,
            ..mono(&[10_000, -10_000, 20_000, -20_000])
        };
        let quiet = PcmLayer {
            start: 4,
            gain: 0.25,
            ..mono(&[1])
        };
        let layers = [loud, mono(&[-30_000, 30_000]), quiet, quiet];
        let mut out = [0; 10];
        mix_stereo_pcm16(&layers, 48_000, 0, &mut out).unwrap();
        let expected = [10_000, -10_000, i16::MAX, i16::MIN, 1];
        assert_eq!(out.as_chunks::<2>().0, expected.map(|s| [s, s]));
    }

    #[test]
    fn overlapping_fades_count_from_the_resampled_clip_edges() {
        let layer = PcmLayer {
            pan: 1.0,
            fade_in: 4,
            fade_out: 4,
            ..mono(&[600; 3])
        };
        let mut out = [9; 12];
        mix_stereo_pcm16(&[layer], 96_000, 0, &mut out).unwrap();
        assert_eq!(out, [0, 0, 0, 150, 0, 300, 0, 300, 0, 150, 0, 0]);

        let trimmed = PcmLayer {
            samples: &[600; 5],
            offset: 1,
            length: Some(6),
            ..layer
        };
        let mut cropped = [9; 12];
        mix_stereo_pcm16(&[trimmed], 96_000, 0, &mut cropped).unwrap();
        assert_eq!(cropped, out);
    }

    #[test]
    fn splitting_between_source_frames_preserves_resampling_phase() {
        let clip = PcmLayer {
            sample_rate: 44_100,
            start: 7,
            ..mono(&[0, 160, 320, 480, 640, 800])
        };
        let parts = [
            PcmLayer {
                length: Some(3),
                ..clip
            },
            PcmLayer {
                start: clip.start + 3,
                offset: 3,
                ..clip
            },
        ];
        let mut whole = [0; 16];
        let mut split = [9; 16];
        mix_stereo_pcm16(&[clip], 48_000, clip.start, &mut whole).unwrap();
        mix_stereo_pcm16(&parts, 48_000, clip.start, &mut split).unwrap();
        assert_eq!(split[3 * 2], 441);
        assert_eq!(split, whole);
    }

    #[test]
    fn arbitrary_blocks_match_one_render_near_the_timeline_limit() {
        let start = u64::MAX - 511;
        let samples: Vec<_> = (0..441).map(|i| i * 60).collect();
        let layer = PcmLayer {
            sample_rate: 44_100,
            start: start + 1,
            fade_in: 200,
            fade_out: 200,
            ..mono(&samples)
        };
        let layers = [mono(&[123]), layer];
        let mut whole = [0; 1024];
        let mut split = [9; 1024];
        mix_stereo_pcm16(&layers, 48_000, start, &mut whole).unwrap();
        assert_eq!(whole[241 * 2], 13_230);
        for (i, block) in split.chunks_mut(37 * 2).enumerate() {
            mix_stereo_pcm16(&layers, 48_000, start + (i * 37) as u64, block).unwrap();
        }
        assert_eq!(split, whole);
    }

    #[test]
    fn rejects_invalid_formats_and_controls_before_writing() {
        let valid = mono(&[1]);
        let mut out = [9; 2];
        for (channels, sample_rate, gain, pan) in [
            (0, 1, 1.0, 0.0),
            (2, 1, 1.0, 0.0),
            (1, 0, 1.0, 0.0),
            (1, 1, f32::INFINITY, 0.0),
            (1, 1, -1.0, 0.0),
            (1, 1, 1.0, f32::NAN),
            (1, 1, 1.0, 1.1),
        ] {
            let bad = PcmLayer {
                channels,
                sample_rate,
                gain,
                pan,
                ..valid
            };
            let err = mix_stereo_pcm16(&[valid, bad], 48_000, 0, &mut out).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        }
        assert!(mix_stereo_pcm16(&[], 0, 0, &mut out).is_err());
        assert!(mix_stereo_pcm16(&[], 48_000, 0, &mut out[..1]).is_err());
        assert_eq!(out, [9, 9]);
    }
}

#[cfg(test)]
#[test]
fn integral_mix_matches_interpolation_bits_and_preserves_clip_boundaries() {
    let samples: Vec<i16> = (0..2048_u32).map(|i| {
        if i % 17 == 0 { i16::MIN } else if i % 13 == 0 { i16::MAX }
        else if i % 7 == 0 { 0 } else { i.wrapping_mul(1_664_525) as i16 }
    }).collect();
    for channels in [1_usize, 2] {
        for step in [1_usize, 2, 3, 7] {
            for gain in [0.0, 0.25, 1.0, 2.0, f32::MAX] {
                for pan in [-1.0_f32, -0.5, -0.0, 0.0, 0.25, 1.0] {
                    let left = f64::from(gain) * (1.0 - f64::from(pan).max(0.0));
                    let right = f64::from(gain) * (1.0 + f64::from(pan).min(0.0));
                    for first in [0_usize, 1, 3, samples.len() / channels - 1] {
                        let frames = ((samples.len() / channels - first).div_ceil(step)).min(256);
                        let mut actual = vec![[-0.0, 3.125]; frames];
                        let mut expected = actual.clone();
                        for (at, out) in expected.iter_mut().enumerate() {
                            let i = (first + at * step) * channels;
                            let j = (i + channels).min(samples.len() - channels);
                            let sample = |channel: usize| {
                                let a = f64::from(samples[i + channel]);
                                let b = f64::from(samples[j + channel]);
                                a + (b - a) * 0.0
                            };
                            out[0] += sample(0) * left * 1.0;
                            out[1] += sample(channels - 1) * right * 1.0;
                        }
                        add_integral_samples(&samples[first * channels..], channels, step, left, right, &mut actual);
                        for (a, b) in actual.into_iter().zip(expected) {
                            assert_eq!(a.map(f64::to_bits), b.map(f64::to_bits));
                        }
                    }
                }
            }
        }
    }
    let layers = [
        PcmLayer {
            samples: &samples, channels: 2, sample_rate: 48_000,
            start: 7, offset: 3, length: Some(777), gain: 0.25, pan: -0.5,
            fade_in: 0, fade_out: 0,
        },
        PcmLayer {
            samples: &samples, channels: 1, sample_rate: 96_000,
            start: 9, offset: 11, length: Some(901), gain: 0.5, pan: 0.25,
            fade_in: 0, fade_out: 0,
        },
    ];
    let mut whole = [9; 2048];
    mix_stereo_pcm16(&layers, 48_000, 0, &mut whole).unwrap();
    let mut split = [9; 2048];
    for (i, block) in split.chunks_mut(74).enumerate() {
        mix_stereo_pcm16(&layers, 48_000, (i * 37) as u64, block).unwrap();
    }
    assert_eq!(whole, split);

    // The timeline uses widened positions, even if a render block crosses
    // u64::MAX; an excessive trim offset is empty instead of overflowing.
    let layer = PcmLayer {
        samples: &[11, 22, 33, 44, 55], channels: 1, sample_rate: 96_000,
        start: u64::MAX - 1, offset: 1, length: Some(10), gain: 1.0, pan: 0.0,
        fade_in: 0, fade_out: 0,
    };
    let mut out = [9; 10];
    mix_stereo_pcm16(&[layer], 48_000, u64::MAX - 2, &mut out).unwrap();
    assert_eq!(out, [0, 0, 33, 33, 55, 55, 0, 0, 0, 0]);
    mix_stereo_pcm16(&[PcmLayer { offset: u64::MAX, ..layer }], 48_000, u64::MAX, &mut out).unwrap();
    assert_eq!(out, [0; 10]);
}
