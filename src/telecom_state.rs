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
#[non_exhaustive]
pub enum TransactionError {
    Exhausted,
    NotReady,
    Busy,
    InvalidTransition,
    StaleTransaction,
}
impl core::fmt::Display for TransactionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Exhausted => f.write_str("The process used up its call session IDs; restart the process"),
            Self::NotReady => f.write_str("The call is not waiting on Telecom; report readiness only once, after submitting the call"),
            Self::Busy => f.write_str("Another call step is still pending; wait for it to finish"),
            Self::InvalidTransition => f.write_str("The call cannot make this change from its current state; check the call phase first"),
            Self::StaleTransaction => f.write_str("This call step already finished or expired; start a new step"),
        }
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
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RouteRequestId {
    session: u64,
    sequence: u64,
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
    submitted_app: bool,
    admission_pending: bool,
    route_pending: Option<RouteRequestId>,
    route_uncertain: bool,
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
            submitted_app: false,
            admission_pending: false,
            route_pending: None,
            route_uncertain: false,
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
        self.admission_pending = false;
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
    pub(crate) fn claim_admission(&mut self) -> bool {
        if self.phase != CallPhase::AwaitingPlatform || self.admission_pending {
            return false;
        }
        self.admission_pending = true;
        true
    }

    pub(crate) fn admission_is_pending(&self) -> bool {
        self.phase == CallPhase::AwaitingPlatform && self.admission_pending
    }

    pub(crate) fn expire_admission(&mut self) -> Result<(), TransactionError> {
        if !self.admission_is_pending() {
            return Err(TransactionError::StaleTransaction);
        }
        self.admission_pending = false;
        self.phase = CallPhase::Uncertain;
        Ok(())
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
    pub(crate) fn direction(&self) -> CallDirection {
        self.direction
    }

    pub(crate) fn identity(&self) -> u64 {
        self.session
    }

    /// Reserve the one native submission for an app-origin token, across
    /// all adapters that might retain the same platform object.
    pub(crate) fn claim_app_submission(&mut self, request: PendingTransition) -> bool {
        if self.submitted_app || request.origin != CallOrigin::App || self.pending != Some(request)
        {
            return false;
        }
        self.submitted_app = true;
        true
    }

    pub(crate) fn check_route_request(&self) -> Result<(), TransactionError> {
        if self.phase != CallPhase::Active || self.route_uncertain {
            return Err(TransactionError::NotReady);
        }
        if self.route_pending.is_some() || self.pending.is_some() {
            return Err(TransactionError::Busy);
        }
        Ok(())
    }

    /// Route acceptance is independent of observed route and call phase.
    pub(crate) fn begin_route_request(&mut self) -> Result<RouteRequestId, TransactionError> {
        self.check_route_request()?;
        let sequence = self.next_sequence;
        self.next_sequence = sequence.checked_add(1).ok_or(TransactionError::Exhausted)?;
        let id = RouteRequestId {
            session: self.session,
            sequence,
        };
        self.route_pending = Some(id);
        Ok(id)
    }

    pub(crate) fn route_is_pending(&self, id: RouteRequestId) -> bool {
        matches!(self.phase, CallPhase::Active | CallPhase::Inactive)
            && self.route_pending == Some(id)
    }

    pub(crate) fn finish_route_request(
        &mut self,
        id: RouteRequestId,
        uncertain: bool,
    ) -> Result<(), TransactionError> {
        if !self.route_is_pending(id) {
            return Err(TransactionError::StaleTransaction);
        }
        self.route_pending = None;
        self.route_uncertain |= uncertain;
        Ok(())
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
            if self.phase == CallPhase::Disconnected {
                self.route_pending = None;
            }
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
        self.route_pending = None;
        Ok(Completion::Uncertain)
    }
    /// The owning adapter has confirmed terminal teardown. Pending identities
    /// are invalidated, including a callback racing this event.
    pub fn platform_closed(&mut self) {
        self.pending = None;
        self.admission_pending = false;
        self.submitted_app = false;
        self.route_pending = None;
        self.phase = CallPhase::Disconnected;
    }
    fn take(&mut self, id: TransactionId) -> Result<PendingTransition, TransactionError> {
        if self.pending.map(|p| p.id) != Some(id) {
            return Err(TransactionError::StaleTransaction);
        }
        self.submitted_app = false;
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
    fn platform_admission_is_reserved_once_and_deadline_is_uncertain() {
        let mut session = AppCallSession::new(Incoming).unwrap();
        assert!(session.claim_admission());
        assert!(!session.claim_admission());
        assert!(session.admission_is_pending());
        session.expire_admission().unwrap();
        assert_eq!(session.phase(), Uncertain);
        assert!(!session.admission_is_pending());
        assert!(!session.claim_admission());
        assert_eq!(
            session.platform_ready(true),
            Err(TransactionError::NotReady)
        );
    }

    #[test]
    fn route_submission_is_single_pending_and_does_not_change_call_phase() {
        let mut session = AppCallSession::new(Outgoing).unwrap();
        session.platform_ready(true).unwrap();
        assert_eq!(
            session.begin_route_request(),
            Err(TransactionError::NotReady)
        );
        let active = session.begin(App, Activate).unwrap();
        session.complete(active.id(), true).unwrap();
        let first = session.begin_route_request().unwrap();
        assert_eq!(session.begin_route_request(), Err(TransactionError::Busy));
        session.finish_route_request(first, false).unwrap();
        assert_eq!(session.phase(), Active);
        let second = session.begin_route_request().unwrap();
        assert_ne!(first, second);
        assert_eq!(
            session.finish_route_request(first, false),
            Err(TransactionError::StaleTransaction)
        );
        session.finish_route_request(second, true).unwrap();
        assert_eq!(
            session.begin_route_request(),
            Err(TransactionError::NotReady)
        );
        // A route timeout must not prevent an ordinary user-requested hold.
        assert!(session.begin(App, Hold).is_ok());
    }

    #[test]
    fn a_terminal_or_uncertain_call_invalidates_an_inflight_route_result() {
        for accepted in [true, false] {
            let mut session = AppCallSession::new(Outgoing).unwrap();
            session.platform_ready(true).unwrap();
            let activate = session.begin(App, Activate).unwrap();
            session.complete(activate.id(), true).unwrap();
            let route = session.begin_route_request().unwrap();
            let disconnect = session.begin(App, Disconnect).unwrap();
            if accepted {
                session.complete(disconnect.id(), true).unwrap();
            } else {
                session.expire(disconnect.id()).unwrap();
            }
            assert!(!session.route_is_pending(route));
            assert_eq!(
                session.finish_route_request(route, false),
                Err(TransactionError::StaleTransaction)
            );
        }
    }

    #[test]
    fn a_logical_app_token_is_submitted_once_even_with_multiple_adapters() {
        let mut a = AppCallSession::new(Outgoing).unwrap();
        let mut b = AppCallSession::new(Outgoing).unwrap();
        a.platform_ready(true).unwrap();
        b.platform_ready(true).unwrap();
        let request = a.begin(App, Activate).unwrap();
        let foreign = b.begin(App, Activate).unwrap();
        assert!(!a.claim_app_submission(foreign));
        assert!(a.claim_app_submission(request));
        assert!(!a.claim_app_submission(request));
        a.complete(request.id(), true).unwrap();
        let platform = a.begin(Platform, Hold).unwrap();
        assert!(!a.claim_app_submission(platform));
        a.complete(platform.id(), false).unwrap();
        let app = a.begin(App, Hold).unwrap();
        assert!(a.claim_app_submission(app));
        a.platform_closed();
        assert!(!a.claim_app_submission(app));
    }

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
