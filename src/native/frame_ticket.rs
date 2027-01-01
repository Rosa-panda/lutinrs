#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FrameError {
    NoLooper,
    DeviceUnsupported { requires: &'static str },
    Unavailable,
    Busy,
    TokenExhausted,
    Stale,
    InvalidTimestamp,
    InvalidTimeline,
}
impl core::fmt::Display for FrameError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoLooper => f.write_str("Call from a thread that has an ALooper (the UI thread, or a thread you prepared a Looper on)"),
            Self::DeviceUnsupported { requires } => write!(f, "This device's libandroid.so lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::Unavailable => f.write_str("The thread's AChoreographer could not be used: no instance, the thread is exiting, or a Java exception was pending; call from a live looper thread with no pending exception"),
            Self::Busy => f.write_str("A frame callback is already pending on this thread; wait for it or drop its ticket before requesting another"),
            Self::TokenExhausted => f.write_str("This thread used up its frame callback IDs; continue on a new thread"),
            Self::Stale => f.write_str("This frame ticket was already read or replaced; request a new frame"),
            Self::InvalidTimestamp => f.write_str("Android reported a negative frame time; skip this frame"),
            Self::InvalidTimeline => f.write_str("Android reported malformed frame timelines; skip this frame's timeline data"),
        }
    }
}
impl std::error::Error for FrameError {}
/// Platform timeline for the app's next rendering work. These
/// timestamps are predictions/deadlines, not measured frame throughput.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreferredFrameTimeline {
    pub vsync_id: i64,
    pub expected_presentation_ns: u64,
    pub deadline_ns: u64,
}
/// One presentation target obtained from an actual native frame callback.
/// It is consumed when tagging a transaction. A stale target can be ignored
/// by Android; this is not proof of when a transaction was displayed.
#[cfg(target_os = "android")]
#[derive(Debug)]
pub struct NativePresentationTarget(PreferredFrameTimeline);
#[cfg(target_os = "android")]
impl NativePresentationTarget {
    pub(crate) fn from_platform(timeline: PreferredFrameTimeline) -> Self {
        Self(timeline)
    }
    pub fn timing(&self) -> PreferredFrameTimeline {
        self.0
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameTiming {
    pub frame_time_ns: u64,
    pub preferred: Option<PreferredFrameTimeline>,
}
impl FrameTiming {
    pub(crate) fn legacy(nanos: i64) -> Result<Self, FrameError> {
        Ok(Self {
            frame_time_ns: u64::try_from(nanos).map_err(|_| FrameError::InvalidTimestamp)?,
            preferred: None,
        })
    }
    pub(crate) fn timeline(
        nanos: i64,
        vsync_id: i64,
        expected: i64,
        deadline: i64,
    ) -> Result<Self, FrameError> {
        let mut result = Self::legacy(nanos)?;
        result.preferred = Some(timeline_values(vsync_id, expected, deadline)?);
        Ok(result)
    }
}

pub(crate) fn timeline_values(
    vsync_id: i64,
    expected: i64,
    deadline: i64,
) -> Result<PreferredFrameTimeline, FrameError> {
    if vsync_id < 0 || deadline < 0 || expected < deadline {
        return Err(FrameError::InvalidTimeline);
    }
    Ok(PreferredFrameTimeline {
        vsync_id,
        expected_presentation_ns: expected as u64,
        deadline_ns: deadline as u64,
    })
}

pub(crate) fn choose_timeline(
    minimum_deadline_ns: u64,
    preferred_index: usize,
    candidates: impl IntoIterator<Item = Result<PreferredFrameTimeline, FrameError>>,
) -> Result<Option<PreferredFrameTimeline>, FrameError> {
    let mut best: Option<(PreferredFrameTimeline, bool)> = None;
    for (index, candidate) in candidates.into_iter().enumerate() {
        let candidate = candidate?;
        if candidate.deadline_ns < minimum_deadline_ns {
            continue;
        }
        let is_preferred = index == preferred_index;
        if best.is_none_or(|(prior, prior_preferred)| {
            (candidate.expected_presentation_ns, !is_preferred)
                < (prior.expected_presentation_ns, !prior_preferred)
        }) {
            best = Some((candidate, is_preferred));
        }
    }
    Ok(best.map(|(value, _)| value))
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Waiting { minimum_deadline_ns: Option<u64> },
    Cancelled,
    Ready(Result<FrameTiming, FrameError>),
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameSlot {
    next: usize,
    current: Option<(usize, Phase)>,
}
impl FrameSlot {
    pub const fn new() -> Self {
        Self {
            next: 1,
            current: None,
        }
    }
    pub fn reserve(&mut self) -> Result<usize, FrameError> {
        self.reserve_with_minimum(None)
    }
    pub fn reserve_with_minimum(
        &mut self,
        minimum_deadline_ns: Option<u64>,
    ) -> Result<usize, FrameError> {
        if self.current.is_some() {
            return Err(FrameError::Busy);
        }
        let id = self.next;
        self.next = id.checked_add(1).ok_or(FrameError::TokenExhausted)?;
        self.current = Some((
            id,
            Phase::Waiting {
                minimum_deadline_ns,
            },
        ));
        Ok(id)
    }
    pub fn waiting_minimum(&self, id: usize) -> Option<Option<u64>> {
        match self.current {
            Some((
                current,
                Phase::Waiting {
                    minimum_deadline_ns,
                },
            )) if current == id => Some(minimum_deadline_ns),
            _ => None,
        }
    }
    pub fn deliver(&mut self, id: usize, timing: Result<FrameTiming, FrameError>) {
        match self.current {
            Some((current, Phase::Waiting { .. })) if current == id => {
                self.current = Some((id, Phase::Ready(timing)))
            }
            Some((current, Phase::Cancelled)) if current == id => self.current = None,
            _ => {}
        }
    }
    pub fn cancel(&mut self, id: usize) {
        match self.current {
            Some((current, Phase::Waiting { .. })) if current == id => {
                self.current = Some((id, Phase::Cancelled))
            }
            Some((current, Phase::Ready(_))) if current == id => self.current = None,
            _ => {}
        }
    }
    pub fn take(&mut self, id: usize) -> Result<Option<FrameTiming>, FrameError> {
        match self.current {
            Some((current, Phase::Waiting { .. })) if current == id => Ok(None),
            Some((current, Phase::Ready(value))) if current == id => {
                self.current = None;
                value.map(Some)
            }
            _ => Err(FrameError::Stale),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_is_single_and_generation_scoped() {
        let mut slot = FrameSlot::new();
        let first = slot.reserve().unwrap();
        assert_eq!(slot.take(first), Ok(None));
        assert_eq!(slot.reserve(), Err(FrameError::Busy));
        slot.deliver(first, FrameTiming::legacy(9_000_000_000));
        slot.deliver(first, FrameTiming::legacy(1));
        assert_eq!(
            slot.take(first),
            Ok(Some(FrameTiming {
                frame_time_ns: 9_000_000_000,
                preferred: None
            }))
        );
        let second = slot.reserve().unwrap();
        slot.deliver(first, FrameTiming::legacy(10));
        assert_eq!(slot.take(second), Ok(None));
        slot.deliver(second, FrameTiming::legacy(-1));
        assert_eq!(slot.take(second), Err(FrameError::InvalidTimestamp));
        assert_eq!(slot.take(second), Err(FrameError::Stale));
    }
    #[test]
    fn budget_chooses_earliest_meeting_deadline_and_platform_tie() {
        let candidates = [
            timeline_values(1, 25, 13),
            timeline_values(2, 32, 20),
            timeline_values(3, 32, 21),
            timeline_values(4, 45, 38),
        ];
        assert_eq!(
            choose_timeline(20, 2, candidates)
                .unwrap()
                .unwrap()
                .vsync_id,
            3
        );
        assert_eq!(
            choose_timeline(20, 0, candidates)
                .unwrap()
                .unwrap()
                .vsync_id,
            2
        );
        assert_eq!(
            choose_timeline(22, 0, candidates)
                .unwrap()
                .unwrap()
                .vsync_id,
            4
        );
        assert_eq!(choose_timeline(u64::MAX, 0, candidates), Ok(None));
        assert_eq!(
            choose_timeline(0, 0, [timeline_values(1, 4, 5)]),
            Err(FrameError::InvalidTimeline)
        );
        let mut slot = FrameSlot::new();
        let id = slot.reserve_with_minimum(Some(20)).unwrap();
        assert_eq!(slot.waiting_minimum(id), Some(Some(20)));
        slot.cancel(id);
        assert_eq!(slot.waiting_minimum(id), None);
        slot.deliver(id, FrameTiming::legacy(42));
        let id = slot.reserve().unwrap();
        assert_eq!(slot.waiting_minimum(id), Some(None));
    }
    #[test]
    fn cancelled_ticket_waits_for_native_delivery_before_reuse() {
        let mut slot = FrameSlot::new();
        let id = slot.reserve().unwrap();
        slot.cancel(id);
        assert_eq!(slot.reserve(), Err(FrameError::Busy));
        assert_eq!(slot.take(id), Err(FrameError::Stale));
        slot.deliver(id, FrameTiming::legacy(42));
        let next = slot.reserve().unwrap();
        assert_ne!(next, id);
        slot.cancel(id);
        slot.deliver(next, FrameTiming::legacy(43));
        assert_eq!(
            slot.take(next),
            Ok(Some(FrameTiming {
                frame_time_ns: 43,
                preferred: None
            }))
        );
    }
}

#[cfg(test)]
#[test]
fn preferred_timeline_preserves_values_and_rejects_invalid_deadline() {
    let timing = FrameTiming::timeline(8, 2, 40, 30).unwrap();
    assert_eq!(
        timing.preferred.unwrap(),
        PreferredFrameTimeline {
            vsync_id: 2,
            expected_presentation_ns: 40,
            deadline_ns: 30
        }
    );
    assert_eq!(
        FrameTiming::timeline(8, 2, 20, 30),
        Err(FrameError::InvalidTimeline)
    );
    assert_eq!(
        FrameTiming::timeline(8, -1, 40, 30),
        Err(FrameError::InvalidTimeline)
    );
}
