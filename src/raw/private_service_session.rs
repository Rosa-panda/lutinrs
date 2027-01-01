//! Direct JNI to one enabled, non-exported Service in this app's package.
use super::super::{Error, JValue, LocalInstance, Vm, VmGlobalInstance};
use super::{
    calls::{copy_string, method_id, object_no_args},
    voip_control::retain_object,
    MainThread, PrivateServiceResolution,
};
use crate::service_binding::{
    PrivateServiceBinding, PrivateServiceBindingId, PrivateServiceBindingState,
    PrivateServiceEvent, PrivateServiceStateError, PrivateServiceSubmission,
};
use core::{
    cell::{Cell, RefCell},
    ffi::c_void,
    marker::PhantomData,
    ptr::{addr_of, NonNull},
};
use std::rc::Rc;

#[derive(Debug)]
#[non_exhaustive]
pub enum PrivateServiceSessionError {
    Resolution(PrivateServiceResolution),
    WrongCallback,
    MissingConnectedBinder,
    AlreadySubmitted,
    UnbindNotPending,
    Jni(Error),
    State(PrivateServiceStateError),
}
impl From<Error> for PrivateServiceSessionError {
    fn from(error: Error) -> Self {
        Self::Jni(error)
    }
}
impl From<PrivateServiceStateError> for PrivateServiceSessionError {
    fn from(error: PrivateServiceStateError) -> Self {
        Self::State(error)
    }
}
impl core::fmt::Display for PrivateServiceSessionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Resolution(resolution) => write!(f, "The service is not ready to bind ({resolution:?}); declare it in this app's manifest as a non-exported service"),
            Self::WrongCallback => f.write_str("This connection callback belongs to another binding; pass the callback this session created"),
            Self::MissingConnectedBinder => f.write_str("The service is not connected yet; wait for onServiceConnected"),
            Self::AlreadySubmitted => f.write_str("This session already issued its first call; use the connected binder instead"),
            Self::UnbindNotPending => f.write_str("Unbind was not started on this session; call unbind first"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
            Self::State(error) => core::fmt::Display::fmt(error, f),
        }
    }
}
impl std::error::Error for PrivateServiceSessionError {}

/// Main-thread JNI owner of the exact app Context and ServiceConnection pair.
///
/// Once submitted, explicitly unbind even if Android returned false. Drop
/// only releases global references. It does not call Java, clear an exception,
/// or imply a release. Pass a fresh app-owned connection for this one attempt.
#[must_use = "keep the session until one explicit Android unbind attempt"]
pub struct PrivateServiceSession<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    context: VmGlobalInstance<'owner, 'vm>,
    intent: VmGlobalInstance<'owner, 'vm>,
    connection: VmGlobalInstance<'owner, 'vm>,
    binder: RefCell<Option<VmGlobalInstance<'owner, 'vm>>>,
    package: String,
    class: String,
    initial_call_issued: Cell<bool>,
    state: RefCell<PrivateServiceBinding>,
    _thread: PhantomData<Rc<()>>,
}

impl MainThread<'_, '_> {
    /// Prepare a single ordinary bindService attempt on Android's main thread.
    /// No startService, foreground service, external targeting, or special
    /// bind flags are used. Actual submit and unbind are separate operations.
    ///
    /// # Safety
    /// Context and ServiceConnection are live same-VM references in this frame.
    /// Use an app-owned Context and a fresh Connection not registered elsewhere.
    pub unsafe fn prepare_private_service_session<'owner, 'vm>(
        &self,
        vm: &'owner Vm<'vm>,
        context: NonNull<c_void>,
        target: &str,
        connection: NonNull<c_void>,
    ) -> Result<PrivateServiceSession<'owner, 'vm>, PrivateServiceSessionError> {
        let env = self.env();
        if env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        vm.check_env(env)?;
        let connection_class = env.find_class(c"android/content/ServiceConnection")?;
        if !unsafe { connection_class.is_instance(connection)? } {
            return Err(Error::UnexpectedJavaType("ServiceConnection").into());
        }
        let preflight = unsafe { env.resolve_private_service(context, target) }?;
        if preflight != PrivateServiceResolution::Ready {
            return Err(PrivateServiceSessionError::Resolution(preflight));
        }
        let package = unsafe { env.app_package_name(context) }?;
        let intent = unsafe { env.app_intent(context, target) }?;
        Ok(PrivateServiceSession {
            vm,
            context: unsafe { retain_object(env, vm, context)? },
            intent: unsafe { retain_object(env, vm, intent.intent_ptr())? },
            connection: unsafe { retain_object(env, vm, connection)? },
            binder: RefCell::new(None),
            package,
            class: target.to_owned(),
            initial_call_issued: Cell::new(false),
            state: RefCell::new(PrivateServiceBinding::begin()?),
            _thread: PhantomData,
        })
    }
}

impl PrivateServiceSession<'_, '_> {
    pub fn id(&self) -> PrivateServiceBindingId {
        self.state.borrow().id()
    }
    pub fn state(&self) -> PrivateServiceBindingState {
        self.state.borrow().state()
    }

    /// Submit exactly once. True means a request was accepted, not connected.
    /// False still requires one unbind. A thrown Java exception remains pending;
    /// the Rust attempt records uncertainty so it may be cleaned up later.
    pub fn submit(&self, main: &MainThread<'_, '_>) -> Result<bool, PrivateServiceSessionError> {
        let env = main.env();
        if env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        self.vm.check_env(env)?;
        if self.initial_call_issued.get() {
            return Err(PrivateServiceSessionError::AlreadySubmitted);
        }
        let context = self.context.local(env)?;
        let intent = self.intent.local(env)?;
        let connection = self.connection.local(env)?;
        let class = env.find_class(c"android/content/Context")?;
        let id = method_id(
            env,
            &class,
            c"bindService",
            c"(Landroid/content/Intent;Landroid/content/ServiceConnection;I)Z",
            "private Service bindService",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        const BIND_AUTO_CREATE: i32 = 1;
        let args = [
            JValue {
                object: intent.as_raw(),
            },
            JValue {
                object: connection.as_raw(),
            },
            JValue {
                int: BIND_AUTO_CREATE,
            },
        ];
        self.initial_call_issued.set(true);
        // No mutable Rust state borrow survives Java dispatch.
        let accepted = unsafe {
            call(
                env.ptr.as_ptr(),
                context.as_raw(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        let outcome = match env.exception_pending() {
            Ok(false) => Ok(accepted != 0),
            Ok(true) => Err(Error::PendingException),
            Err(error) => Err(error),
        };
        self.state.borrow_mut().submitted(match outcome {
            Ok(true) => PrivateServiceSubmission::Accepted,
            Ok(false) => PrivateServiceSubmission::ReturnedFalse,
            Err(_) => PrivateServiceSubmission::Indeterminate,
        })?;
        if matches!(outcome, Ok(false)) {
            // An early callback cannot leave a usable Binder on a false return.
            // For a Java exception, defer ref cleanup until explicit unbind or Drop.
            drop(self.binder.replace(None));
        }
        outcome.map_err(Into::into)
    }

    /// Lend one local handle for this app-private service's observed Binder.
    /// There is no automatic Binder transaction, peer discovery or liveness
    /// guarantee. A disconnect retires this session's reference; it does not
    /// revoke independent Java references the app may already hold.
    ///
    /// The Rust state is not borrowed while the caller uses the handle. This
    /// method makes no Binder available until accepted submission and connection.
    pub fn with_connected_binder<T>(
        &self,
        main: &MainThread<'_, '_>,
        use_binder: impl FnOnce(&LocalInstance<'_, '_>) -> T,
    ) -> Result<Option<T>, PrivateServiceSessionError> {
        let env = main.env();
        if env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        self.vm.check_env(env)?;
        if self.state() != PrivateServiceBindingState::Connected {
            return Ok(None);
        }
        let binder = self
            .binder
            .borrow()
            .as_ref()
            .ok_or(PrivateServiceSessionError::MissingConnectedBinder)?
            .local(env)?;
        Ok(Some(use_binder(&binder)))
    }

    /// Record a callback from this exact connection and exact ComponentName.
    /// When accepted, retain only the supplied Binder of a connected event.
    /// Disconnect and terminal events retire the session's Binder reference.
    ///
    /// # Safety
    /// The references are live references supplied by the app's actual
    /// ServiceConnection callback on the Android main thread.
    pub unsafe fn observe(
        &self,
        main: &MainThread<'_, '_>,
        connection: NonNull<c_void>,
        component: NonNull<c_void>,
        event: PrivateServiceEvent,
        binder: Option<NonNull<c_void>>,
    ) -> Result<bool, PrivateServiceSessionError> {
        let env = main.env();
        if env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        self.vm.check_env(env)?;
        let exact = self.connection.local(env)?;
        if !unsafe { env.is_same_object(exact.0.ptr, connection)? } {
            return Err(PrivateServiceSessionError::WrongCallback);
        }
        let component_class = env.find_class(c"android/content/ComponentName")?;
        if !unsafe { component_class.is_instance(component)? } {
            return Err(PrivateServiceSessionError::WrongCallback);
        }
        for (getter, expected) in [
            (c"getPackageName", &self.package),
            (c"getClassName", &self.class),
        ] {
            let actual = unsafe {
                object_no_args(
                    env,
                    component,
                    &component_class,
                    getter,
                    c"()Ljava/lang/String;",
                    "private Service callback identity",
                )?
            };
            if copy_string(actual)? != *expected {
                return Err(PrivateServiceSessionError::WrongCallback);
            }
        }
        use PrivateServiceBindingState::{Connected, Disconnected, Submitting, Waiting};
        if !matches!(
            self.state(),
            Submitting | Waiting | Connected | Disconnected
        ) {
            return Ok(false);
        }
        let next = match (event, binder) {
            (PrivateServiceEvent::Connected, Some(value)) => {
                let binder_class = env.find_class(c"android/os/IBinder")?;
                if !unsafe { binder_class.is_instance(value)? } {
                    return Err(PrivateServiceSessionError::WrongCallback);
                }
                // SAFETY: binding identity, component, and actual Binder type checked.
                Some(unsafe { retain_object(env, self.vm, value)? })
            }
            (PrivateServiceEvent::Connected, None) | (_, Some(_)) => {
                return Err(PrivateServiceSessionError::WrongCallback);
            }
            _ => None,
        };
        let binding = self.id();
        let accepted = self.state.borrow_mut().observe(binding, event);
        if accepted {
            drop(self.binder.replace(next));
        }
        Ok(accepted)
    }

    /// Unbind once on the same Context and ServiceConnection. If Java
    /// throws, preserve its exception and retire the attempt as uncertain.
    /// Never retries automatically or calls unbind with an exception pending.
    pub fn unbind(&self, main: &MainThread<'_, '_>) -> Result<(), PrivateServiceSessionError> {
        let env = main.env();
        if env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        self.vm.check_env(env)?;
        let context = self.context.local(env)?;
        let connection = self.connection.local(env)?;
        let class = env.find_class(c"android/content/Context")?;
        let id = method_id(
            env,
            &class,
            c"unbindService",
            c"(Landroid/content/ServiceConnection;)V",
            "private Service unbindService",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue {
            object: connection.as_raw(),
        }];
        let ticket = self
            .state
            .borrow_mut()
            .begin_unbind()
            .ok_or(PrivateServiceSessionError::UnbindNotPending)?;
        drop(self.binder.replace(None));
        // No mutable Rust state borrow survives Java dispatch.
        unsafe {
            call(
                env.ptr.as_ptr(),
                context.as_raw(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        let outcome = match env.exception_pending() {
            Ok(false) => Ok(()),
            Ok(true) => Err(Error::PendingException),
            Err(error) => Err(error),
        };
        self.state
            .borrow_mut()
            .finish_unbind(&ticket, outcome.is_ok())?;
        outcome.map_err(Into::into)
    }
}
