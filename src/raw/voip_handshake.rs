//! One-shot acknowledgement of an OS request already delivered to this
//! application's own Telecom callback. No creation or control of carrier calls.
use super::super::{Env, Error, JValue, LocalInstance, OwnedRef, Vm, VmGlobalInstance};
use super::calls::method_id;
use crate::telecom_state::{
    AppCallSession, CallOrigin, CallTransition, Completion, PendingTransition, TransactionError,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[non_exhaustive]
pub enum VoipHandshakeError {
    WrongTransaction,
    AlreadyAttempted,
    #[cfg(target_os = "android")]
    BudgetAlreadyBound,
    #[cfg(target_os = "android")]
    BudgetNotBound,
    #[cfg(target_os = "android")]
    BudgetElapsed,
    #[cfg(target_os = "android")]
    Budget(VoipAckBudgetError),
    WrongDisconnectCauseObject,
    WrongConsumerObject,
    Jni(Error),
    State(TransactionError),
}
impl From<Error> for VoipHandshakeError {
    fn from(error: Error) -> Self {
        Self::Jni(error)
    }
}
impl From<TransactionError> for VoipHandshakeError {
    fn from(error: TransactionError) -> Self {
        Self::State(error)
    }
}
impl core::fmt::Display for VoipHandshakeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::WrongTransaction => f.write_str("This handshake belongs to another pending call step; use the handshake for the current step"),
            Self::AlreadyAttempted => f.write_str("This handshake was already answered; create a new one for the next call step"),
            #[cfg(target_os = "android")]
            Self::BudgetAlreadyBound => f.write_str("This handshake already has an acknowledgement budget; bind it once"),
            #[cfg(target_os = "android")]
            Self::BudgetNotBound => f.write_str("Bind an acknowledgement budget before answering this handshake"),
            #[cfg(target_os = "android")]
            Self::BudgetElapsed => f.write_str("The acknowledgement budget ran out, so the call step was expired; start the step again"),
            #[cfg(target_os = "android")]
            Self::Budget(error) => core::fmt::Display::fmt(error, f),
            Self::WrongDisconnectCauseObject => f.write_str("Pass an android.telecom.DisconnectCause"),
            Self::WrongConsumerObject => f.write_str("Pass the java.util.function.Consumer that Telecom gave this call step"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
            Self::State(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for VoipHandshakeError {}

/// Public Android Telecom code from one request delivered to the app's
/// own call. This is not a carrier disconnect reason, and does not mean
/// the requested local cleanup or acknowledgement has completed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VoipDisconnectCause {
    Unknown,
    Error,
    Local,
    Remote,
    Canceled,
    Missed,
    Rejected,
    Busy,
    Restricted,
    Other,
    ConnectionManagerNotSupported,
    AnsweredElsewhere,
    CallPulled,
    Unrecognized(i32),
}
impl From<i32> for VoipDisconnectCause {
    fn from(code: i32) -> Self {
        match code {
            0 => Self::Unknown,
            1 => Self::Error,
            2 => Self::Local,
            3 => Self::Remote,
            4 => Self::Canceled,
            5 => Self::Missed,
            6 => Self::Rejected,
            7 => Self::Busy,
            8 => Self::Restricted,
            9 => Self::Other,
            10 => Self::ConnectionManagerNotSupported,
            11 => Self::AnsweredElsewhere,
            12 => Self::CallPulled,
            other => Self::Unrecognized(other),
        }
    }
}

#[cfg(any(target_os = "android", test))]
use std::time::Duration;

/// Nonrenewable local budget for one Android callback, not the OS deadline.
#[cfg(any(target_os = "android", test))]
#[derive(Debug)]
pub struct VoipAckBudget {
    pending: PendingTransition,
    captured: Duration,
    cutoff: Duration,
}
#[cfg(any(target_os = "android", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum VoipAckBudgetError {
    WrongTransaction,
    InvalidBudget,
    #[cfg(target_os = "android")]
    Clock(Option<i32>),
}
#[cfg(any(target_os = "android", test))]
impl core::fmt::Display for VoipAckBudgetError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::WrongTransaction => f.write_str("This budget belongs to another pending call step; create a budget for the current step"),
            Self::InvalidBudget => f.write_str("Pass an acknowledgement budget greater than zero and at most 5 seconds"),
            #[cfg(target_os = "android")]
            Self::Clock(Some(code)) => write!(f, "Reading CLOCK_BOOTTIME failed (errno {code}); retry"),
            #[cfg(target_os = "android")]
            Self::Clock(None) => f.write_str("Reading CLOCK_BOOTTIME failed; retry"),
        }
    }
}
#[cfg(any(target_os = "android", test))]
impl std::error::Error for VoipAckBudgetError {}

#[cfg(any(target_os = "android", test))]
impl VoipAckBudget {
    /// Capture immediately after reserving the platform-origin transaction at
    /// callback entry. This uses CLOCK_BOOTTIME, which counts device suspend.
    /// The platform's own timeout may already have started.
    #[cfg(target_os = "android")]
    pub fn capture(
        pending: PendingTransition,
        budget: Duration,
    ) -> Result<Self, VoipAckBudgetError> {
        Self::from_sample(pending, Self::now()?, budget)
    }

    #[cfg(target_os = "android")]
    fn now() -> Result<Duration, VoipAckBudgetError> {
        crate::native::TimerClock::BootTime
            .now()
            .map_err(|e| VoipAckBudgetError::Clock(e.raw_os_error()))
    }

    fn from_sample(
        pending: PendingTransition,
        captured: Duration,
        budget: Duration,
    ) -> Result<Self, VoipAckBudgetError> {
        if pending.origin() != CallOrigin::Platform {
            return Err(VoipAckBudgetError::WrongTransaction);
        }
        if budget.is_zero() || budget > Duration::from_secs(5) {
            return Err(VoipAckBudgetError::InvalidBudget);
        }
        let cutoff = captured
            .checked_add(budget)
            .ok_or(VoipAckBudgetError::InvalidBudget)?;
        Ok(Self {
            pending,
            captured,
            cutoff,
        })
    }

    fn open_at(&self, now: Duration) -> bool {
        self.captured <= now && now < self.cutoff
    }
}
#[cfg(target_os = "android")]
fn budget_failure(budget: Option<&VoipAckBudget>) -> Option<VoipHandshakeError> {
    let budget = budget?;
    match VoipAckBudget::now() {
        Ok(now) if budget.open_at(now) => None,
        Ok(_) => Some(VoipHandshakeError::BudgetElapsed),
        Err(e) => Some(VoipHandshakeError::Budget(e)),
    }
}

/// The exact Boolean Consumer tied to one pending platform-origin transition.
/// It is retained before the callback frame exits. Never auto-acknowledges on
/// Drop; the app owns its deadline and media/control decision.
pub struct VoipHandshake<'owner, 'vm> {
    consumer: VmGlobalInstance<'owner, 'vm>,
    pending: PendingTransition,
    attempted: bool,
    #[cfg(target_os = "android")]
    budget: Option<VoipAckBudget>,
}
impl Env<'_> {
    /// Decode a boxed Boolean from a known app-owned callback result.
    /// # Safety
    /// value must be a live java.lang.Boolean from this JNI frame and VM.
    pub unsafe fn read_boxed_boolean(&self, value: NonNull<c_void>) -> Result<bool, Error> {
        let class = self.find_class(c"java/lang/Boolean")?;
        let id = method_id(
            self,
            &class,
            c"booleanValue",
            c"()Z",
            "Boolean.booleanValue",
        )?;
        let table = self.ready_table()?;
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let result = unsafe {
            call(
                self.ptr.as_ptr(),
                value.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if self.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(result != 0)
    }
    /// Read only `DisconnectCause.getCode()` when retaining an app-owned
    /// Android `onDisconnect` handshake. No label, description, reason
    /// string, or carrier data is obtained. This does not acknowledge or
    /// change the pending transaction.
    ///
    /// # Safety
    /// Both live references came from the same own-call `onDisconnect`
    /// callback and are valid in this Env. The application serializes its
    /// callback adapter and binds the actual Rust session for that callback.
    pub unsafe fn retain_voip_disconnect_handshake<'owner, 'vm>(
        &self,
        vm: &'owner Vm<'vm>,
        session: &AppCallSession,
        pending: PendingTransition,
        cause: NonNull<c_void>,
        consumer: NonNull<c_void>,
    ) -> Result<(VoipDisconnectCause, VoipHandshake<'owner, 'vm>), VoipHandshakeError> {
        if pending.origin() != CallOrigin::Platform
            || pending.operation() != CallTransition::Disconnect
            || session.pending() != Some(pending)
        {
            return Err(VoipHandshakeError::WrongTransaction);
        }
        vm.check_env(self)?;
        let class = self.find_class(c"android/telecom/DisconnectCause")?;
        if !unsafe { class.is_instance(cause)? } {
            return Err(VoipHandshakeError::WrongDisconnectCauseObject);
        }
        let consumer_class = self.find_class(c"java/util/function/Consumer")?;
        if !unsafe { consumer_class.is_instance(consumer)? } {
            return Err(VoipHandshakeError::WrongConsumerObject);
        }
        let id = method_id(self, &class, c"getCode", c"()I", "DisconnectCause.getCode")?;
        let table = self.ready_table()?;
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        let code = unsafe {
            call(
                self.ptr.as_ptr(),
                cause.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if self.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        let handshake = unsafe { self.retain_voip_handshake(vm, consumer, session, pending)? };
        Ok((code.into(), handshake))
    }
    /// Retain one app-owned CallControlCallback completion Consumer.
    /// # Safety
    /// consumer is the live `java.util.function.Consumer<Boolean>` supplied
    /// by Android to this application's own current CallControlCallback,
    /// in this Env and VM (or a private synthetic Consumer in a test).
    /// The matching Rust session and its callback
    /// adapter are serialized; do not bind a foreign or invented Consumer.
    pub unsafe fn retain_voip_handshake<'owner, 'vm>(
        &self,
        vm: &'owner Vm<'vm>,
        consumer: NonNull<c_void>,
        session: &AppCallSession,
        pending: PendingTransition,
    ) -> Result<VoipHandshake<'owner, 'vm>, VoipHandshakeError> {
        if pending.origin() != CallOrigin::Platform || session.pending() != Some(pending) {
            return Err(VoipHandshakeError::WrongTransaction);
        }
        vm.check_env(self)?;
        let table = self.ready_table()?;
        let (new, delete) = unsafe {
            (
                addr_of!((*table).new_local_ref).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact live app-owned callback parameter guaranteed above.
        let local = LocalInstance(self.owned_ref(
            unsafe { new(self.ptr.as_ptr(), consumer.as_ptr()) },
            delete,
            "VoIP callback Consumer",
        )?);
        Ok(VoipHandshake {
            consumer: vm.keep_instance(&local)?,
            pending,
            attempted: false,
            #[cfg(target_os = "android")]
            budget: None,
        })
    }
}
fn boolean<'env, 'thread>(
    env: &'env Env<'thread>,
    value: bool,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let class = env.find_class(c"java/lang/Boolean")?;
    let table = env.ready_table()?;
    let (get, call, delete) = unsafe {
        (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let id = env.checked_pointer(
        unsafe {
            get(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                c"valueOf".as_ptr(),
                c"(Z)Ljava/lang/Boolean;".as_ptr(),
            )
        },
        "Boolean.valueOf",
    )?;
    let args = [JValue {
        boolean: u8::from(value),
    }];
    env.owned_ref(
        unsafe {
            call(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        },
        delete,
        "Boolean.valueOf",
    )
}
impl VoipHandshake<'_, '_> {
    /// Attach one budget to the exact platform callback. A second bind
    /// cannot move an existing cutoff.
    #[cfg(target_os = "android")]
    pub fn bind_ack_budget(&mut self, budget: VoipAckBudget) -> Result<(), VoipHandshakeError> {
        if self.attempted {
            return Err(VoipHandshakeError::AlreadyAttempted);
        }
        if budget.pending != self.pending {
            return Err(VoipHandshakeError::WrongTransaction);
        }
        if self.budget.is_some() {
            return Err(VoipHandshakeError::BudgetAlreadyBound);
        }
        self.budget = Some(budget);
        Ok(())
    }

    /// Expose the bound cutoff in the exact clock domain for an app-owned
    /// one-shot NativeTimer. This does not create a timer or dispatch JNI.
    #[cfg(target_os = "android")]
    pub fn ack_timer_deadline(
        &self,
    ) -> Result<Option<crate::native::TimerDeadline>, VoipAckBudgetError> {
        if self.attempted {
            return Ok(None);
        }
        self.budget
            .as_ref()
            .map(|budget| {
                crate::native::TimerDeadline::at(crate::native::TimerClock::BootTime, budget.cutoff)
                    .map_err(|e| VoipAckBudgetError::Clock(e.raw_os_error()))
            })
            .transpose()
    }

    /// Retire the still-pending callback after a timer wake without
    /// sending any acknowledgement. False means it is not due yet.
    #[cfg(target_os = "android")]
    pub fn retire_expired_budget(
        &mut self,
        session: &mut AppCallSession,
    ) -> Result<bool, VoipHandshakeError> {
        if self.attempted {
            return Err(VoipHandshakeError::AlreadyAttempted);
        }
        if session.pending() != Some(self.pending) {
            return Err(VoipHandshakeError::WrongTransaction);
        }
        let budget = self
            .budget
            .as_ref()
            .ok_or(VoipHandshakeError::BudgetNotBound)?;
        match budget_failure(Some(budget)) {
            None => Ok(false),
            Some(reason) => {
                session.expire(self.pending.id())?;
                self.attempted = true;
                if reason == VoipHandshakeError::BudgetElapsed {
                    Ok(true)
                } else {
                    Err(reason)
                }
            }
        }
    }

    /// Send the actual app operation's result exactly once. Prepare JNI
    /// resources before consuming the attempt. Once Consumer.accept is
    /// invoked, a JNI exception is an uncertain outcome, never a retry.
    /// The adapter must call this only after its own requested media/control
    /// operation finishes, within the documented Android callback deadline.
    pub fn acknowledge(
        &mut self,
        env: &Env<'_>,
        session: &mut AppCallSession,
        accepted: bool,
    ) -> Result<Completion, VoipHandshakeError> {
        if self.attempted {
            return Err(VoipHandshakeError::AlreadyAttempted);
        }
        if session.pending() != Some(self.pending) || self.pending.origin() != CallOrigin::Platform
        {
            return Err(VoipHandshakeError::WrongTransaction);
        }
        #[cfg(target_os = "android")]
        if let Some(err) = budget_failure(self.budget.as_ref()) {
            session.expire(self.pending.id())?;
            self.attempted = true;
            return Err(err);
        }
        let consumer = self.consumer.local(env)?;
        let boxed = boolean(env, accepted)?;
        let class = env.find_class(c"java/util/function/Consumer")?;
        let id = method_id(
            env,
            &class,
            c"accept",
            c"(Ljava/lang/Object;)V",
            "VoIP callback acknowledgement",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue {
            object: boxed.ptr.as_ptr(),
        }];
        #[cfg(target_os = "android")]
        if let Some(err) = budget_failure(self.budget.as_ref()) {
            session.expire(self.pending.id())?;
            self.attempted = true;
            return Err(err);
        }
        // Treat the native invocation as irrevocable. An exception can occur
        // after dispatch; never repeat or optimistically mark success.
        self.attempted = true;
        unsafe {
            call(
                env.ptr.as_ptr(),
                consumer.as_raw(),
                id.as_ptr(),
                args.as_ptr(),
            );
        }
        match env.exception_pending() {
            Ok(false) => Ok(session.complete(self.pending.id(), accepted)?),
            Ok(true) => {
                session.expire(self.pending.id())?;
                Err(Error::PendingException.into())
            }
            Err(error) => {
                session.expire(self.pending.id())?;
                Err(error.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ack_budget_validates_transaction_and_exclusive_cutoff() {
        use crate::telecom_state::CallDirection;
        let mut call = AppCallSession::new(CallDirection::Incoming).unwrap();
        call.platform_ready(true).unwrap();
        let tx = call
            .begin(CallOrigin::Platform, CallTransition::Answer)
            .unwrap();
        let start = Duration::from_secs(10);
        let budget = VoipAckBudget::from_sample(tx, start, Duration::from_secs(4)).unwrap();
        assert_eq!(budget.pending, tx);
        assert!(!budget.open_at(Duration::from_secs(9)));
        assert!(budget.open_at(start));
        assert!(budget.open_at(Duration::from_secs(14) - Duration::from_nanos(1)));
        assert!(!budget.open_at(Duration::from_secs(14)));
        for (captured, limit) in [
            (start, Duration::ZERO),
            (start, Duration::from_secs(6)),
            (Duration::MAX, Duration::from_nanos(1)),
        ] {
            assert!(matches!(
                VoipAckBudget::from_sample(tx, captured, limit),
                Err(VoipAckBudgetError::InvalidBudget)
            ));
        }
    }

    #[test]
    fn preserves_unknown_future_values_without_mapping_to_success_or_local() {
        assert_eq!(VoipDisconnectCause::from(0), VoipDisconnectCause::Unknown);
        assert_eq!(VoipDisconnectCause::from(2), VoipDisconnectCause::Local);
        assert_eq!(VoipDisconnectCause::from(3), VoipDisconnectCause::Remote);
        assert_eq!(
            VoipDisconnectCause::from(12),
            VoipDisconnectCause::CallPulled
        );
        assert_eq!(
            VoipDisconnectCause::from(13),
            VoipDisconnectCause::Unrecognized(13)
        );
        assert_eq!(
            VoipDisconnectCause::from(i32::MIN),
            VoipDisconnectCause::Unrecognized(i32::MIN)
        );
    }
}
