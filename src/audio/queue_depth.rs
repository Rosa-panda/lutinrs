//! Bracket AAudio output's concurrent counters without fabricating latency.

/// One reader position bracketed by two producer-counter samples.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlaybackQueueSample {
    pub frames_read: u64,
    pub frames_written_before: u64,
    pub frames_written_after: u64,
}

/// Native pending-frame interval at the observed reader sample.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PendingFrameBounds {
    pub minimum: u64,
    pub maximum: u64,
}

impl PlaybackQueueSample {
    #[cfg(any(target_os = "android", test))]
    pub(super) fn checked(before: i64, read: i64, after: i64) -> Option<Self> {
        let (before, read, after) = (
            u64::try_from(before).ok()?,
            u64::try_from(read).ok()?,
            u64::try_from(after).ok()?,
        );
        (before <= after).then_some(Self {
            frames_read: read,
            frames_written_before: before,
            frames_written_after: after,
        })
    }

    /// Pending frames at the reader sample. None means monotone samples
    /// cannot prove a nonnegative backlog, which can happen around underruns.
    /// This does not include the Rust PCM ring or measure acoustic latency.
    pub fn pending_bounds(self) -> Option<PendingFrameBounds> {
        let minimum = self.frames_written_before.checked_sub(self.frames_read)?;
        let maximum = self.frames_written_after.checked_sub(self.frames_read)?;
        (minimum <= maximum).then_some(PendingFrameBounds { minimum, maximum })
    }
}

#[cfg(test)]
#[test]
fn bounds_do_not_turn_concurrent_or_invalid_counters_into_zero_latency() {
    let sample = PlaybackQueueSample::checked(400, 375, 464).unwrap();
    assert_eq!(
        sample.pending_bounds(),
        Some(PendingFrameBounds {
            minimum: 25,
            maximum: 89
        })
    );
    assert_eq!(
        PlaybackQueueSample::checked(400, 400, 400)
            .unwrap()
            .pending_bounds(),
        Some(PendingFrameBounds {
            minimum: 0,
            maximum: 0
        })
    );
    assert_eq!(
        PlaybackQueueSample::checked(400, 401, 464)
            .unwrap()
            .pending_bounds(),
        None
    );
    assert_eq!(
        PlaybackQueueSample::checked(400, 465, 464)
            .unwrap()
            .pending_bounds(),
        None
    );
    assert!(PlaybackQueueSample::checked(401, 375, 400).is_none());
    assert!(PlaybackQueueSample::checked(-1, 1, 50).is_none());
}
