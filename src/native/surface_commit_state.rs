//! Platform-independent one-shot transaction completion state.
use core::sync::atomic::{AtomicU8, Ordering};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceCommitStatus {
    Pending,
    Completed,
    Cancelled,
}
pub(super) struct State(AtomicU8);
impl State {
    pub(super) fn new() -> Self {
        Self(AtomicU8::new(0))
    }
    pub(super) fn status(&self) -> SurfaceCommitStatus {
        match self.0.load(Ordering::Acquire) {
            1 => SurfaceCommitStatus::Completed,
            2 => SurfaceCommitStatus::Cancelled,
            _ => SurfaceCommitStatus::Pending,
        }
    }
    pub(super) fn transition(&self, to: u8) {
        let _ = self
            .0
            .compare_exchange(0, to, Ordering::AcqRel, Ordering::Acquire);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceReleaseStatus {
    Pending,
    Signaled,
    FenceError(i32),
    Unrecognized(i32),
}
impl SurfaceReleaseStatus {
    pub(super) fn from_native(value: i32) -> Self {
        match value {
            0 => Self::Pending,
            1 => Self::Signaled,
            n if n < 0 => Self::FenceError(n),
            n => Self::Unrecognized(n),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_sync_success_is_signaled() {
        assert_eq!(
            SurfaceReleaseStatus::from_native(0),
            SurfaceReleaseStatus::Pending
        );
        assert_eq!(
            SurfaceReleaseStatus::from_native(1),
            SurfaceReleaseStatus::Signaled
        );
        assert_eq!(
            SurfaceReleaseStatus::from_native(-5),
            SurfaceReleaseStatus::FenceError(-5)
        );
        assert_eq!(
            SurfaceReleaseStatus::from_native(2),
            SurfaceReleaseStatus::Unrecognized(2)
        );
    }
    #[test]
    fn completion_is_terminal() {
        let state = State::new();
        assert_eq!(state.status(), SurfaceCommitStatus::Pending);
        state.transition(1);
        state.transition(2);
        assert_eq!(state.status(), SurfaceCommitStatus::Completed);
    }
    #[test]
    fn late_callback_cannot_revive_cancelled_ticket() {
        let state = State::new();
        state.transition(2);
        state.transition(1);
        assert_eq!(state.status(), SurfaceCommitStatus::Cancelled);
    }
    #[test]
    fn concurrent_completion_and_cancel_choose_one_terminal_result() {
        for _ in 0..64 {
            let state = State::new();
            std::thread::scope(|scope| {
                scope.spawn(|| state.transition(1));
                scope.spawn(|| state.transition(2));
            });
            let status = state.status();
            assert_ne!(status, SurfaceCommitStatus::Pending);
            state.transition(1);
            state.transition(2);
            assert_eq!(state.status(), status);
        }
    }
}
