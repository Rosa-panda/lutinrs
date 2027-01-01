//! App-private SharedPreferences callback lifetime and bounded raw keys.
use super::super::{Env, Error, JValue, LocalClass, Vm, VmGlobalInstance};
use super::{calls::{BoundedUtf16Region, method_id, string_utf16_region_into}, MainThread};
use core::{ffi::c_void, marker::PhantomData, ptr::{addr_of, NonNull}};
use std::rc::Rc;

const SOURCE: &core::ffi::CStr = c"android/content/SharedPreferences";
const LISTENER: &core::ffi::CStr = c"android/content/SharedPreferences$OnSharedPreferenceChangeListener";
const LISTENER_SIGNATURE: &core::ffi::CStr =
    c"(Landroid/content/SharedPreferences$OnSharedPreferenceChangeListener;)V";

/// Classify the exact registered event, without reading any preference value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppPreferenceChange<'scratch> {
    Unrelated,
    Cleared,
    /// A real Java String, including an empty or non-scalar UTF-16 key.
    Key(&'scratch [u16]),
    KeyTooLong { required_utf16_units: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AppPreferenceListenerError { Bridge(Error), WrongListenerClass, RegistrationAlreadyUsed }

impl From<Error> for AppPreferenceListenerError {
    fn from(value: Error) -> Self { Self::Bridge(value) }
}

impl core::fmt::Display for AppPreferenceListenerError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => error.fmt(f),
            Self::WrongListenerClass => f.write_str("expected the generated SharedPreferences change listener"),
            Self::RegistrationAlreadyUsed => f.write_str("SharedPreferences registration is one-shot"),
        }
    }
}
impl std::error::Error for AppPreferenceListenerError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase { Prepared, Active, Cleanup, Closed }

/// Holds the exact private preferences object and a strong listener;
/// Android normally stores its listener weakly. Explicitly close on the
/// main thread, then release application receiver state. An already posted
/// platform callback is not a delivery barrier; it fails the Rust gate
/// after close. Dropping an active subscription on the main thread also
/// unregisters it (best effort, preserving any pending Java exception);
/// call `close` to see errors. Drop then releases the JNI globals.
#[must_use = "retain and explicitly close this preferences listener"]
pub struct AppPreferenceSubscription<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    source: VmGlobalInstance<'owner, 'vm>,
    listener: VmGlobalInstance<'owner, 'vm>,
    register: NonNull<c_void>,
    unregister: NonNull<c_void>,
    phase: Phase,
    _main: PhantomData<Rc<()>>,
}

impl MainThread<'_, '_> {
    /// Prepare a fresh generated listener for one named MODE_PRIVATE file.
    /// No values are read or changed, and registration is still inactive.
    ///
    /// # Safety
    /// Supply a live app-owned Context and the exact listener DEX class
    /// bound by `bind_preferences_listener_class` in this frame.
    pub unsafe fn prepare_preference_listener<'owner, 'vm>(
        &self, vm: &'owner Vm<'vm>, context: NonNull<c_void>, name: &str,
        listener_class: &LocalClass<'_, '_>,
    ) -> Result<AppPreferenceSubscription<'owner, 'vm>, AppPreferenceListenerError> {
        let env = self.env();
        vm.check_env(env)?;
        if listener_class.0.env.ptr != env.ptr { return Err(Error::WrongVm.into()); }
        let context_class = env.find_class(c"android/content/Context")?;
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context").into());
        }
        // SAFETY: the validated app caller supplied its own live Context.
        let source = unsafe { env.app_preferences(context, name) }?.into_instance();
        let listener = unsafe { listener_class.alloc_instance() }?;
        if !unsafe { env.find_class(LISTENER)?.is_instance(listener.0.ptr) }? {
            return Err(AppPreferenceListenerError::WrongListenerClass);
        }
        let class = env.find_class(SOURCE)?;
        let register = method_id(env, &class, c"registerOnSharedPreferenceChangeListener",
            LISTENER_SIGNATURE, "registerOnSharedPreferenceChangeListener")?;
        let unregister = method_id(env, &class, c"unregisterOnSharedPreferenceChangeListener",
            LISTENER_SIGNATURE, "unregisterOnSharedPreferenceChangeListener")?;
        Ok(AppPreferenceSubscription {
            vm, source: vm.keep_instance(&source)?, listener: vm.keep_instance(&listener)?,
            register, unregister, phase: Phase::Prepared, _main: PhantomData,
        })
    }
}

impl AppPreferenceSubscription<'_, '_> {
    /// Register the prepared instance. Publish receiver state before doing
    /// this; an exception leaves only cleanup permitted.
    pub fn activate(&mut self, main: &MainThread<'_, '_>) -> Result<(), AppPreferenceListenerError> {
        if self.phase != Phase::Prepared { return Err(AppPreferenceListenerError::RegistrationAlreadyUsed); }
        self.phase = Phase::Cleanup;
        self.dispatch(main.env(), self.register)?;
        self.phase = Phase::Active;
        Ok(())
    }

    /// Close the local admission fence first, then unregister the exact
    /// pair. A Java failure remains pending and may be cleaned up later.
    pub fn close(&mut self, main: &MainThread<'_, '_>) -> Result<(), AppPreferenceListenerError> {
        self.vm.check_env(main.env())?;
        if matches!(self.phase, Phase::Active | Phase::Cleanup) {
            self.phase = Phase::Cleanup;
            self.dispatch(main.env(), self.unregister)?;
        }
        self.phase = Phase::Closed;
        Ok(())
    }

    fn dispatch(&self, env: &Env<'_>, method: NonNull<c_void>) -> Result<(), Error> {
        self.vm.check_env(env)?;
        let source = self.source.local(env)?;
        let listener = self.listener.local(env)?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue { object: listener.0.ptr.as_ptr() }];
        // SAFETY: exact interface method and the owned source/receiver pair.
        unsafe { call(env.ptr.as_ptr(), source.0.ptr.as_ptr(), method.as_ptr(), args.as_ptr()) };
        if env.exception_pending()? { Err(Error::PendingException) } else { Ok(()) }
    }

    /// Copy the unmodified callback key directly into caller UTF-16 scratch.
    /// No decoding or allocation, and an oversized key leaves scratch
    /// unchanged. Android delivers a null clear key only on Android 11+
    /// for compatible targets; it does not prove per-key notifications
    /// on older platforms.
    ///
    /// # Safety
    /// All non-null arguments are live JNI references in this JNI frame as
    /// supplied to the bound callback, including a String when key is Some.
    pub unsafe fn read_change<'scratch>(
        &self, main: &MainThread<'_, '_>, receiver: NonNull<c_void>, source: NonNull<c_void>,
        key: Option<NonNull<c_void>>, scratch: &'scratch mut [u16],
    ) -> Result<AppPreferenceChange<'scratch>, AppPreferenceListenerError> {
        if self.phase != Phase::Active { return Ok(AppPreferenceChange::Unrelated); }
        let env = main.env();
        self.vm.check_env(env)?;
        let actual = self.listener.local(env)?;
        if !unsafe { env.is_same_object(actual.0.ptr, receiver) }? {
            return Ok(AppPreferenceChange::Unrelated);
        }
        let actual_source = self.source.local(env)?;
        if !unsafe { env.is_same_object(actual_source.0.ptr, source) }? {
            return Ok(AppPreferenceChange::Unrelated);
        }
        let Some(key) = key else { return Ok(AppPreferenceChange::Cleared); };
        // SAFETY: the original callback key, when present, is a live String.
        match unsafe { string_utf16_region_into(env, key, scratch) }? {
            BoundedUtf16Region::Copied(units) => Ok(AppPreferenceChange::Key(units)),
            BoundedUtf16Region::TooLong(required_utf16_units) => {
                Ok(AppPreferenceChange::KeyTooLong { required_utf16_units })
            }
        }
    }
}

impl Drop for AppPreferenceSubscription<'_, '_> {
    fn drop(&mut self) {
        if !matches!(self.phase, Phase::Active | Phase::Cleanup) {
            return;
        }
        self.phase = Phase::Cleanup;
        // Without this, an active framework registration outlives the Rust
        // gate until the weakly held listener is collected, and callbacks
        // keep reaching the stateless generated listener. Same pattern as
        // AppBackRegistration: only on the main thread, never over a
        // pending application exception.
        let _ = self.vm.with_current_env(|env| {
            let _ = env.with_preserved_drop_exception(|| {
                if env.android_main_thread().is_ok_and(|main| main.is_some()) {
                    let _ = self.dispatch(env, self.unregister);
                }
            });
        });
        self.phase = Phase::Closed;
    }
}
