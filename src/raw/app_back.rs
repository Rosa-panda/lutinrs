//! Exact app-window Back registration through the public Android dispatcher.
use super::{calls::{method_id, object_no_args}, MainThread};
use super::super::{Env, Error, JValue, LocalClass, LocalInstance, Vm, VmGlobalInstance, VmWeakInstance};
use core::{ffi::c_void, marker::PhantomData, ptr::{addr_of, NonNull}};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppBackError {
    Bridge(Error),
    WindowRetired,
    WrongCallbackClass,
    RegistrationAlreadyUsed,
}
impl From<Error> for AppBackError {
    fn from(value: Error) -> Self { Self::Bridge(value) }
}
impl core::fmt::Display for AppBackError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Bridge(error) => error.fmt(f),
            Self::WindowRetired => f.write_str("Activity or Back dispatcher is no longer live"),
            Self::WrongCallbackClass => f.write_str("expected a generated OnBackInvokedCallback class"),
            Self::RegistrationAlreadyUsed => f.write_str("app Back registration is one-shot"),
        }
    }
}
impl std::error::Error for AppBackError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Prepared,
    Active,
    Cleanup,
    Closed,
}

impl Phase {
    const fn delivers(self) -> bool {
        matches!(self, Self::Active)
    }

    const fn needs_unregister(self) -> bool {
        matches!(self, Self::Active | Self::Cleanup)
    }
}

#[cfg(test)]
#[test]
fn cleanup_blocks_delivery_while_remaining_retryable() {
    assert!(Phase::Active.delivers());
    assert!(Phase::Cleanup.needs_unregister());
    assert!(!Phase::Cleanup.delivers());
    assert!(!Phase::Prepared.delivers());
    assert!(!Phase::Closed.needs_unregister());
}


/// One Activity's exact dispatcher and one freshly allocated callback.
/// Weak handles never keep the Activity or its dispatcher alive after
/// destruction. The stateless callback itself remains strongly held.
/// Explicit close reports failures; Drop attempts cleanup on the same main
/// thread only. The retired receiver can still receive already-posted Java
/// calls, but no longer passes the Rust delivery fence.
#[must_use = "retain and explicitly close an Activity Back registration"]
pub struct AppBackRegistration<'owner, 'vm> {
    vm: &'owner Vm<'vm>,
    activity: VmWeakInstance<'owner, 'vm>,
    dispatcher: VmWeakInstance<'owner, 'vm>,
    callback: VmGlobalInstance<'owner, 'vm>,
    register: NonNull<c_void>,
    unregister: NonNull<c_void>,
    phase: Phase,
    _main: PhantomData<Rc<()>>,
}

impl MainThread<'_, '_> {
    /// Prepare one callback for a chosen app Activity. It does not register,
    /// change the manifest or consume Back. API 33 requires app-level opt-in;
    /// Android 14+ also supports per-Activity manifest overrides. A successful
    /// registration call does not override a dispatcher configured to ignore it.
    ///
    /// # Safety
    /// `activity` must be a live Activity belonging to this app and JNI
    /// frame. `listener_class` is the exact stateless class from either
    /// Rust Back DEX binding; the application keeps its native code loaded.
    pub unsafe fn prepare_app_back<'owner, 'vm>(
        &self,
        vm: &'owner Vm<'vm>,
        activity: NonNull<c_void>,
        listener_class: &LocalClass<'_, '_>,
    ) -> Result<Option<AppBackRegistration<'owner, 'vm>>, AppBackError> {
        let env = self.env();
        vm.check_env(env)?;
        if env.android_api_level()? < 33 {
            return Ok(None);
        }
        if listener_class.0.env.ptr != env.ptr {
            return Err(Error::WrongVm.into());
        }
        let class = env.find_class(c"android/app/Activity")?;
        if !unsafe { class.is_instance(activity)? } {
            return Err(Error::UnexpectedJavaType("Activity").into());
        }
        if unsafe { self.activity_is_finishing(activity)? || self.activity_is_destroyed(activity)? } {
            return Err(AppBackError::WindowRetired);
        }
        // Keep an independent local reference before promoting the Activity.
        let table = env.ready_table()?;
        let (new, delete) = unsafe {
            (
                addr_of!((*table).new_local_ref).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let new = new.ok_or(Error::MissingFunction("NewLocalRef"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        let local = unsafe { new(env.ptr.as_ptr(), activity.as_ptr()) };
        let local_activity = LocalInstance(env.owned_ref(local, delete, "Activity Back reference")?);
        let dispatcher = unsafe {
            object_no_args(env, activity, &class, c"getOnBackInvokedDispatcher",
                c"()Landroid/window/OnBackInvokedDispatcher;", "Activity.getOnBackInvokedDispatcher")
        }?;
        let listener = unsafe { listener_class.alloc_instance()? };
        let expected = env.find_class(c"android/window/OnBackInvokedCallback")?;
        if !unsafe { expected.is_instance(listener.0.ptr)? } {
            return Err(AppBackError::WrongCallbackClass);
        }
        let class = env.find_class(c"android/window/OnBackInvokedDispatcher")?;
        let register = method_id(env, &class, c"registerOnBackInvokedCallback",
            c"(ILandroid/window/OnBackInvokedCallback;)V", "registerOnBackInvokedCallback")?;
        let unregister = method_id(env, &class, c"unregisterOnBackInvokedCallback",
            c"(Landroid/window/OnBackInvokedCallback;)V", "unregisterOnBackInvokedCallback")?;
        Ok(Some(AppBackRegistration {
            vm,
            activity: vm.keep_weak_instance(&local_activity)?,
            dispatcher: vm.keep_weak_instance(&LocalInstance(dispatcher))?,
            callback: vm.keep_instance(&listener)?,
            register,
            unregister,
            phase: Phase::Prepared,
            _main: PhantomData,
        }))
    }
}

impl AppBackRegistration<'_, '_> {
    /// Explicitly consume future committed Back events in this Activity at
    /// PRIORITY_DEFAULT. Each registration is activated at most once.
    pub fn activate(&mut self, main: &MainThread<'_, '_>) -> Result<(), AppBackError> {
        if self.phase != Phase::Prepared {
            return Err(AppBackError::RegistrationAlreadyUsed);
        }
        let env = main.env();
        self.vm.check_env(env)?;
        let activity = self.activity.local(env)?.ok_or(AppBackError::WindowRetired)?;
        if unsafe {
            main.activity_is_finishing(activity.0.ptr)?
                || main.activity_is_destroyed(activity.0.ptr)?
        } {
            return Err(AppBackError::WindowRetired);
        }
        // If Java throws after mutating framework state, retain the exact
        // callback for explicit cleanup, but never admit its delivery.
        self.phase = Phase::Cleanup;
        self.call(env, true)?;
        self.phase = Phase::Active;
        Ok(())
    }

    /// Check a callback before touching app state. False means this exact
    /// receiver is not currently registered with this live Activity.
    ///
    /// # Safety
    /// `receiver` is a live JNI object in the callback frame.
    pub unsafe fn accepts(
        &self,
        main: &MainThread<'_, '_>,
        receiver: NonNull<c_void>,
    ) -> Result<bool, AppBackError> {
        if !self.phase.delivers() {
            return Ok(false);
        }
        let env = main.env();
        self.vm.check_env(env)?;
        let expected = self.callback.local(env)?;
        if !unsafe { env.is_same_object(expected.0.ptr, receiver)? } {
            return Ok(false);
        }
        let Some(activity) = self.activity.local(env)? else { return Ok(false) };
        Ok(!unsafe {
            main.activity_is_finishing(activity.0.ptr)?
                || main.activity_is_destroyed(activity.0.ptr)?
        })
    }

    /// Retire local delivery first, then unregister the exact callback.
    /// On a framework exception cleanup can be retried; delivery stays off.
    pub fn close(&mut self, main: &MainThread<'_, '_>) -> Result<(), AppBackError> {
        self.close_on(main.env())
    }

    fn close_on(&mut self, env: &Env<'_>) -> Result<(), AppBackError> {
        self.vm.check_env(env)?;
        if self.phase.needs_unregister() {
            self.phase = Phase::Cleanup;
            self.call(env, false)?;
        }
        self.phase = Phase::Closed;
        Ok(())
    }

    fn call(&self, env: &Env<'_>, register: bool) -> Result<(), AppBackError> {
        // Do not pretend unregister completed if the VM could not give us
        // the dispatcher. Cleanup stays fenced and close reports retirement.
        let dispatcher = self.dispatcher.local(env)?.ok_or(AppBackError::WindowRetired)?;
        let callback = self.callback.local(env)?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let register_args = [JValue { int: 0 }, JValue { object: callback.as_raw() }];
        let unregister_args = [JValue { object: callback.as_raw() }];
        let (id, args) = if register {
            (self.register, register_args.as_ptr())
        } else {
            (self.unregister, unregister_args.as_ptr())
        };
        // SAFETY: IDs use the exact dispatcher descriptors and argument
        // arrays, and the two local references stay live through the call.
        unsafe { call(env.ptr.as_ptr(), dispatcher.as_raw(), id.as_ptr(), args) };
        if env.exception_pending()? {
            return Err(Error::PendingException.into());
        }
        Ok(())
    }
}

impl Drop for AppBackRegistration<'_, '_> {
    fn drop(&mut self) {
        if self.phase.needs_unregister() {
            self.phase = Phase::Cleanup;
            let vm = self.vm;
            let _ = vm.with_current_env(|env| {
                let _ = env.with_preserved_drop_exception(|| {
                    if env.android_main_thread().is_ok_and(|value| value.is_some()) {
                        let _ = self.close_on(env);
                    }
                });
            });
        }
    }
}
