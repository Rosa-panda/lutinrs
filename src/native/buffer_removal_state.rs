//! Small loss-detecting batch; no allocation on the native callback path.
pub(super) const CAPACITY: usize = 16;

pub(super) struct Pending<T> {
    pub(super) ids: [Option<T>; CAPACITY],
    len: usize,
}
impl<T: Copy + Eq> Pending<T> {
    pub(super) fn record(&mut self, id: T) -> bool {
        if self.ids[..self.len].contains(&Some(id)) {
            return true;
        }
        if self.len == CAPACITY {
            return false;
        }
        self.ids[self.len] = Some(id);
        self.len += 1;
        true
    }
}
impl<T: Copy> Default for Pending<T> {
    fn default() -> Self {
        Self {
            ids: [None; CAPACITY],
            len: 0,
        }
    }
}

#[cfg(test)]
#[test]
fn deduplicate_report_overflow_and_reuse_after_drain() {
    let mut batch = Pending::default();
    assert!(batch.record(0));
    assert!(batch.record(0));
    for id in 1..CAPACITY {
        assert!(batch.record(id));
    }
    assert!(!batch.record(CAPACITY));
    assert!(batch.record(0));
    let drained = core::mem::take(&mut batch);
    assert!(drained.ids.into_iter().flatten().eq(0..CAPACITY));
    assert!(batch.record(CAPACITY));
    assert_eq!(batch.ids[0], Some(CAPACITY));
}
