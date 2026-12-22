//! One-shot acknowledgement of an OS request already delivered to this
//! application's own Telecom callback. No creation or control of carrier calls.
use super::super::{Env, Error, JValue, LocalInstance, OwnedRef, Vm, VmGlobalInstance};
use super::calls::method_id;
use crate::telecom_state::{
    AppCallSession, CallOrigin, Completion, PendingTransition, TransactionError,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum VoipHandshakeError {
    WrongTransaction,
    AlreadyAttempted,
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
        write!(f, "{self:?}")
    }
}
impl std::error::Error for VoipHandshakeError {}

/// The exact Boolean Consumer tied to one pending platform-origin transition.
/// It is retained before the callback frame exits. Never auto-acknowledges on
/// Drop; the app owns its deadline and media/control decision.
pub struct VoipHandshake<'owner, 'vm> {
    consumer: VmGlobalInstance<'owner, 'vm>,
    pending: PendingTransition,
    attempted: bool,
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
    /// Retain one app-owned CallControlCallback completion Consumer.
    /// # Safety
    /// consumer is the live java.util.function.Consumer<Boolean> supplied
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
