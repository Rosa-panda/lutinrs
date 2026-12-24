//! Own-call Telecom mute observations, not a mic or device mute API.
use super::super::{Env, VmGlobalInstance};
use super::{VoipControlError, voip_control::verify_receiver};
use crate::telecom_state::{AppCallSession, CallPhase};
use core::{ffi::c_void, ptr::NonNull};

/// The last public CallEventCallback notification for this exact call.
/// This is not proof about the microphone or transmitted audio samples.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum VoipMuteObservation {
    #[default]
    Unknown,
    Unmuted,
    Muted,
}

/// Owns the exact callback reference passed during Telecom admission.
/// The application serializes event handling and call teardown.
pub struct AppVoipMuteObserver<'owner, 'vm> {
    events: VmGlobalInstance<'owner, 'vm>,
    session: u64,
    state: VoipMuteObservation,
}

impl<'owner, 'vm> AppVoipMuteObserver<'owner, 'vm> {
    pub(super) fn new(session: &AppCallSession, events: VmGlobalInstance<'owner, 'vm>) -> Self {
        Self {
            events,
            session: session.identity(),
            state: VoipMuteObservation::Unknown,
        }
    }

    pub(super) fn check_session(&self, session: &AppCallSession) -> Result<(), VoipControlError> {
        if self.session != session.identity()
            || matches!(
                session.phase(),
                CallPhase::AwaitingPlatform | CallPhase::Uncertain | CallPhase::Disconnected
            )
        {
            return Err(VoipControlError::WrongTransaction);
        }
        Ok(())
    }

    /// Obtain the current observation without making a JNI or hardware call.
    /// A different, disconnected or uncertain session cannot read old state.
    pub fn state(&self, session: &AppCallSession) -> Result<VoipMuteObservation, VoipControlError> {
        self.check_session(session)?;
        Ok(self.state)
    }

    /// Record a Java boolean from the own call's onMuteStateChanged callback.
    /// Returns true only when the observation changed; repeats are coalesced.
    ///
    /// # Safety
    /// receiver is a live JNI reference from this Env and must be the actual
    /// callback's receiver. The adapter forwards events in delivery order,
    /// serializes against call teardown, and does not fabricate observations.
    pub unsafe fn observe(
        &mut self,
        env: &Env<'_>,
        session: &AppCallSession,
        receiver: NonNull<c_void>,
        jboolean: u8,
    ) -> Result<bool, VoipControlError> {
        self.check_session(session)?;
        let new = match jboolean {
            0 => VoipMuteObservation::Unmuted,
            1 => VoipMuteObservation::Muted,
            _ => return Err(VoipControlError::InvalidMuteValue),
        };
        unsafe { verify_receiver(env, &self.events, receiver)? };
        let changed = self.state != new;
        self.state = new;
        Ok(changed)
    }
}
