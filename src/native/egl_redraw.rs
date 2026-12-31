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
        // In one pass detect an already covered rectangle and record
        // which existing slots the incoming rectangle covers. Do not mutate
        // a region until we know the incoming rectangle is not redundant.
        const _: () = assert!(MAX_RECTS <= u8::BITS as usize);
        let mut remove = 0u8;
        for (i, rect) in self.rectangles[..self.count].iter().enumerate() {
            if let Some(rect) = rect {
                if rect.covers(next) {
                    return Some(());
                }
                if next.covers(*rect) {
                    remove |= 1u8 << i;
                }
            }
        }
        let mut keep = self.count;
        if remove != 0 {
            // Only compact if the incoming rectangle replaces older slots.
            keep = remove.trailing_zeros() as usize;
            for i in keep + 1..self.count {
                if remove & (1u8 << i) == 0 {
                    self.rectangles[keep] = self.rectangles[i];
                    keep += 1;
                }
            }
            self.rectangles[keep..self.count].fill(None);
            self.count = keep;
        }
        if keep == MAX_RECTS {
            // Only compact on overflow: preserve the existing region order
            // and avoid extra geometry work on the ordinary bounded path.
            return self.merge_for_room(next);
        }
        self.rectangles[keep] = Some(next);
        self.count += 1;
        Some(())
    }

    fn merge_for_room(&mut self, next: PixelRect) -> Option<()> {
        // Prefer folding the incoming rectangle directly into one existing
        // slot. Otherwise one exact pair of earlier rectangles frees a slot.
        // Never extend the union to include a pixel not in the repair plan.
        for slot in &mut self.rectangles {
            if let Some(merged) = exact_rect_union((*slot)?, next) {
                *slot = Some(merged);
                return Some(());
            }
        }
        for i in 0..MAX_RECTS {
            for j in i + 1..MAX_RECTS {
                if let Some(merged) = exact_rect_union(self.rectangles[i]?, self.rectangles[j]?) {
                    self.rectangles[i] = Some(merged);
                    self.rectangles.copy_within(j + 1..MAX_RECTS, j);
                    self.rectangles[MAX_RECTS - 1] = Some(next);
                    return Some(());
                }
            }
        }
        // Overlapping shapes need not share an exact edge span. If one
        // rectangle is already covered by the union of the others, it
        // contributes no pixels and can be omitted to stay within budget.
        if covered_by_union(next, self.rectangles.iter().copied().flatten()) {
            return Some(());
        }
        for i in 0..MAX_RECTS {
            let target = self.rectangles[i]?;
            let cover = self.rectangles.iter().enumerate()
                .filter(|(j, _)| *j != i).filter_map(|(_, rect)| *rect)
                .chain(core::iter::once(next));
            if covered_by_union(target, cover) {
                self.rectangles.copy_within(i + 1..MAX_RECTS, i);
                self.rectangles[MAX_RECTS - 1] = Some(next);
                return Some(());
            }
        }
        None
    }
}

// Sweep only rectangle-edge slabs, not pixels. Within each slab, coverage
// is constant in x; greedily extending the y prefix proves complete
// coverage, including edge contact. The caller supplies at most MAX_RECTS
// covers, and no coordinate-sized temporary storage or arithmetic is needed.
fn covered_by_union(target: PixelRect, covers: impl Iterator<Item = PixelRect> + Clone) -> bool {
    let (tx, ty) = (target.x(), target.y());
    let mut left = tx.start;
    while left < tx.end {
        let mut right = tx.end;
        let mut first_bottom = ty.start;
        for rect in covers.clone() {
            let (x, y) = (rect.x(), rect.y());
            let edge = if x.start > left { x.start } else if x.end > left { x.end } else { right };
            right = right.min(edge);
            // Because right ends at the nearest edge, a rectangle
            // containing left spans the entire half-open slab. Extend
            // the first y prefix while finding that edge.
            let candidate = if x.start <= left && x.end > left && y.start <= ty.start { y.end.min(ty.end) } else { ty.start };
            first_bottom = first_bottom.max(candidate);
        }
        if first_bottom == ty.start { return false; }
        let mut top = first_bottom;
        while top < ty.end {
            let mut bottom = top;
            for rect in covers.clone() {
                let (x, y) = (rect.x(), rect.y());
                if x.start <= left && x.end > left && y.start <= top {
                    bottom = bottom.max(y.end.min(ty.end));
                }
            }
            if bottom == top { return false; }
            top = bottom;
        }
        left = right;
    }
    true
}

// A single rectangle can represent two equal-span intervals with no gap
// (including edge contact), without a bounding box over undamaged pixels.
fn exact_rect_union(a: PixelRect, b: PixelRect) -> Option<PixelRect> {
    let (ax, ay, bx, by) = (a.x(), a.y(), b.x(), b.y());
    if ay == by && ax.start <= bx.end && bx.start <= ax.end {
        PixelRect::new(ax.start.min(bx.start) as i32, ay.start as i32,
            ax.end.max(bx.end) as i32, ay.end as i32)
    } else if ax == bx && ay.start <= by.end && by.start <= ay.end {
        PixelRect::new(ax.start as i32, ay.start.min(by.start) as i32,
            ax.end as i32, ay.end.max(by.end) as i32)
    } else {
        None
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
        let EglRedrawPlan::Partial(region) = history.plan(size, Some(2), &next) else {
            panic!("adjacent repair rectangles compact exactly")
        };
        assert_eq!(region.rectangles().count(), MAX_RECTS);
        let disjoint_size = (64, 8);
        history.record(disjoint_size, Some(&[rect(20)]));
        let disjoint = (0..MAX_RECTS as i32).map(|i| rect(2 * i)).collect::<Vec<_>>();
        assert_eq!(history.plan(disjoint_size, Some(2), &disjoint), EglRedrawPlan::Full);
        history.reset();
        assert_eq!(history.plan(size, Some(1), &[rect(1)]), EglRedrawPlan::Full);
    }
}

#[cfg(test)]
#[test]
fn overflow_compaction_keeps_exact_pixel_union_and_unrelated_fallback() {
    fn pixels(rects: impl IntoIterator<Item = PixelRect>) -> std::collections::BTreeSet<(usize, usize)> {
        rects.into_iter().flat_map(|rect| rect.x().flat_map(move |x| rect.y().map(move |y| (x, y)))).collect()
    }
    let shapes: Vec<_> = (0..4).flat_map(|left| (0..4).flat_map(move |top|
        (left + 1..=4).flat_map(move |right| (top + 1..=4).map(move |bottom|
            PixelRect::new(left, top, right, bottom).unwrap())))).collect();
    for &a in &shapes {
        for &b in &shapes {
            if let Some(merged) = exact_rect_union(a, b) {
                assert_eq!(pixels([a,b]), pixels([merged]));
            }
        }
    }
    let size = (32, 32);
    for vertical in [false,true] {
        let strips: Vec<_> = (0..9).map(|i| {
            if vertical { PixelRect::new(0, 2*i, 2, 2*i + 2) }
            else { PixelRect::new(2*i, 0, 2*i + 2, 2) }
        }.unwrap()).collect();
        let mut history = RedrawHistory::default();
        history.record(size, Some(&strips[..1]));
        let EglRedrawPlan::Partial(region) = history.plan(size, Some(2), &strips[1..]) else {
            panic!("connected strips should fit within repair rectangle budget")
        };
        assert_eq!(pixels(strips.iter().copied()), pixels(region.rectangles()));
    }

    // Incoming rectangle cannot merge, but two prior rectangles can.
    let strips: Vec<_> = (0..8).map(|i| PixelRect::new(i, 0, i + 1, 2).unwrap()).collect();
    let separate = PixelRect::new(30, 30, 31, 31).unwrap();
    let mut history = RedrawHistory::default();
    history.record(size, Some(&[separate]));
    let EglRedrawPlan::Partial(region) = history.plan(size, Some(2), &strips) else {
        panic!("one older exact pair should make room")
    };
    assert_eq!(pixels(strips.iter().copied().chain([separate])), pixels(region.rectangles()));
    // At screen scale the repaired region is 9 × 16 × 16 rather than
    // the whole 1920 × 1080 surface. The old overflow path drew all of it.
    let screen = (1920, 1080);
    let strips: Vec<_> = (0..9).map(|i| PixelRect::new(100+16*i, 50, 116+16*i, 66).unwrap()).collect();
    let mut full_size = RedrawHistory::default();
    full_size.record(screen, Some(&strips[..1]));
    let EglRedrawPlan::Partial(region) = full_size.plan(screen, Some(2), &strips[1..]) else {
        panic!("screen strips should stay partial")
    };
    let expected = pixels(strips.iter().copied());
    assert_eq!(expected.len(), 2304);
    assert_eq!(pixels(region.rectangles()), expected);

    let edge = i32::MAX;
    assert_eq!(exact_rect_union(PixelRect::new(edge - 2, 0, edge - 1, 1).unwrap(),
        PixelRect::new(edge - 1, 0, edge, 1).unwrap()), PixelRect::new(edge - 2, 0, edge, 1));
    // Even with a merge opportunity, a history gap remains Full.
    history.record(size, None);
    assert_eq!(history.plan(size, Some(2), &strips), EglRedrawPlan::Full);
}

#[cfg(test)]
#[test]
fn first_union_prefix_preserves_half_open_edges_and_later_y_extensions() {
    let r = |l,t,r,b| PixelRect::new(l,t,r,b).unwrap();
    let end = i32::MAX;
    let target = r(end - 100, end - 100, end, end);
    let mut covers = [
        r(end - 110, end - 110, end - 50, end - 50),
        r(end - 100, end - 50, end - 50, end),
        r(end - 50, end - 100, end, end - 60),
        r(end - 50, end - 60, end, end),
    ];
    for shift in 0..covers.len() {
        covers.rotate_left(shift);
        assert!(covered_by_union(target, covers.into_iter()));
    }
    // Merely touching the left boundary does not cover its first slab.
    let outside = r(end - 110, end - 110, end - 100, end);
    assert!(!covered_by_union(target, [outside, covers[1]].into_iter()));
    // A hole in a later y band or at the first y position must fail.
    let a = r(end - 100, end - 100, end, end - 70);
    let b = r(end - 100, end - 69, end, end);
    assert!(!covered_by_union(target, [a, b].into_iter()));
    assert!(!covered_by_union(target, [b].into_iter()));
}

#[cfg(test)]
#[test]
fn union_containment_matches_pixel_oracle_and_avoids_redundant_overflow() {
    fn mask(rect: PixelRect) -> u64 {
        rect.x().flat_map(|x| rect.y().map(move |y| 1u64 << (x * 4 + y))).fold(0, |a,b| a|b)
    }
    let shapes: Vec<_> = (0..4).flat_map(|left| (0..4).flat_map(move |top|
        (left+1..=4).flat_map(move |right| (top+1..=4).map(move |bottom|
            PixelRect::new(left,top,right,bottom).unwrap())))).collect();
    for &target in &shapes {
        for &a in &shapes {
            for &b in &shapes {
                assert_eq!(covered_by_union(target, [a,b].into_iter()), mask(target) & !(mask(a)|mask(b)) == 0);
            }
        }
    }
    let mut seed = 0x1234_5678_u32;
    for _ in 0..4096 {
        let mut choose = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            shapes[(seed >> 16) as usize % shapes.len()]
        };
        let target = choose();
        let covers: [PixelRect; MAX_RECTS] = core::array::from_fn(|_| choose());
        let union = covers.iter().copied().map(mask).fold(0, |a,b| a|b);
        assert_eq!(covered_by_union(target, covers.into_iter()), mask(target) & !union == 0);
    }

    let rect = |l,t,r,b| PixelRect::new(l,t,r,b).unwrap();
    let a = rect(100,50,116,82);
    let b = rect(112,52,130,80);
    let redundant = rect(104,54,120,78);
    let mut initial = vec![a,b];
    initial.extend((0..6).map(|i| rect(300+20*i,50,304+20*i,54)));
    // No individual rectangle contains the incoming one, and the old
    // pair-only compaction has no exact merge to free a slot.
    assert!(initial.iter().all(|r| !r.covers(redundant) && !redundant.covers(*r)));
    let mut all = initial.clone();
    all.push(redundant);
    assert!(all.iter().enumerate().all(|(i,a)| all[i+1..].iter().all(|b| exact_rect_union(*a,*b).is_none())));
    let mut region = EglRedrawRegion::EMPTY;
    for r in &initial { region.add(*r).unwrap(); }
    region.add(redundant).unwrap();
    assert_eq!(region.rectangles().collect::<Vec<_>>(), initial);
    let screen = (1920,1080);
    let mut history = RedrawHistory::default();
    history.record(screen, Some(&initial));
    let EglRedrawPlan::Partial(repair) = history.plan(screen, Some(2), &[redundant]) else {
        panic!("redundant overlapping rectangles must not force a full repair");
    };
    let pixels = |rects: Vec<PixelRect>| rects.into_iter().flat_map(|r| r.x().flat_map(move |x| r.y().map(move |y| (x,y)))).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(pixels(repair.rectangles().collect()), pixels(initial.clone()));

    // Neither the incoming rectangle nor a single old rectangle covers
    // the old middle piece, but their union does cover it exactly.
    let victim = rect(104,54,120,78);
    let next = rect(112,50,130,80);
    initial[1] = victim;
    let mut region = EglRedrawRegion::EMPTY;
    for r in &initial { region.add(*r).unwrap(); }
    let mut expected = initial.clone();
    expected.push(next);
    assert!(expected.iter().enumerate().all(|(i,a)| expected[i+1..].iter().all(|b| exact_rect_union(*a,*b).is_none())));
    region.add(next).unwrap();
    assert_eq!(region.rectangles().count(), MAX_RECTS);
    assert_eq!(pixels(region.rectangles().collect()), pixels(expected));
}

#[cfg(test)]
#[test]
fn one_pass_region_add_preserves_entire_order_and_overflow_decisions() {
    fn previous(region: &mut EglRedrawRegion, next: PixelRect) -> Option<()> {
        if region.rectangles().any(|rect| rect.covers(next)) {
            return Some(());
        }
        let mut keep = 0;
        for i in 0..region.count {
            if let Some(rect) = region.rectangles[i] {
                if !next.covers(rect) {
                    region.rectangles[keep] = Some(rect);
                    keep += 1;
                }
            }
        }
        region.rectangles[keep..].fill(None);
        region.count = keep;
        if keep == MAX_RECTS {
            return region.merge_for_room(next);
        }
        region.rectangles[keep] = Some(next);
        region.count += 1;
        Some(())
    }

    let mut seed = 0xc01d_1234u32;
    for group in 0..8192 {
        let (mut old, mut new) = (EglRedrawRegion::EMPTY, EglRedrawRegion::EMPTY);
        let limit = if group % 2 == 0 { 5 } else { 64 };
        for _ in 0..20 {
            let mut coordinate = || {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 16) as i32 % limit
            };
            let (x,y) = (coordinate(), coordinate());
            let next = PixelRect::new(x, y, x + 1 + coordinate(), y + 1 + coordinate()).unwrap();
            let before = previous(&mut old, next);
            let after = new.add(next);
            assert_eq!(before, after);
            assert_eq!(old, new, "group {group}");
            assert!(new.rectangles[..new.count].iter().all(Option::is_some));
            assert!(new.rectangles[new.count..].iter().all(Option::is_none));
            if after.is_none() { break; }
        }
    }
}
