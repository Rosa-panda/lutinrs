//! State for one application-owned private-service bind attempt.
//! This module never starts or binds a service by itself.
use core::sync::atomic::{AtomicU64, Ordering};

static NEXT_BINDING: AtomicU64 = AtomicU64::new(1);

/// Routes framework callbacks only to the attempt that registered for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrivateServiceBindingId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivateServiceEvent {
    Connected,
    Disconnected,
    BindingDied,
    NullBinding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivateServiceSubmission {
    Accepted,
    ReturnedFalse,
    /// JNI exception or another loss of the platform submission result.
    Indeterminate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivateServiceBindingState {
    Submitting,
    Waiting,
    Connected,
    Disconnected,
    RejectedNeedsUnbind,
    UnknownNeedsUnbind,
    DiedNeedsUnbind,
    NullNeedsUnbind,
    Unbinding,
    Closed,
    ReleaseUncertain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PrivateServiceStateError {
    IdentifierExhausted,
    AlreadySubmitted,
    WrongUnbindAttempt,
}

impl core::fmt::Display for PrivateServiceStateError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::IdentifierExhausted => f.write_str("The process used up its service binding IDs; restart the process"),
            Self::AlreadySubmitted => f.write_str("This binding was already submitted; wait for its connection callback"),
            Self::WrongUnbindAttempt => f.write_str("This unbind ticket belongs to another binding or a finished unbind; use the ticket from this binding's unbind"),
        }
    }
}
impl std::error::Error for PrivateServiceStateError {}

/// An explicit one-time obligation. Reporting it does not itself call Android.
#[must_use = "the caller must report the result of the matching unbind"]
#[derive(Debug)]
pub struct PrivateServiceUnbindTicket(PrivateServiceBindingId);

/// One attempt. Keep the same Context and ServiceConnection handles in the
/// Android adapter; this state machine only tracks their Rust-side lifetime.
pub struct PrivateServiceBinding {
    id: PrivateServiceBindingId,
    state: PrivateServiceBindingState,
    submitted: bool,
    early: Option<PrivateServiceEvent>,
}

impl PrivateServiceBinding {
    pub fn begin() -> Result<Self, PrivateServiceStateError> {
        let id = NEXT_BINDING
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| PrivateServiceStateError::IdentifierExhausted)?;
        Ok(Self {
            id: PrivateServiceBindingId(id),
            state: PrivateServiceBindingState::Submitting,
            submitted: false,
            early: None,
        })
    }

    pub fn id(&self) -> PrivateServiceBindingId {
        self.id
    }

    pub fn state(&self) -> PrivateServiceBindingState {
        self.state
    }

    /// Accept only a callback belonging to this attempt. Before the call
    /// reports success the state does not claim a live binding. Once a
    /// terminal callback is seen, later callbacks cannot revive it.
    pub fn observe(&mut self, id: PrivateServiceBindingId, event: PrivateServiceEvent) -> bool {
        use PrivateServiceBindingState::*;
        if self.id != id {
            return false;
        }
        match self.state {
            Submitting => {
                if self.early.is_some_and(is_terminal) {
                    return false;
                }
                self.early = Some(event);
            }
            Waiting | Connected | Disconnected => self.state = from_event(event),
            _ => return false,
        }
        true
    }

    /// Complete one platform submission. Android's false return still
    /// has a cleanup obligation; a JNI exception is not proof it never
    /// installed a dispatcher and must not be treated as a live binding.
    pub fn submitted(
        &mut self,
        result: PrivateServiceSubmission,
    ) -> Result<(), PrivateServiceStateError> {
        use PrivateServiceBindingState::*;
        if self.submitted || self.state != Submitting {
            return Err(PrivateServiceStateError::AlreadySubmitted);
        }
        self.submitted = true;
        let early = self.early.take();
        self.state = match result {
            PrivateServiceSubmission::Accepted => early.map_or(Waiting, from_event),
            PrivateServiceSubmission::ReturnedFalse => RejectedNeedsUnbind,
            PrivateServiceSubmission::Indeterminate => UnknownNeedsUnbind,
        };
        Ok(())
    }

    /// Take the unique cleanup obligation once. The adapter must call
    /// unbind with the same Context and ServiceConnection. For a prior
    /// JNI exception, handle the exception before attempting cleanup.
    pub fn begin_unbind(&mut self) -> Option<PrivateServiceUnbindTicket> {
        use PrivateServiceBindingState::*;
        if !self.submitted || matches!(self.state, Unbinding | Closed | ReleaseUncertain) {
            return None;
        }
        self.state = Unbinding;
        Some(PrivateServiceUnbindTicket(self.id))
    }

    /// Report a confirmed unbind, or retire the attempt as uncertain.
    /// Never retry from this state machine or revive a retired generation.
    pub fn finish_unbind(
        &mut self,
        ticket: &PrivateServiceUnbindTicket,
        confirmed: bool,
    ) -> Result<(), PrivateServiceStateError> {
        use PrivateServiceBindingState::*;
        if ticket.0 != self.id || self.state != Unbinding {
            return Err(PrivateServiceStateError::WrongUnbindAttempt);
        }
        self.state = if confirmed { Closed } else { ReleaseUncertain };
        Ok(())
    }
}

fn is_terminal(event: PrivateServiceEvent) -> bool {
    matches!(
        event,
        PrivateServiceEvent::BindingDied | PrivateServiceEvent::NullBinding
    )
}

fn from_event(event: PrivateServiceEvent) -> PrivateServiceBindingState {
    match event {
        PrivateServiceEvent::Connected => PrivateServiceBindingState::Connected,
        PrivateServiceEvent::Disconnected => PrivateServiceBindingState::Disconnected,
        PrivateServiceEvent::BindingDied => PrivateServiceBindingState::DiedNeedsUnbind,
        PrivateServiceEvent::NullBinding => PrivateServiceBindingState::NullNeedsUnbind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_connection_does_not_override_false_return_and_unbind_is_once() {
        let mut attempt = PrivateServiceBinding::begin().unwrap();
        let id = attempt.id();
        assert!(attempt.observe(id, PrivateServiceEvent::Connected));
        assert_eq!(attempt.state(), PrivateServiceBindingState::Submitting);
        assert!(attempt.begin_unbind().is_none());
        attempt
            .submitted(PrivateServiceSubmission::ReturnedFalse)
            .unwrap();
        assert_eq!(
            attempt.state(),
            PrivateServiceBindingState::RejectedNeedsUnbind
        );
        assert!(!attempt.observe(id, PrivateServiceEvent::Connected));
        let ticket = attempt.begin_unbind().unwrap();
        assert!(attempt.begin_unbind().is_none());
        let mut other = PrivateServiceBinding::begin().unwrap();
        other.submitted(PrivateServiceSubmission::Accepted).unwrap();
        let other_ticket = other.begin_unbind().unwrap();
        assert_eq!(
            attempt.finish_unbind(&other_ticket, true),
            Err(PrivateServiceStateError::WrongUnbindAttempt)
        );
        other.finish_unbind(&other_ticket, true).unwrap();
        attempt.finish_unbind(&ticket, true).unwrap();
        assert_eq!(attempt.state(), PrivateServiceBindingState::Closed);
        assert!(!attempt.observe(id, PrivateServiceEvent::Connected));
    }

    #[test]
    fn disconnect_can_reconnect_but_null_binding_or_death_cannot() {
        let mut attempt = PrivateServiceBinding::begin().unwrap();
        let other = PrivateServiceBinding::begin().unwrap();
        assert!(!attempt.observe(other.id(), PrivateServiceEvent::Connected));
        assert!(attempt.observe(attempt.id(), PrivateServiceEvent::Connected));
        attempt
            .submitted(PrivateServiceSubmission::Accepted)
            .unwrap();
        assert_eq!(attempt.state(), PrivateServiceBindingState::Connected);
        assert!(attempt.observe(attempt.id(), PrivateServiceEvent::Disconnected));
        assert!(attempt.observe(attempt.id(), PrivateServiceEvent::Connected));
        assert_eq!(attempt.state(), PrivateServiceBindingState::Connected);
        assert!(attempt.observe(attempt.id(), PrivateServiceEvent::BindingDied));
        assert_eq!(attempt.state(), PrivateServiceBindingState::DiedNeedsUnbind);
        assert!(!attempt.observe(attempt.id(), PrivateServiceEvent::Connected));
        let ticket = attempt.begin_unbind().unwrap();
        attempt.finish_unbind(&ticket, false).unwrap();
        assert_eq!(
            attempt.state(),
            PrivateServiceBindingState::ReleaseUncertain
        );
        assert!(attempt.begin_unbind().is_none());
        let mut next = PrivateServiceBinding::begin().unwrap();
        assert!(next.observe(next.id(), PrivateServiceEvent::NullBinding));
        assert!(!next.observe(next.id(), PrivateServiceEvent::Connected));
        next.submitted(PrivateServiceSubmission::Accepted).unwrap();
        assert_eq!(next.state(), PrivateServiceBindingState::NullNeedsUnbind);
    }

    #[test]
    fn unknown_submission_still_requires_one_explicit_cleanup() {
        let mut attempt = PrivateServiceBinding::begin().unwrap();
        attempt
            .submitted(PrivateServiceSubmission::Indeterminate)
            .unwrap();
        assert_eq!(
            attempt.state(),
            PrivateServiceBindingState::UnknownNeedsUnbind
        );
        assert_eq!(
            attempt.submitted(PrivateServiceSubmission::Accepted),
            Err(PrivateServiceStateError::AlreadySubmitted)
        );
        let ticket = attempt.begin_unbind().unwrap();
        attempt.finish_unbind(&ticket, false).unwrap();
        assert!(attempt.begin_unbind().is_none());
    }
}
