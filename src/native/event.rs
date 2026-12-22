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
pub enum LoopError {
    ExistingThreadLooper,
    NullLooper,
    TokenExhausted,
    TimeoutOverflow,
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for LoopError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for LoopError {}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readiness_keeps_multiple_native_flags() {
        let flags = ReadyFlags(1 | 4 | 8);
        assert!(flags.readable() && flags.error() && flags.hangup());
        assert!(!flags.writable() && !flags.invalid());
        assert_eq!(flags.raw(), 13);
    }
}
