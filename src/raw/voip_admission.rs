//! Correlate an app-owned transactional Telecom admission outcome.
//! This module does not invoke addCall or register an account.
use super::super::{Env, Vm, VmGlobalInstance};
use super::{
    voip_control::{retain_object, verify_receiver},
    AppVoipControl, VoipControlError, VoipFailureDisposition, VoipFailureReport,
};
use crate::telecom_state::AppCallSession;
use core::{ffi::c_void, ptr::NonNull};

/// One-shot token for an app's own platform add-call outcome. The caller
/// owns dispatch, account/manifest configuration and timeout policy.
/// Drop releases the receiver only, not the pending logical admission.
pub struct AppVoipAdmission<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    receiver: VmGlobalInstance<'owner, 'vm>,
    session: u64,
}
impl Env<'_> {
    /// Remember one exact fresh app-owned OutcomeReceiver before a caller
    /// deliberately submits this application's own prepared VoIP session.
    /// No Android service is contacted by this method.
    ///
    /// # Safety
    /// receiver is a live strong reference in this frame and VM, dedicated
    /// to this sole app-owned admission. Caller serializes callbacks with
    /// timeout/teardown and never reuses this receiver for another call.
    pub unsafe fn prepare_app_voip_admission<'owner, 'vm>(
        &self,
        vm: &'owner Vm<'vm>,
        session: &mut AppCallSession,
        receiver: NonNull<c_void>,
    ) -> Result<AppVoipAdmission<'owner, 'vm>, VoipControlError> {
        if self.android_api_level()? < 34 {
            return Err(VoipControlError::UnsupportedApi);
        }
        vm.check_env(self)?;
        let class = self.find_class(c"android/os/OutcomeReceiver")?;
        if !unsafe { class.is_instance(receiver)? } {
            return Err(VoipControlError::WrongObject);
        }
        let receiver = unsafe { retain_object(self, vm, receiver)? };
        if !session.claim_admission() {
            return Err(VoipControlError::WrongTransaction);
        }
        Ok(AppVoipAdmission {
            vm,
            receiver,
            session: session.identity(),
        })
    }
}
impl<'owner, 'vm> AppVoipAdmission<'owner, 'vm> {
    fn matches(&self, session: &AppCallSession) -> Result<(), VoipControlError> {
        if session.identity() != self.session || !session.admission_is_pending() {
            return Err(VoipControlError::WrongTransaction);
        }
        Ok(())
    }

    /// Adopt the platform's actual newly delivered CallControl and only
    /// then allow the logical state to become Ringing or Dialing.
    ///
    /// # Safety
    /// Both references are from this exact app-owned onResult callback:
    /// the live `this` receiver and Android's newly supplied control.
    pub unsafe fn accept(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        receiver: NonNull<c_void>,
        result: NonNull<c_void>,
    ) -> Result<AppVoipControl<'owner, 'vm>, VoipControlError> {
        self.matches(session)?;
        unsafe { verify_receiver(env, &self.receiver, receiver)? };
        let control = unsafe { env.retain_app_voip_control(self.vm, result, session)? };
        session.platform_ready(true)?;
        Ok(control)
    }

    /// Apply the exact app-owned admission error without reading any error
    /// message or triggering a retry.
    ///
    /// # Safety
    /// receiver and error are live refs from the matching onError callback.
    pub unsafe fn fail(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        receiver: NonNull<c_void>,
        error: NonNull<c_void>,
    ) -> Result<VoipFailureReport, VoipControlError> {
        self.matches(session)?;
        unsafe { verify_receiver(env, &self.receiver, receiver)? };
        let code = unsafe { env.voip_failure_code(error)? };
        let disposition = code.disposition();
        match disposition {
            VoipFailureDisposition::Uncertain => session.expire_admission()?,
            VoipFailureDisposition::Refused | VoipFailureDisposition::NoLongerTracked => {
                session.platform_ready(false)?;
            }
        }
        Ok(VoipFailureReport { code, disposition })
    }

    /// The completion did not arrive by the caller's deadline. Do not
    /// re-add or start the call automatically.
    pub fn expire(self, session: &mut AppCallSession) -> Result<(), VoipControlError> {
        self.matches(session)?;
        session.expire_admission()?;
        Ok(())
    }
}
