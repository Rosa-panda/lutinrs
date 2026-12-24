//! Correlate an app-owned transactional Telecom admission outcome.
//! Only the explicit foreground API may submit a prepared own-app call.
use super::super::{Env, Error, JValue, Vm, VmGlobalInstance};
use super::{
    AppVoipControl, AppVoipMuteObserver, MainThread, PreparedVoipCallAttributes,
    VoipBindingReadiness, VoipControlError, VoipFailureDisposition, VoipFailureReport,
    calls::method_id,
    intent::new_key,
    voip_account::object,
    voip_control::{retain_object, verify_receiver},
};
use crate::telecom_state::AppCallSession;
use core::{
    ffi::c_void,
    ptr::{NonNull, addr_of},
};

/// One-shot token for an app's own platform add-call outcome. The caller
/// owns dispatch, account/manifest configuration and timeout policy.
/// Drop releases retained callbacks, not the pending logical admission.
pub struct AppVoipAdmission<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    receiver: VmGlobalInstance<'owner, 'vm>,
    session: u64,
    submitted: bool,
    observe_mute: bool,
    mute: Option<AppVoipMuteObserver<'owner, 'vm>>,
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
            submitted: false,
            observe_mute: false,
            mute: None,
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

    /// Opt in before submitting the call. The existing admission path does
    /// not retain a CallEventCallback by default.
    pub fn observe_mute_on_submit(&mut self) -> Result<(), VoipControlError> {
        if self.submitted {
            return Err(VoipControlError::AdmissionAlreadySubmitted);
        }
        self.observe_mute = true;
        Ok(())
    }

    /// Take the observer once after a successful admission outcome.
    /// Queue any earlier event behind the admission result on the app's
    /// serial adapter. Before the first observation the state is Unknown.
    pub fn take_mute_observer(
        &mut self,
        session: &AppCallSession,
    ) -> Result<Option<AppVoipMuteObserver<'owner, 'vm>>, VoipControlError> {
        if let Some(observer) = self.mute.as_ref() {
            observer.check_session(session)?;
        } else if session.identity() != self.session {
            return Err(VoipControlError::WrongTransaction);
        }
        Ok(self.mute.take())
    }

    /// Submit this app's prepared audio-only VoIP session to Android
    /// Telecom once, after a deliberate foreground user action. The app
    /// retains responsibility for a registered account and its private
    /// signaling. This does not dial a carrier number or open audio.
    ///
    /// # Safety
    /// activity is a live own foreground Activity in this frame, and all
    /// callback arguments are live own, correctly bound objects in its
    /// VM. Executor and callbacks must queue results without reentering
    /// the borrowed session during dispatch. Do not invoke this method
    /// for a session already submitted through another adapter. No
    /// fallback launch or retry.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn submit_add_call(
        &mut self,
        main: &MainThread<'_, '_>,
        activity: NonNull<c_void>,
        session: &mut AppCallSession,
        attributes: &PreparedVoipCallAttributes<'_, '_>,
        binding_service: &str,
        executor: NonNull<c_void>,
        handshakes: NonNull<c_void>,
        events: NonNull<c_void>,
    ) -> Result<(), VoipControlError> {
        self.matches(session)?;
        if self.submitted {
            return Err(VoipControlError::AdmissionAlreadySubmitted);
        }
        let env = main.env();
        self.vm.check_env(env)?;
        if attributes.env.ptr != env.ptr || attributes.direction != session.direction() {
            return Err(VoipControlError::WrongTransaction);
        }
        let activity_class = env.find_class(c"android/app/Activity")?;
        if !unsafe { activity_class.is_instance(activity)? }
            || unsafe { env.app_package_name(activity)? } != attributes.package
        {
            return Err(VoipControlError::WrongObject);
        }
        let readiness = unsafe { env.inspect_voip_binding_service(activity, binding_service) }
            .map_err(VoipControlError::BindingCheck)?;
        if readiness != VoipBindingReadiness::Ready {
            return Err(VoipControlError::BindingNotReady(readiness));
        }
        for (value, class) in [
            (executor, c"java/util/concurrent/Executor"),
            (handshakes, c"android/telecom/CallControlCallback"),
            (events, c"android/telecom/CallEventCallback"),
        ] {
            if !unsafe { env.find_class(class)?.is_instance(value)? } {
                return Err(VoipControlError::WrongObject);
            }
        }
        let ctx = env.find_class(c"android/content/Context")?;
        let get_manager = method_id(
            env,
            &ctx,
            c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;",
            "own Telecom service",
        )?;
        let name = new_key(env, "telecom")?;
        let manager = unsafe {
            object(
                env,
                activity,
                get_manager,
                &[JValue {
                    object: name.ptr.as_ptr(),
                }],
                "TelecomManager service",
            )?
        };
        let manager_class = env.find_class(c"android/telecom/TelecomManager")?;
        if !unsafe { manager_class.is_instance(manager.ptr)? } {
            return Err(VoipControlError::WrongObject);
        }
        let method = method_id(
            env, &manager_class, c"addCall",
            c"(Landroid/telecom/CallAttributes;Ljava/util/concurrent/Executor;Landroid/os/OutcomeReceiver;Landroid/telecom/CallControlCallback;Landroid/telecom/CallEventCallback;)V",
            "TelecomManager.addCall",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let outcome = self.receiver.local(env)?;
        let args = [
            JValue {
                object: attributes.attributes.ptr.as_ptr(),
            },
            JValue {
                object: executor.as_ptr(),
            },
            JValue {
                object: outcome.as_raw(),
            },
            JValue {
                object: handshakes.as_ptr(),
            },
            JValue {
                object: events.as_ptr(),
            },
        ];
        let mute = if self.observe_mute {
            Some(AppVoipMuteObserver::new(session, unsafe {
                retain_object(env, self.vm, events)?
            }))
        } else {
            None
        };
        self.submitted = true;
        // SAFETY: permission, app package, documented protected service,
        // exact frame-local references and control/event types checked.
        unsafe {
            call(
                env.ptr.as_ptr(),
                manager.ptr.as_ptr(),
                method.as_ptr(),
                args.as_ptr(),
            )
        };
        match env.exception_pending() {
            Ok(false) => {
                self.mute = mute;
                Ok(())
            }
            status => {
                session.expire_admission()?;
                Err(VoipControlError::SubmissionUncertain(
                    status.err().unwrap_or(Error::PendingException),
                ))
            }
        }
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
