use std::ops::Range;

/// Maps a zoomable window of audio samples, video frames or time series to a horizontal axis.
///
/// Use the same units for coordinates and width (pixels, or dp for a UI canvas).
/// Frames occupy half-open intervals: the last visible boundary is the end of
/// the window, not the index of its last frame. No Android APIs are required.
#[doc(alias = "waveform")]
#[doc(alias = "timeline")]
#[derive(Clone, Copy, Debug)]
pub struct TimelineViewport {
    total: u64,
    start: u64,
    span: u64,
    pan_remainder: f64,
}

impl TimelineViewport {
    /// Shows all `total` frames, or returns `None` for an empty timeline.
    pub fn new(total: u64) -> Option<Self> {
        (total != 0).then_some(Self {
            total,
            start: 0,
            span: total,
            pan_remainder: 0.0,
        })
    }

    /// Returns the nonempty, half-open range of visible frames.
    pub fn visible(&self) -> Range<u64> {
        self.start..self.start + self.span
    }

    /// Maps a frame boundary to its horizontal position, even outside the window.
    /// Invalid widths yield zero. Extreme positions saturate at finite `f32` limits.
    pub fn position(&self, frame: u64, width: f32) -> f32 {
        if !width.is_finite() || width <= 0.0 {
            return 0.0;
        }
        // Subtract before converting so adjacent frames stay distinct near u64::MAX.
        let offset = i128::from(frame) - i128::from(self.start);
        let x = offset as f64 / self.span as f64 * f64::from(width);
        x.clamp(f32::MIN as f64, f32::MAX as f64) as f32
    }

    /// Returns the nearest visible boundary, including the end, rounding ties up.
    /// Outside coordinates clamp to the edges. NaN or an invalid width yields the start.
    pub fn frame_at(&self, x: f32, width: f32) -> u64 {
        if !width.is_finite() || width <= 0.0 || x.is_nan() {
            return self.start;
        }
        self.start + scale(self.span, x.clamp(0.0, width), width).0
    }

    /// Zooms in for `factor > 1` and out for `0 < factor < 1`, down to one frame.
    /// Keeps the nearest boundary under the anchor unless a timeline edge prevents it.
    /// Outside anchors clamp to the edges. Nonfinite inputs and nonpositive widths
    /// or factors are ignored.
    pub fn zoom(&mut self, factor: f32, anchor_x: f32, width: f32) {
        if !factor.is_finite()
            || factor <= 0.0
            || !anchor_x.is_finite()
            || !width.is_finite()
            || width <= 0.0
        {
            return;
        }
        let span = scale(self.span, 1.0, factor).0.clamp(1, self.total);
        if span == self.span {
            return;
        }
        let x = anchor_x.clamp(0.0, width);
        let anchor = self.frame_at(x, width);
        let offset = scale(span, x, width).0;
        self.start = anchor.saturating_sub(offset).min(self.total - span);
        self.span = span;
        self.pan_remainder = 0.0;
    }

    /// Moves the window by `delta_x` pixels, positive toward later frames.
    /// Fractional frames accumulate across calls until an edge or a zoom is reached.
    /// Nonfinite inputs and nonpositive widths are ignored.
    pub fn pan(&mut self, delta_x: f32, width: f32) {
        if !delta_x.is_finite() || delta_x == 0.0 || !width.is_finite() || width <= 0.0 {
            return;
        }
        let (frames, fraction) = scale(self.span, delta_x.abs(), width);
        let sign = if delta_x < 0.0 { -1 } else { 1 };
        let remainder = self.pan_remainder + fraction * sign as f64;
        // An exact half left over from rounding the drag must not undo that step.
        let carry = remainder.round_ties_even();
        let start = i128::from(self.start) + sign * i128::from(frames) + carry as i128;
        let last = self.total - self.span;
        self.start = start.clamp(0, i128::from(last)) as u64;
        self.pan_remainder = remainder - carry;
        if start != i128::from(self.start)
            || (self.start == 0 && self.pan_remainder < 0.0)
            || (self.start == last && self.pan_remainder > 0.0)
        {
            self.pan_remainder = 0.0;
        }
    }
}

// Round count * x / width and retain the signed fraction for incremental drags.
// A u64 count can lose thousands of frames in f64. Each nonnegative f32 here
// has at most 24 significant bits, so the unshifted product needs only 88 bits.
fn scale(count: u64, x: f32, width: f32) -> (u64, f64) {
    fn parts(value: f32) -> (u128, i32) {
        let bits = value.to_bits();
        let exponent = (bits >> 23) as i32;
        let mantissa = if exponent == 0 {
            bits
        } else {
            (bits & 0x7fffff) | 0x800000
        };
        (mantissa as u128, exponent.max(1))
    }

    if x == 0.0 {
        return (0, 0.0);
    }
    let (mut n, nx) = parts(x);
    let (mut d, dx) = parts(width);
    n *= u128::from(count);
    let shift = nx - dx;
    if shift > 0 {
        if shift as u32 > n.leading_zeros() {
            return (u64::MAX, 0.0);
        }
        n <<= shift;
    } else {
        if (-shift) as u32 > d.leading_zeros() {
            return (0, 0.0);
        }
        d <<= -shift;
    }
    let whole = n / d;
    if whole >= u128::from(u64::MAX) {
        return (u64::MAX, 0.0);
    }
    let rem = n % d;
    if rem >= d - rem {
        (whole as u64 + 1, -((d - rem) as f64 / d as f64))
    } else {
        (whole as u64, rem as f64 / d as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::TimelineViewport;

    #[test]
    fn visible_boundaries_and_anchored_zoom() {
        assert!(TimelineViewport::new(0).is_none());
        let mut view = TimelineViewport::new(100).unwrap();
        assert_eq!(view.visible(), 0..100);
        view.zoom(2.0, 40.0, 200.0);
        assert_eq!(view.visible(), 10..60);
        assert_eq!(view.position(20, 200.0), 40.0);
        assert_eq!(view.position(0, 200.0), -40.0);
        assert_eq!(view.position(70, 200.0), 240.0);
        assert_eq!(view.frame_at(-1.0, 200.0), 10);
        assert_eq!(view.frame_at(42.0, 200.0), 21);
        assert_eq!(view.frame_at(201.0, 200.0), 60);
        view.zoom(0.5, 40.0, 200.0);
        assert_eq!(view.visible(), 0..100);
    }

    #[test]
    fn small_drags_accumulate_without_overscroll() {
        let mut view = TimelineViewport::new(20).unwrap();
        view.zoom(2.0, 0.0, 100.0);
        view.pan(-500.0, 100.0);
        for _ in 0..10 {
            view.pan(1.0, 100.0);
        }
        assert_eq!(view.visible(), 1..11);
        view.pan(100.0, 100.0);
        assert_eq!(view.visible(), 10..20);
        view.pan(-30.0, 100.0);
        assert_eq!(view.visible(), 7..17);
    }

    #[test]
    fn extreme_lengths_and_invalid_inputs() {
        let end = u64::MAX;
        let mut view = TimelineViewport::new(end).unwrap();
        assert_eq!(view.frame_at(1.0, 3.0), end / 3);
        view.zoom(f32::MAX, 100.0, 100.0);
        assert_eq!(view.visible(), end - 1..end);
        assert_eq!(view.position(end, 100.0), 100.0);
        assert_eq!(view.position(0, f32::MAX), f32::MIN);
        assert_eq!(view.frame_at(50.0, 100.0), end);
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            view.zoom(bad, 0.0, 100.0);
            view.pan(-100.0, bad);
            assert_eq!(view.position(end, bad), 0.0);
            assert_eq!(view.frame_at(100.0, bad), end - 1);
        }
        assert_eq!(view.visible(), end - 1..end);
        view.pan(-f32::MAX, f32::from_bits(1));
        assert_eq!(view.visible(), 0..1);
        view.zoom(f32::from_bits(1), 0.0, 100.0);
        assert_eq!(view.visible(), 0..end);
    }
}
