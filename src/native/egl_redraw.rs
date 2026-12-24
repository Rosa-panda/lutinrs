//! Bounded per-surface buffer-age repair. Separate from compositor damage.
use super::{PixelRect, egl_damage::MAX_RECTS};
const MAX_HISTORY: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EglRedrawRegion {
    rectangles: [Option<PixelRect>; MAX_RECTS],
    count: usize,
}
impl EglRedrawRegion {
    const EMPTY: Self = Self {
        rectangles: [None; MAX_RECTS],
        count: 0,
    };

    pub fn rectangles(&self) -> impl Iterator<Item = PixelRect> + '_ {
        self.rectangles[..self.count].iter().copied().flatten()
    }

    fn add(&mut self, next: PixelRect) -> Option<()> {
        if self.rectangles().any(|rect| rect.covers(next)) {
            return Some(());
        }
        // Remove older rectangles entirely covered by the incoming one.
        let mut keep = 0;
        for i in 0..self.count {
            if let Some(rect) = self.rectangles[i] {
                if !next.covers(rect) {
                    self.rectangles[keep] = Some(rect);
                    keep += 1;
                }
            }
        }
        self.rectangles[keep..].fill(None);
        self.count = keep;
        *self.rectangles.get_mut(keep)? = Some(next);
        self.count += 1;
        Some(())
    }
}

/// Pixels to repaint in the current back buffer, not the compositor's
/// damage hint for the difference between consecutive surface images.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EglRedrawPlan {
    Full,
    Partial(EglRedrawRegion),
}

/// Whether the driver accepted a pre-render hint, separate from the
/// back-buffer repair plan and any later compositor swap hint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EglPartialRedraw {
    pub plan: EglRedrawPlan,
    pub driver_hint_applied: bool,
}

#[derive(Default)]
pub(crate) struct RedrawHistory {
    size: Option<(i32, i32)>,
    next: usize,
    count: usize,
    records: [Option<EglRedrawRegion>; MAX_HISTORY],
}

impl RedrawHistory {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Record content deltas only after a successful swap. None marks a full
    /// or otherwise untracked update, never an empty damage set.
    pub(crate) fn record(&mut self, size: (i32, i32), damage: Option<&[PixelRect]>) {
        if self.size != Some(size) {
            self.reset();
            self.size = Some(size);
        }
        self.records[self.next] = damage.and_then(|damage| {
            let mut region = EglRedrawRegion::EMPTY;
            for rect in damage {
                region.add(*rect)?;
            }
            Some(region)
        });
        self.next = (self.next + 1) % MAX_HISTORY;
        self.count = (self.count + 1).min(MAX_HISTORY);
    }

    pub(crate) fn plan(
        &self,
        size: (i32, i32),
        age: Option<u32>,
        delta: &[PixelRect],
    ) -> EglRedrawPlan {
        let Some(needed) = age.and_then(|age| age.checked_sub(1)).map(|n| n as usize) else {
            return EglRedrawPlan::Full;
        };
        if self.size != Some(size) || self.count == 0 || delta.is_empty() || needed > self.count {
            return EglRedrawPlan::Full;
        }
        let mut region = EglRedrawRegion::EMPTY;
        // Start at the newest delta. Most common animated regions cover
        // the exact same pixels in multiple frames, cheaply deduplicated.
        for rect in delta {
            if region.add(*rect).is_none() {
                return EglRedrawPlan::Full;
            }
        }
        for distance in 1..=needed {
            let i = (self.next + MAX_HISTORY - distance) % MAX_HISTORY;
            let Some(damage) = &self.records[i] else {
                return EglRedrawPlan::Full;
            };
            for rect in damage.rectangles() {
                if region.add(rect).is_none() {
                    return EglRedrawPlan::Full;
                }
            }
        }
        EglRedrawPlan::Partial(region)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32) -> PixelRect {
        PixelRect::new(x, 0, x + 1, 1).unwrap()
    }

    #[test]
    fn repair_includes_exact_previous_deltas_and_handles_unknown_boundaries() {
        let size = (24, 8);
        let mut history = RedrawHistory::default();
        assert_eq!(history.plan(size, Some(1), &[rect(1)]), EglRedrawPlan::Full);
        history.record(size, None);
        history.record(size, Some(&[rect(2)]));
        history.record(size, Some(&[rect(3)]));
        let EglRedrawPlan::Partial(region) = history.plan(size, Some(3), &[rect(4), rect(3)])
        else {
            panic!("missing known damage")
        };
        assert_eq!(
            region.rectangles().collect::<Vec<_>>(),
            [rect(4), rect(3), rect(2)]
        );
        assert_eq!(history.plan(size, Some(4), &[rect(4)]), EglRedrawPlan::Full);
        assert_eq!(history.plan(size, Some(0), &[rect(4)]), EglRedrawPlan::Full);
        assert_eq!(
            history.plan(size, Some(99), &[rect(4)]),
            EglRedrawPlan::Full
        );
        assert_eq!(
            history.plan((25, 8), Some(1), &[rect(4)]),
            EglRedrawPlan::Full
        );
    }

    #[test]
    fn rotated_ring_remains_bounded_and_region_overflow_falls_back() {
        let size = (24, 8);
        let mut history = RedrawHistory::default();
        for x in 0..9 {
            history.record(size, Some(&[rect(x)]));
        }
        let EglRedrawPlan::Partial(region) = history.plan(size, Some(5), &[rect(9)]) else {
            panic!("missing tracked buffers")
        };
        assert_eq!(
            region.rectangles().collect::<Vec<_>>(),
            [rect(9), rect(8), rect(7), rect(6), rect(5)]
        );
        let next = (10..18).map(rect).collect::<Vec<_>>();
        assert_eq!(history.plan(size, Some(2), &next), EglRedrawPlan::Full);
        history.reset();
        assert_eq!(history.plan(size, Some(1), &[rect(1)]), EglRedrawPlan::Full);
    }
}
