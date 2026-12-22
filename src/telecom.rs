//! Rust-owned transaction state for an application's own VoIP sessions.
//! This module does not initiate calls, access carrier calls, or perform
//! Android actions. An explicit application adapter supplies OS results and
//! user decisions. Each session admits at most one unresolved transition.
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallDirection {
    Incoming,
    Outgoing,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallPhase {
    AwaitingPlatform,
    Ringing,
    Dialing,
    Active,
    Inactive,
    Disconnected,
    Uncertain,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallTransition {
    Activate,
    Answer,
    Hold,
    Disconnect,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallOrigin {
    App,
    Platform,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransactionError {
    Exhausted,
    NotReady,
    Busy,
    InvalidTransition,
    StaleTransaction,
}
impl core::fmt::Display for TransactionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for TransactionError {}

/// Opaque, nonreusable identity. Never derive from a phone number, call ID
/// or Java object. Copying a token cannot make it valid for a second session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransactionId {
    session: u64,
    sequence: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PendingTransition {
    id: TransactionId,
    origin: CallOrigin,
    operation: CallTransition,
    target: CallPhase,
}
impl PendingTransition {
    pub fn id(self) -> TransactionId {
        self.id
    }
    pub fn origin(self) -> CallOrigin {
        self.origin
    }
    pub fn operation(self) -> CallTransition {
        self.operation
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Completion {
    Applied(CallPhase),
    Rejected(CallPhase),
    Uncertain,
}
/// One application-owned logical call, with no platform handles or media.
/// The adapter serializes callbacks on its own executor, uses exact retained
/// callback identities, and acknowledges only after its media/control
/// operation has actually succeeded.
pub struct AppCallSession {
    session: u64,
    next_sequence: u64,
    direction: CallDirection,
    phase: CallPhase,
    pending: Option<PendingTransition>,
}
impl AppCallSession {
    pub fn new(direction: CallDirection) -> Result<Self, TransactionError> {
        let session = NEXT_SESSION
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| TransactionError::Exhausted)?;
        Ok(Self {
            session,
            next_sequence: 1,
            direction,
            phase: CallPhase::AwaitingPlatform,
            pending: None,
        })
    }
    pub fn phase(&self) -> CallPhase {
        self.phase
    }
    pub fn pending(&self) -> Option<PendingTransition> {
        self.pending
    }
    /// Apply the result of creating this app's own call control object,
    /// never a global telephony status or a carrier call.
    pub fn platform_ready(&mut self, accepted: bool) -> Result<CallPhase, TransactionError> {
        if self.phase != CallPhase::AwaitingPlatform {
            return Err(TransactionError::NotReady);
        }
        self.phase = if !accepted {
            CallPhase::Disconnected
        } else {
            match self.direction {
                CallDirection::Incoming => CallPhase::Ringing,
                CallDirection::Outgoing => CallPhase::Dialing,
            }
        };
        Ok(self.phase)
    }
    /// Reserve a transition. This does not execute it or acknowledge it to
    /// Android. Busy/invalid requests must be handled by the call adapter.
    pub fn begin(
        &mut self,
        origin: CallOrigin,
        operation: CallTransition,
    ) -> Result<PendingTransition, TransactionError> {
        if self.pending.is_some() {
            return Err(TransactionError::Busy);
        }
        use CallPhase::*;
        use CallTransition::*;
        let target = match (self.phase, operation) {
            (Dialing | Inactive, Activate) | (Ringing, Answer) => Active,
            (Active, Hold) => Inactive,
            (Ringing | Dialing | Active | Inactive, Disconnect) => Disconnected,
            (AwaitingPlatform | Uncertain | Disconnected, _) => {
                return Err(TransactionError::NotReady)
            }
            _ => return Err(TransactionError::InvalidTransition),
        };
        let sequence = self.next_sequence;
        self.next_sequence = sequence.checked_add(1).ok_or(TransactionError::Exhausted)?;
        let pending = PendingTransition {
            id: TransactionId {
                session: self.session,
                sequence,
            },
            origin,
            operation,
            target,
        };
        self.pending = Some(pending);
        Ok(pending)
    }
    /// Consume one exact result. A rejected operation keeps its prior phase.
    /// A late/duplicate response is never allowed to change state.
    pub fn complete(
        &mut self,
        id: TransactionId,
        accepted: bool,
    ) -> Result<Completion, TransactionError> {
        let pending = self.take(id)?;
        if accepted {
            self.phase = pending.target;
            Ok(Completion::Applied(self.phase))
        } else {
            Ok(Completion::Rejected(self.phase))
        }
    }
    /// The operation may have succeeded after its deadline; neither success
    /// nor rejection can be manufactured. Freeze transitions until the
    /// app independently reconciles or closes the session.
    pub fn expire(&mut self, id: TransactionId) -> Result<Completion, TransactionError> {
        self.take(id)?;
        self.phase = CallPhase::Uncertain;
        Ok(Completion::Uncertain)
    }
    /// The owning adapter has confirmed terminal teardown. Pending identities
    /// are invalidated, including a callback racing this event.
    pub fn platform_closed(&mut self) {
        self.pending = None;
        self.phase = CallPhase::Disconnected;
    }
    fn take(&mut self, id: TransactionId) -> Result<PendingTransition, TransactionError> {
        if self.pending.map(|p| p.id) != Some(id) {
            return Err(TransactionError::StaleTransaction);
        }
        self.pending
            .take()
            .ok_or(TransactionError::StaleTransaction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CallDirection::*;
    use CallOrigin::*;
    use CallPhase::*;
    use CallTransition::*;

    #[test]
    fn incoming_does_not_activate_before_acceptance() {
        let mut s = AppCallSession::new(Incoming).unwrap();
        assert_eq!(s.begin(App, Answer), Err(TransactionError::NotReady));
        assert_eq!(s.platform_ready(true), Ok(Ringing));
        let t = s.begin(Platform, Answer).unwrap();
        assert_eq!(s.phase(), Ringing);
        assert_eq!(s.begin(App, Disconnect), Err(TransactionError::Busy));
        assert_eq!(s.complete(t.id(), false), Ok(Completion::Rejected(Ringing)));
        let second = s.begin(App, Answer).unwrap();
        assert_eq!(
            s.complete(t.id(), true),
            Err(TransactionError::StaleTransaction)
        );
        assert_eq!(
            s.complete(second.id(), true),
            Ok(Completion::Applied(Active))
        );
        assert_eq!(
            s.complete(second.id(), true),
            Err(TransactionError::StaleTransaction)
        );
    }
    #[test]
    fn outgoing_hold_resume_disconnect_and_cross_session() {
        let mut a = AppCallSession::new(Outgoing).unwrap();
        let mut b = AppCallSession::new(Outgoing).unwrap();
        a.platform_ready(true).unwrap();
        b.platform_ready(true).unwrap();
        let at = a.begin(App, Activate).unwrap();
        let bt = b.begin(App, Activate).unwrap();
        assert_ne!(at.id(), bt.id());
        assert_eq!(
            b.complete(at.id(), true),
            Err(TransactionError::StaleTransaction)
        );
        a.complete(at.id(), true).unwrap();
        let hold = a.begin(Platform, Hold).unwrap();
        assert_eq!(
            a.complete(hold.id(), true),
            Ok(Completion::Applied(Inactive))
        );
        let resume = a.begin(App, Activate).unwrap();
        assert_eq!(
            a.complete(resume.id(), true),
            Ok(Completion::Applied(Active))
        );
        let end = a.begin(App, Disconnect).unwrap();
        a.platform_closed();
        assert_eq!(
            a.complete(end.id(), true),
            Err(TransactionError::StaleTransaction)
        );
        assert_eq!(a.phase(), Disconnected);
    }
    #[test]
    fn timeout_blocks_further_decisions_until_terminal() {
        let mut s = AppCallSession::new(Outgoing).unwrap();
        s.platform_ready(true).unwrap();
        let t = s.begin(App, Activate).unwrap();
        assert_eq!(s.expire(t.id()), Ok(Completion::Uncertain));
        assert_eq!(
            s.complete(t.id(), true),
            Err(TransactionError::StaleTransaction)
        );
        assert_eq!(s.begin(App, Disconnect), Err(TransactionError::NotReady));
        s.platform_closed();
        assert_eq!(s.phase(), Disconnected);
        assert_eq!(s.platform_ready(true), Err(TransactionError::NotReady));
    }
    #[test]
    fn failed_setup_is_terminal() {
        let mut s = AppCallSession::new(Incoming).unwrap();
        assert_eq!(s.platform_ready(false), Ok(Disconnected));
        assert_eq!(s.begin(Platform, Answer), Err(TransactionError::NotReady));
    }
}

/// Exact Android API 34+ call-control and event callback class contracts.
/// These are only declarations for build-time DEX / runtime JNI binding;
/// they never register an account or a callback with Telecom.
/// The adapter must implement every method and own all callback lifetimes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoipCallbackClass {
    Control,
    Event,
    Outcome,
}
const CONTROL_METHODS: &[crate::Method<'static>] = &[
    crate::Method {
        name: "onSetActive",
        params: &["Ljava/util/function/Consumer;"],
        ret: "V",
    },
    crate::Method {
        name: "onSetInactive",
        params: &["Ljava/util/function/Consumer;"],
        ret: "V",
    },
    crate::Method {
        name: "onAnswer",
        params: &["I", "Ljava/util/function/Consumer;"],
        ret: "V",
    },
    crate::Method {
        name: "onDisconnect",
        params: &[
            "Landroid/telecom/DisconnectCause;",
            "Ljava/util/function/Consumer;",
        ],
        ret: "V",
    },
    crate::Method {
        name: "onCallStreamingStarted",
        params: &["Ljava/util/function/Consumer;"],
        ret: "V",
    },
];
const EVENT_METHODS: &[crate::Method<'static>] = &[
    crate::Method {
        name: "onCallEndpointChanged",
        params: &["Landroid/telecom/CallEndpoint;"],
        ret: "V",
    },
    crate::Method {
        name: "onAvailableCallEndpointsChanged",
        params: &["Ljava/util/List;"],
        ret: "V",
    },
    crate::Method {
        name: "onMuteStateChanged",
        params: &["Z"],
        ret: "V",
    },
    crate::Method {
        name: "onVideoStateChanged",
        params: &["I"],
        ret: "V",
    },
    crate::Method {
        name: "onCallStreamingFailed",
        params: &["I"],
        ret: "V",
    },
    crate::Method {
        name: "onEvent",
        params: &["Ljava/lang/String;", "Landroid/os/Bundle;"],
        ret: "V",
    },
];
// OutcomeReceiver is generic; the actual interface methods are erased.
const OUTCOME_METHODS: &[crate::Method<'static>] = &[
    crate::Method {
        name: "onResult",
        params: &["Ljava/lang/Object;"],
        ret: "V",
    },
    crate::Method {
        name: "onError",
        params: &["Ljava/lang/Throwable;"],
        ret: "V",
    },
];
impl VoipCallbackClass {
    /// Use separate app-bundled class identities. Do not share one instance
    /// across independent sessions/transactions, or register these with any
    /// non-owned Telecom handle. Streaming is not implemented by the library.
    pub const fn spec(self, class: &str) -> crate::InterfaceSpec<'_> {
        let (interface, methods) = match self {
            Self::Control => ("Landroid/telecom/CallControlCallback;", CONTROL_METHODS),
            Self::Event => ("Landroid/telecom/CallEventCallback;", EVENT_METHODS),
            Self::Outcome => ("Landroid/os/OutcomeReceiver;", OUTCOME_METHODS),
        };
        crate::InterfaceSpec::new(class, interface, methods)
    }
}
#[cfg(test)]
mod callback_tests {
    use super::*;
    #[test]
    fn exact_erased_api35_signatures_and_dex() {
        let control = VoipCallbackClass::Control.spec("Ldev/lutinrs/VoipControl;");
        let event = VoipCallbackClass::Event.spec("Ldev/lutinrs/VoipEvent;");
        let result = VoipCallbackClass::Outcome.spec("Ldev/lutinrs/VoipOutcome;");
        assert_eq!(control.methods().len(), 5);
        assert_eq!(event.methods().len(), 6);
        assert_eq!(result.methods().len(), 2);
        assert_eq!(
            control.methods()[2].jni_signature().unwrap(),
            "(ILjava/util/function/Consumer;)V"
        );
        assert_eq!(
            control.methods()[3].jni_signature().unwrap(),
            "(Landroid/telecom/DisconnectCause;Ljava/util/function/Consumer;)V"
        );
        assert_eq!(event.methods()[2].jni_signature().unwrap(), "(Z)V");
        assert_eq!(
            result.methods()[0].jni_signature().unwrap(),
            "(Ljava/lang/Object;)V"
        );
        assert_eq!(
            result.methods()[1].jni_signature().unwrap(),
            "(Ljava/lang/Throwable;)V"
        );
        for spec in [control, event, result] {
            assert!(spec.emit_dex().unwrap().starts_with(b"dex\n"));
        }
    }
}
