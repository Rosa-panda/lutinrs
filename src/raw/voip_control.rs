//! Exact CallControl identity for an application-owned VoIP session.
//! No carrier call, account registration, or call creation API.
use super::super::{Env, Error, JValue, LocalInstance, Vm, VmGlobalInstance};
use super::{
    calls::method_id, voip_account::object, VoipEndpointKind, VoipRouteCatalog, VoipRouteChoice, VoipRouteError,
};
use crate::telecom_state::{
    AppCallSession, CallOrigin, CallPhase, CallTransition, Completion, PendingTransition,
    RouteRequestId, TransactionError, TransactionId,
};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VoipControlError {
    WrongObject,
    WrongTransaction,
    AdmissionAlreadySubmitted,
    BindingCheck(super::VoipBindingCheckError),
    BindingNotReady(super::VoipBindingReadiness),
    UnsupportedTransition,
    Jni(Error),
    SubmissionUncertain(Error),
    State(TransactionError),
    Route(VoipRouteError),
    UnsupportedRoute,
    InvalidMuteValue,
}
impl From<Error> for VoipControlError {
    fn from(error: Error) -> Self {
        Self::Jni(error)
    }
}
impl From<TransactionError> for VoipControlError {
    fn from(error: TransactionError) -> Self {
        Self::State(error)
    }
}
impl From<VoipRouteError> for VoipControlError {
    fn from(error: VoipRouteError) -> Self {
        Self::Route(error)
    }
}
impl core::fmt::Display for VoipControlError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::WrongObject => f.write_str("Pass an android.os.OutcomeReceiver from this call session"),
            Self::WrongTransaction => f.write_str("This call is waiting on Telecom, disconnected or uncertain; wait for the current transaction to finish"),
            Self::AdmissionAlreadySubmitted => f.write_str("Set call options before submitting the call to Telecom"),
            Self::BindingCheck(error) => core::fmt::Display::fmt(error, f),
            Self::BindingNotReady(readiness) => write!(f, "The call service binding is not ready ({readiness:?}); declare the service in the manifest and wait for it to bind"),
            Self::UnsupportedTransition => f.write_str("This pending step only allows activate or hold; call the matching method"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
            Self::SubmissionUncertain(error) => write!(f, "Telecom may or may not have accepted the call ({error}); treat the call as ended and start a new one"),
            Self::State(error) => core::fmt::Display::fmt(error, f),
            Self::Route(error) => core::fmt::Display::fmt(error, f),
            Self::UnsupportedRoute => f.write_str("Pick an earpiece, speaker, wired headset or Bluetooth route; streaming and unknown routes cannot be chosen"),
            Self::InvalidMuteValue => f.write_str("Telecom reported a mute state that is not true or false; treat mute as unknown"),
        }
    }
}
impl std::error::Error for VoipControlError {}

const CONTROL: &CStr = c"android/telecom/CallControl";
const EXECUTOR: &CStr = c"java/util/concurrent/Executor";
const OUTCOME: &CStr = c"android/os/OutcomeReceiver";
const CALL_EXCEPTION: &CStr = c"android/telecom/CallException";
const CHANGE: &CStr = c"(Ljava/util/concurrent/Executor;Landroid/os/OutcomeReceiver;)V";
const DISCONNECT: &CStr =
    c"(Landroid/telecom/DisconnectCause;Ljava/util/concurrent/Executor;Landroid/os/OutcomeReceiver;)V";

const ANSWER: &CStr = c"(ILjava/util/concurrent/Executor;Landroid/os/OutcomeReceiver;)V";

fn local_cause<'env, 'thread>(
    env: &'env Env<'thread>,
) -> Result<super::super::OwnedRef<'env, 'thread>, Error> {
    let class = env.find_class(c"android/telecom/DisconnectCause")?;
    let local = class.static_int(c"LOCAL")?;
    let ctor = method_id(
        env,
        &class,
        c"<init>",
        c"(I)V",
        "DisconnectCause constructor",
    )?;
    let table = env.ready_table()?;
    let (new, delete) = unsafe {
        (
            addr_of!((*table).new_object_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let args = [JValue { int: local }];
    // SAFETY: public one-int constructor and Android's own LOCAL value.
    env.owned_ref(
        unsafe {
            new(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                ctor.as_ptr(),
                args.as_ptr(),
            )
        },
        delete,
        "local Android DisconnectCause",
    )
}

const ROUTE: &CStr =
    c"(Landroid/telecom/CallEndpoint;Ljava/util/concurrent/Executor;Landroid/os/OutcomeReceiver;)V";

/// Retain an already verified strong reference from the current frame.
pub(super) unsafe fn retain_object<'owner, 'vm>(
    env: &Env<'_>,
    vm: &'owner Vm<'vm>,
    object: NonNull<c_void>,
) -> Result<VmGlobalInstance<'owner, 'vm>, Error> {
    vm.check_env(env)?;
    let table = env.ready_table()?;
    let (duplicate, delete) = unsafe {
        (
            addr_of!((*table).new_local_ref).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let duplicate = duplicate.ok_or(Error::MissingFunction("NewLocalRef"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: called after validating the borrowed object in this JNI frame.
    let local = LocalInstance(env.owned_ref(
        unsafe { duplicate(env.ptr.as_ptr(), object.as_ptr()) },
        delete,
        "VoIP control object",
    )?);
    vm.keep_instance(&local)
}

/// Identifier Telecom assigned to this app's own delivered CallControl.
/// This is only for in-app correlation; it is not a phone number, session
/// token, authority to control a call, or a key for looking up other calls.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct AppVoipCallId([u8; 16]);
impl core::fmt::Debug for AppVoipCallId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("AppVoipCallId(<redacted>)")
    }
}
impl AppVoipCallId {
    /// The two Java UUID halves in network byte order. No string allocation.
    /// Keep the identifier within the app unless sharing is explicitly intended.
    pub const fn as_bytes(self) -> [u8; 16] {
        self.0
    }

    fn from_uuid_halves(most: i64, least: i64) -> Self {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(&most.to_be_bytes());
        bytes[8..].copy_from_slice(&least.to_be_bytes());
        Self(bytes)
    }
}

/// VM-owned reference to the exact control object for one app session.
pub struct AppVoipControl<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    control: VmGlobalInstance<'owner, 'vm>,
    session: u64,
}

/// In-flight app-origin operation routed through one exact OutcomeReceiver.
/// Dropping only releases its reference; it never implies Telecom success,
/// cancellation, or a confirmed call state.
pub struct AppVoipOutcome<'owner, 'vm> {
    receiver: VmGlobalInstance<'owner, 'vm>,
    id: TransactionId,
}

/// A route outcome is not the observed route; Android's later endpoint
/// callback remains authoritative even when the request was accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoipRouteOutcomeStatus {
    AcceptedByPlatform,
    RejectedByPlatform,
    Uncertain,
}

pub struct AppVoipRouteOutcome<'owner, 'vm> {
    receiver: VmGlobalInstance<'owner, 'vm>,
    id: RouteRequestId,
}

/// Nonidentifying CallException code from an app-owned outcome. Exception
/// text and contact data are deliberately not copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoipFailureCode {
    Unspecified,
    CannotHoldCurrentCall,
    NotTracked,
    CannotActivate,
    NotPermitted,
    TimedOut,
    Unrecognized(i32),
}
impl From<i32> for VoipFailureCode {
    fn from(value: i32) -> Self {
        match value {
            1 => Self::Unspecified,
            2 => Self::CannotHoldCurrentCall,
            3 => Self::NotTracked,
            4 => Self::CannotActivate,
            5 => Self::NotPermitted,
            6 => Self::TimedOut,
            other => Self::Unrecognized(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoipFailureDisposition {
    Refused,
    Uncertain,
    NoLongerTracked,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoipFailureReport {
    pub code: VoipFailureCode,
    pub disposition: VoipFailureDisposition,
}
impl VoipFailureCode {
    pub(super) fn disposition(self) -> VoipFailureDisposition {
        match self {
            Self::NotTracked => VoipFailureDisposition::NoLongerTracked,
            Self::TimedOut | Self::Unspecified | Self::Unrecognized(_) => {
                VoipFailureDisposition::Uncertain
            }
            Self::CannotHoldCurrentCall | Self::CannotActivate | Self::NotPermitted => {
                VoipFailureDisposition::Refused
            }
        }
    }
}

pub(super) unsafe fn verify_receiver(
    env: &Env<'_>,
    retained: &VmGlobalInstance<'_, '_>,
    receiver: NonNull<c_void>,
) -> Result<(), VoipControlError> {
    let exact = retained.local(env)?;
    if !unsafe { env.is_same_object(exact.0.ptr, receiver)? } {
        return Err(VoipControlError::WrongObject);
    }
    Ok(())
}

impl Env<'_> {
    /// Read only the documented code of this app's own Telecom failure.
    ///
    /// # Safety
    /// exception is a live strong reference from this JNI frame/VM and
    /// belongs to the app's corresponding current platform outcome.
    pub unsafe fn voip_failure_code(
        &self,
        exception: NonNull<c_void>,
    ) -> Result<VoipFailureCode, VoipControlError> {
        let class = self.find_class(CALL_EXCEPTION)?;
        if !unsafe { class.is_instance(exception)? } {
            return Err(VoipControlError::WrongObject);
        }
        let method = method_id(self, &class, c"getCode", c"()I", "CallException.getCode")?;
        let table = self.ready_table()?;
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let code = unsafe {
            call(
                self.ptr.as_ptr(),
                exception.as_ptr(),
                method.as_ptr(),
                core::ptr::null(),
            )
        };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        Ok(code.into())
    }

    /// Retain an already delivered CallControl for this application's own
    /// new VoIP session. No OS operation is dispatched. The caller still
    /// applies platform_ready() after accepting this successful binding.
    ///
    /// # Safety
    /// control is the live object supplied to this app's matching addCall
    /// outcome in this JNI frame. Do not bind a foreign or fabricated call.
    pub unsafe fn retain_app_voip_control<'owner, 'vm>(
        &self,
        vm: &'owner Vm<'vm>,
        control: NonNull<c_void>,
        session: &AppCallSession,
    ) -> Result<AppVoipControl<'owner, 'vm>, VoipControlError> {
        if session.phase() != CallPhase::AwaitingPlatform {
            return Err(VoipControlError::WrongTransaction);
        }
        let class = self.find_class(CONTROL)?;
        if !unsafe { class.is_instance(control)? } {
            return Err(VoipControlError::WrongObject);
        }
        Ok(AppVoipControl {
            vm,
            control: unsafe { retain_object(self, vm, control)? },
            session: session.identity(),
        })
    }
}

impl<'owner, 'vm> AppVoipControl<'owner, 'vm> {
    /// Read the platform ID from this application's exact retained control.
    /// Refuses a different, disconnected or uncertain local session before
    /// touching JNI. Does not start a call, invoke a control operation, or
    /// enumerate any calls. A retained ID cannot authorize later actions.
    pub fn call_id(
        &self,
        env: &Env<'_>,
        session: &AppCallSession,
    ) -> Result<AppVoipCallId, VoipControlError> {
        if session.identity() != self.session {
            return Err(VoipControlError::WrongTransaction);
        }
        if matches!(session.phase(), CallPhase::Disconnected | CallPhase::Uncertain) {
            return Err(TransactionError::NotReady.into());
        }
        self.vm.check_env(env)?;
        let control = self.control.local(env)?;
        let control_class = env.find_class(CONTROL)?;
        let getter = method_id(
            env, &control_class, c"getCallId", c"()Landroid/os/ParcelUuid;", "app CallControl ID",
        )?;
        // SAFETY: this exact retained reference was checked as CallControl
        // at admission; the method has the public API 34 descriptor.
        let parcel = unsafe { object(env, control.0.ptr, getter, &[], "app call ID")? };
        let parcel_class = env.find_class(c"android/os/ParcelUuid")?;
        if !unsafe { parcel_class.is_instance(parcel.ptr)? } {
            return Err(VoipControlError::WrongObject);
        }
        let get_uuid = method_id(env, &parcel_class, c"getUuid", c"()Ljava/util/UUID;", "app call UUID")?;
        // SAFETY: getUuid() is the exact public method on this live ParcelUuid.
        let uuid = unsafe { object(env, parcel.ptr, get_uuid, &[], "app call UUID")? };
        let uuid_class = env.find_class(c"java/util/UUID")?;
        if !unsafe { uuid_class.is_instance(uuid.ptr)? } {
            return Err(VoipControlError::WrongObject);
        }
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_long_method_a).read() }
            .ok_or(Error::MissingFunction("CallLongMethodA"))?;
        let read = |name| {
            let getter = method_id(env, &uuid_class, name, c"()J", "app call UUID half")?;
            // SAFETY: both UUID getters take zero arguments and return jlong.
            let half = unsafe { call(env.ptr.as_ptr(), uuid.ptr.as_ptr(), getter.as_ptr(), core::ptr::null()) };
            if env.exception_pending()? {
                return Err(Error::PendingException);
            }
            Ok(half)
        };
        let most = read(c"getMostSignificantBits")?;
        let least = read(c"getLeastSignificantBits")?;
        Ok(AppVoipCallId::from_uuid_halves(most, least))
    }

    /// Submit a deliberate user selection for this application's active
    /// VoIP call, using only an original endpoint from the current catalog.
    /// It does not request a carrier/device-wide route or streaming.
    ///
    /// # Safety
    /// Executor and a fresh, unique receiver are app-owned same-VM refs.
    /// The app must supply the latest serialized platform options, call
    /// only from a current explicit route action, and must not reenter
    /// this session from the callback during JNI submission.
    pub unsafe fn request_route(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        catalog: &VoipRouteCatalog<'_, '_>,
        choice: VoipRouteChoice,
        executor: NonNull<c_void>,
        receiver: NonNull<c_void>,
    ) -> Result<AppVoipRouteOutcome<'owner, 'vm>, VoipControlError> {
        if session.identity() != self.session {
            return Err(VoipControlError::WrongTransaction);
        }
        session.check_route_request()?;
        self.vm.check_env(env)?;
        let (endpoint, kind) = catalog.current_object(env, session, choice)?;
        if matches!(
            kind,
            VoipEndpointKind::Streaming | VoipEndpointKind::Unknown(_)
        ) {
            return Err(VoipControlError::UnsupportedRoute);
        }
        let (executor_class, receiver_class) =
            (env.find_class(EXECUTOR)?, env.find_class(OUTCOME)?);
        if !unsafe { executor_class.is_instance(executor)? }
            || !unsafe { receiver_class.is_instance(receiver)? }
        {
            return Err(VoipControlError::WrongObject);
        }
        let target = self.control.local(env)?;
        let control_class = env.find_class(CONTROL)?;
        let method = method_id(
            env,
            &control_class,
            c"requestCallEndpointChange",
            ROUTE,
            "CallControl route request",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let kept = unsafe { retain_object(env, self.vm, receiver)? };
        let id = session.begin_route_request()?;
        let args = [
            JValue {
                object: endpoint.as_raw(),
            },
            JValue {
                object: executor.as_ptr(),
            },
            JValue {
                object: receiver.as_ptr(),
            },
        ];
        // SAFETY: all references and exact descriptors were checked.
        unsafe {
            call(
                env.ptr.as_ptr(),
                target.as_raw(),
                method.as_ptr(),
                args.as_ptr(),
            )
        };
        match env.exception_pending() {
            Ok(false) => Ok(AppVoipRouteOutcome { receiver: kept, id }),
            status => {
                session.finish_route_request(id, true)?;
                Err(VoipControlError::SubmissionUncertain(
                    status.err().unwrap_or(Error::PendingException),
                ))
            }
        }
    }

    /// Dispatch one explicit app-origin Activate or Hold request. A later
    /// exact outcome, not successful JNI return, changes Rust's phase.
    ///
    /// # Safety
    /// Executor and a fresh receiver for this token are live app-owned
    /// JNI references in this Env. The receiver may queue its result but
    /// must not synchronously reenter or borrow this session. Caller
    /// serializes the eventual result against session timeout/teardown.
    pub unsafe fn submit_activation(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        pending: PendingTransition,
        executor: NonNull<c_void>,
        receiver: NonNull<c_void>,
    ) -> Result<AppVoipOutcome<'owner, 'vm>, VoipControlError> {
        if !matches!(
            pending.operation(),
            CallTransition::Activate | CallTransition::Hold
        ) {
            return Err(VoipControlError::UnsupportedTransition);
        }
        unsafe { self.submit_phase_transition(env, session, pending, executor, receiver) }
    }

    /// Submit one deliberate local hang-up for this application's own call.
    /// Uses only Android's LOCAL cause; it cannot end a carrier or foreign call.
    ///
    /// # Safety
    /// Only an explicit user hang-up is valid. Executor and fresh outcome
    /// receiver must be live same-VM references and must not reenter the
    /// borrowed session while submission is in progress.
    pub unsafe fn submit_disconnect(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        pending: PendingTransition,
        executor: NonNull<c_void>,
        receiver: NonNull<c_void>,
    ) -> Result<AppVoipOutcome<'owner, 'vm>, VoipControlError> {
        if pending.operation() != CallTransition::Disconnect {
            return Err(VoipControlError::UnsupportedTransition);
        }
        unsafe { self.submit_phase_transition(env, session, pending, executor, receiver) }
    }

    /// Answer one already ringing app-owned call after the user's explicit
    /// Answer action. This path supplies only Android's AUDIO_CALL type and
    /// never opens microphone or video capture, or answers a carrier call.
    ///
    /// # Safety
    /// Only a current deliberate user answer is valid. Executor and fresh
    /// receiver are live same-VM refs; callbacks must not reenter the
    /// borrowed session during submission.
    pub unsafe fn submit_audio_answer(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        pending: PendingTransition,
        executor: NonNull<c_void>,
        receiver: NonNull<c_void>,
    ) -> Result<AppVoipOutcome<'owner, 'vm>, VoipControlError> {
        if pending.operation() != CallTransition::Answer {
            return Err(VoipControlError::UnsupportedTransition);
        }
        unsafe { self.submit_phase_transition(env, session, pending, executor, receiver) }
    }

    unsafe fn submit_phase_transition(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        pending: PendingTransition,
        executor: NonNull<c_void>,
        receiver: NonNull<c_void>,
    ) -> Result<AppVoipOutcome<'owner, 'vm>, VoipControlError> {
        if session.identity() != self.session
            || session.pending() != Some(pending)
            || pending.origin() != CallOrigin::App
        {
            return Err(VoipControlError::WrongTransaction);
        }
        let (name, signature) = match pending.operation() {
            CallTransition::Activate => (c"setActive", CHANGE),
            CallTransition::Hold => (c"setInactive", CHANGE),
            CallTransition::Disconnect => (c"disconnect", DISCONNECT),
            CallTransition::Answer => (c"answer", ANSWER),
        };
        self.vm.check_env(env)?;
        let (executor_class, receiver_class) =
            (env.find_class(EXECUTOR)?, env.find_class(OUTCOME)?);
        if !unsafe { executor_class.is_instance(executor)? }
            || !unsafe { receiver_class.is_instance(receiver)? }
        {
            return Err(VoipControlError::WrongObject);
        }
        let target = self.control.local(env)?;
        let control_class = env.find_class(CONTROL)?;
        let method = method_id(
            env,
            &control_class,
            name,
            signature,
            "CallControl transition",
        )?;
        let cause = if pending.operation() == CallTransition::Disconnect {
            Some(local_cause(env)?)
        } else {
            None
        };
        let first_argument = match pending.operation() {
            CallTransition::Answer => Some(JValue {
                int: env
                    .find_class(c"android/telecom/CallAttributes")?
                    .static_int(c"AUDIO_CALL")?,
            }),
            CallTransition::Disconnect => cause.as_ref().map(|cause| JValue {
                object: cause.ptr.as_ptr(),
            }),
            _ => None,
        };
        let first_index = usize::from(first_argument.is_none());
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let outcome = AppVoipOutcome {
            receiver: unsafe { retain_object(env, self.vm, receiver)? },
            id: pending.id(),
        };
        if !session.claim_app_submission(pending) {
            return Err(VoipControlError::WrongTransaction);
        }
        let args = [
            first_argument.unwrap_or(JValue { int: 0 }),
            JValue {
                object: executor.as_ptr(),
            },
            JValue {
                object: receiver.as_ptr(),
            },
        ];
        let args = &args[first_index..];
        // SAFETY: all objects are typed live same-VM refs; matching logical
        // token claims a single send, and the callback cannot reenter it.
        unsafe {
            call(
                env.ptr.as_ptr(),
                target.as_raw(),
                method.as_ptr(),
                args.as_ptr(),
            )
        };
        match env.exception_pending() {
            Ok(false) => Ok(outcome),
            status => {
                // Dispatch may have occurred before an exception. Do not
                // retry or convert this into a normal platform rejection.
                session.expire(pending.id())?;
                Err(VoipControlError::SubmissionUncertain(
                    status.err().unwrap_or(Error::PendingException),
                ))
            }
        }
    }
}

impl AppVoipOutcome<'_, '_> {
    pub fn id(&self) -> TransactionId {
        self.id
    }

    /// Apply an exact success/error callback after returning from submission.
    /// The pending state and receiver identity reject wrong or stale outcomes.
    ///
    /// # Safety
    /// Receiver is the live `this` from the app's corresponding current
    /// OutcomeReceiver.onResult/onError call. Do not synthesize a result.
    pub unsafe fn finish(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        receiver: NonNull<c_void>,
        accepted: bool,
    ) -> Result<Completion, VoipControlError> {
        if session.pending().map(PendingTransition::id) != Some(self.id) {
            return Err(VoipControlError::WrongTransaction);
        }
        unsafe { verify_receiver(env, &self.receiver, receiver)? };
        Ok(session.complete(self.id, accepted)?)
    }

    /// Resolve the exact onError callback using its typed failure code.
    /// Timeout or unspecified outcomes are not retried or silently treated
    /// as refusal. NotTracked ends this bridge's own logical Telecom session.
    ///
    /// # Safety
    /// receiver and exception are live references from this request's
    /// current app-owned OutcomeReceiver.onError callback in env's VM.
    pub unsafe fn finish_failure(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        receiver: NonNull<c_void>,
        exception: NonNull<c_void>,
    ) -> Result<VoipFailureReport, VoipControlError> {
        if session.pending().map(PendingTransition::id) != Some(self.id) {
            return Err(VoipControlError::WrongTransaction);
        }
        unsafe { verify_receiver(env, &self.receiver, receiver)? };
        let code = unsafe { env.voip_failure_code(exception)? };
        let disposition = code.disposition();
        match disposition {
            VoipFailureDisposition::Refused => {
                session.complete(self.id, false)?;
            }
            VoipFailureDisposition::Uncertain => {
                session.expire(self.id)?;
            }
            VoipFailureDisposition::NoLongerTracked => {
                session.platform_closed();
            }
        }
        Ok(VoipFailureReport { code, disposition })
    }
}

impl AppVoipRouteOutcome<'_, '_> {
    /// Consume the current result without inferring a route change, even
    /// from success. The app follows the actual endpoint event.
    ///
    /// # Safety
    /// Receiver is the live `this` for this current onResult/onError call
    /// in the same VM. Do not synthesize a platform outcome.
    pub unsafe fn finish(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        receiver: NonNull<c_void>,
        accepted: bool,
    ) -> Result<VoipRouteOutcomeStatus, VoipControlError> {
        if !session.route_is_pending(self.id) {
            return Err(VoipControlError::WrongTransaction);
        }
        unsafe { verify_receiver(env, &self.receiver, receiver)? };
        session.finish_route_request(self.id, false)?;
        Ok(if accepted {
            VoipRouteOutcomeStatus::AcceptedByPlatform
        } else {
            VoipRouteOutcomeStatus::RejectedByPlatform
        })
    }

    /// Resolve a typed onError without inventing a route observation.
    ///
    /// # Safety
    /// receiver and exception are live references from this request's
    /// current app-owned OutcomeReceiver.onError callback in env's VM.
    pub unsafe fn finish_failure(
        &self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        receiver: NonNull<c_void>,
        exception: NonNull<c_void>,
    ) -> Result<VoipFailureReport, VoipControlError> {
        if !session.route_is_pending(self.id) {
            return Err(VoipControlError::WrongTransaction);
        }
        unsafe { verify_receiver(env, &self.receiver, receiver)? };
        let code = unsafe { env.voip_failure_code(exception)? };
        let disposition = code.disposition();
        match disposition {
            VoipFailureDisposition::Refused => session.finish_route_request(self.id, false)?,
            VoipFailureDisposition::Uncertain => session.finish_route_request(self.id, true)?,
            VoipFailureDisposition::NoLongerTracked => session.platform_closed(),
        }
        Ok(VoipFailureReport { code, disposition })
    }

    /// On a caller deadline, do not guess or retry the route for this
    /// session; general call activation/hold/teardown remain independent.
    pub fn expire(
        self,
        session: &mut AppCallSession,
    ) -> Result<VoipRouteOutcomeStatus, VoipControlError> {
        session.finish_route_request(self.id, true)?;
        Ok(VoipRouteOutcomeStatus::Uncertain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documented_refusals_are_retriable_by_a_new_user_action() {
        use VoipFailureDisposition::*;
        for code in [2, 4, 5] {
            assert_eq!(VoipFailureCode::from(code).disposition(), Refused);
        }
        for code in [0, 1, 6, 99] {
            assert_eq!(VoipFailureCode::from(code).disposition(), Uncertain);
        }
        assert_eq!(VoipFailureCode::from(3).disposition(), NoLongerTracked);
    }
}
