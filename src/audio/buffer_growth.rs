//! Pure policy for optional, one-burst output-buffer growth.
use core::num::NonZeroU32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CounterChange {
    Baseline,
    Unchanged,
    Advanced,
}

#[derive(Default)]
pub(super) struct XRunHistory(Option<u32>);

impl XRunHistory {
    pub(super) fn reset(&mut self) {
        self.0 = None;
    }

    pub(super) fn observe(&mut self, count: u32) -> CounterChange {
        match self.0.replace(count) {
            Some(previous) if count > previous => CounterChange::Advanced,
            Some(previous) if count == previous => CounterChange::Unchanged,
            // A counter reset/wrap is not evidence of new underruns.
            _ => CounterChange::Baseline,
        }
    }
}

pub(super) fn next_request(
    current: NonZeroU32,
    burst: NonZeroU32,
    capacity: NonZeroU32,
    max_request: NonZeroU32,
) -> Option<NonZeroU32> {
    let limit = capacity.min(max_request);
    if current >= limit {
        return None;
    }
    NonZeroU32::new(current.get().saturating_add(burst.get()).min(limit.get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reacts_once_to_an_increase_and_rebaselines_after_counter_reset() {
        let mut history = XRunHistory::default();
        assert_eq!(history.observe(15), CounterChange::Baseline);
        assert_eq!(history.observe(15), CounterChange::Unchanged);
        assert_eq!(history.observe(18), CounterChange::Advanced);
        assert_eq!(history.observe(18), CounterChange::Unchanged);
        assert_eq!(history.observe(1), CounterChange::Baseline);
        assert_eq!(history.observe(2), CounterChange::Advanced);
        history.reset();
        assert_eq!(history.observe(2), CounterChange::Baseline);
    }

    #[test]
    fn grows_one_burst_with_independent_app_and_platform_caps() {
        let n = |value| NonZeroU32::new(value).unwrap();
        assert_eq!(next_request(n(192), n(96), n(384), n(400)), Some(n(288)));
        assert_eq!(next_request(n(192), n(96), n(384), n(200)), Some(n(200)));
        assert_eq!(next_request(n(192), n(96), n(200), n(384)), Some(n(200)));
        assert_eq!(next_request(n(200), n(96), n(384), n(200)), None);
        assert_eq!(next_request(n(256), n(96), n(384), n(200)), None);
        assert_eq!(
            next_request(n(u32::MAX - 2), n(96), n(u32::MAX), n(u32::MAX)),
            Some(n(u32::MAX))
        );
    }
}
