#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FdInterest {
    Read,
    Write,
    ReadWrite,
}
impl FdInterest {
    #[cfg(target_os = "android")]
    pub(crate) fn raw(self) -> i32 {
        match self {
            Self::Read => 1,
            Self::Write => 2,
            Self::ReadWrite => 3,
        }
    }
}
/// Opaque non-reused identity within a dedicated native loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FdToken {
    pub(crate) owner: usize,
    pub(crate) ident: i32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadyFlags(pub(crate) i32);
impl ReadyFlags {
    pub fn readable(self) -> bool {
        self.0 & 1 != 0
    }
    pub fn writable(self) -> bool {
        self.0 & 2 != 0
    }
    pub fn error(self) -> bool {
        self.0 & 4 != 0
    }
    pub fn hangup(self) -> bool {
        self.0 & 8 != 0
    }
    pub fn invalid(self) -> bool {
        self.0 & 16 != 0
    }
    pub fn raw(self) -> i32 {
        self.0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollEvent {
    Ready { token: FdToken, events: ReadyFlags },
    InputQueue { token: FdToken },
    SensorQueue { token: FdToken },
    Woken,
    Timeout,
    NativeCallback,
    Stale,
}
/// A wake may coexist with a ready descriptor or a timeout. Do not
/// infer shutdown from a particular native poll return value alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PollOutcome {
    pub event: PollEvent,
    pub wake_observed: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoopError {
    ExistingThreadLooper,
    NullLooper,
    TokenExhausted,
    TimeoutOverflow,
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for LoopError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::ExistingThreadLooper => f.write_str("This thread already has an ALooper; use the existing one or prepare a looper on a new thread"),
            Self::NullLooper => f.write_str("ALooper_prepare returned null; retry on a new thread"),
            Self::TokenExhausted => f.write_str("This looper used up its fd tokens; remove unused registrations or create a new looper"),
            Self::TimeoutOverflow => f.write_str("Pass a poll timeout of at most i32::MAX milliseconds (about 24 days)"),
            Self::Native { operation, code } => write!(f, "{operation} failed with code {code}; check that the fd is still open and registered on this looper"),
        }
    }
}
impl std::error::Error for LoopError {}

// A native error can coincide with a wake. Acknowledge the generation
// only when the caller actually receives a PollOutcome.
#[cfg(any(target_os = "android", test))]
pub(super) fn complete_poll(
    observed: &mut usize,
    before: usize,
    after: usize,
    event: Result<PollEvent, LoopError>,
) -> Result<PollOutcome, LoopError> {
    let event = event?;
    let wake_observed = after != *observed || before != *observed;
    *observed = after;
    Ok(PollOutcome { event, wake_observed })
}

#[cfg(any(target_os = "android", test))]
pub(super) fn poll_millis_for_wake(observed: usize, before: usize, timeout: i32) -> i32 {
    if before != observed { 0 } else { timeout }
}

#[cfg(any(target_os = "android", test))]
pub(super) fn native_poll_timeout(timeout: core::time::Duration) -> Result<i32, LoopError> {
    i32::try_from(timeout.as_nanos().div_ceil(1_000_000))
        .map_err(|_| LoopError::TimeoutOverflow)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_zero_is_nonblocking_and_rounded_overflow_is_rejected() {
        use core::time::Duration;
        let max = Duration::from_millis(i32::MAX as u64);
        for (input, expected) in [
            (Duration::ZERO, 0),
            (Duration::from_nanos(1), 1),
            (Duration::from_nanos(999_999), 1),
            (Duration::from_millis(1), 1),
            (Duration::from_millis(1) + Duration::from_nanos(1), 2),
            (max, i32::MAX),
        ] {
            assert_eq!(native_poll_timeout(input), Ok(expected));
        }
        assert_eq!(
            native_poll_timeout(max + Duration::from_nanos(1)),
            Err(LoopError::TimeoutOverflow)
        );
        assert_eq!(native_poll_timeout(Duration::MAX), Err(LoopError::TimeoutOverflow));
    }

    #[test]
    fn readiness_keeps_multiple_native_flags() {
        let flags = ReadyFlags(1 | 4 | 8);
        assert!(flags.readable() && flags.error() && flags.hangup());
        assert!(!flags.writable() && !flags.invalid());
        assert_eq!(flags.raw(), 13);
    }
}

#[cfg(test)]
#[test]
fn failed_native_poll_does_not_acknowledge_an_undelivered_wake() {
    let err = LoopError::Native { operation: "ALooper_pollOnce", code: -4 };
    for (before,after) in [(7,8),(8,8),(8,9)] {
        let mut observed=7;
        assert_eq!(complete_poll(&mut observed,before,after,Err(err)),Err(err));
        assert_eq!(observed,7);
        assert_eq!(poll_millis_for_wake(observed,after,123),0);
        assert_eq!(complete_poll(&mut observed,after,after,Ok(PollEvent::Timeout)),
            Ok(PollOutcome { event: PollEvent::Timeout, wake_observed: true }));
        assert_eq!(observed,after);
        assert_eq!(poll_millis_for_wake(observed,after,123),123);
        assert_eq!(complete_poll(&mut observed,after,after,Ok(PollEvent::Timeout)),
            Ok(PollOutcome { event: PollEvent::Timeout, wake_observed: false }));
    }
    let mut observed=7;
    assert_eq!(complete_poll(&mut observed,7,7,Err(err)),Err(err));
    assert_eq!(poll_millis_for_wake(observed,7,123),123);
    assert_eq!(complete_poll(&mut observed,7,8,Ok(PollEvent::Woken)),
        Ok(PollOutcome { event: PollEvent::Woken, wake_observed: true }));
    assert_eq!(observed,8);
}
