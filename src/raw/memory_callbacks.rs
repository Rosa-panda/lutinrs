//! Owned subscription to this Application's public ComponentCallbacks2.
use super::super::{Env, Error, JValue, LocalInstance, Vm, VmGlobalInstance};
use super::{
    calls::{method_id, object_no_args},
    MainThread,
};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

/// Raw Android trim signal. The platform may add levels. Low running
/// levels and background levels are different series; this is not a
/// global severity score or a measurement of reclaimed bytes.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[repr(transparent)]
pub struct AppTrimSignal(i32);

impl AppTrimSignal {
    pub const fn from_raw(level: i32) -> Self {
        Self(level)
    }

    pub const fn raw(self) -> i32 {
        self.0
    }

    /// Background-series threshold; does not classify old running levels.
    pub const fn ui_no_longer_visible_or_higher(self) -> bool {
        self.0 >= 20
    }

    pub const fn background_or_higher(self) -> bool {
        self.0 >= 40
    }
}

#[must_use = "retain and explicitly close the exact registration"]
pub enum AppTrimRegistration<'owner, 'vm> {
    Registered(AppTrimSubscription<'owner, 'vm>),
    WrongCallbackType,
    Uncertain {
        subscription: AppTrimSubscription<'owner, 'vm>,
        error: Error,
    },
}

#[derive(Debug)]
pub enum AppTrimClose {
    Unregistered,
    AlreadyAttempted,
    Uncertain(Error),
}

/// Call unregister explicitly, then retire the callback generation before
/// releasing state. Dropping JNI handles cannot unregister the listener
/// retained by Android. An already queued event is not a close barrier.
#[must_use = "call unregister on the Android main thread"]
pub struct AppTrimSubscription<'owner, 'vm> {
    application: VmGlobalInstance<'owner, 'vm>,
    callback: VmGlobalInstance<'owner, 'vm>,
    attempted_close: bool,
}

const APPLICATION: &CStr = c"android/app/Application";
const TRIM_CALLBACK: &CStr = c"android/content/ComponentCallbacks2";

impl<'vm> Vm<'vm> {
    /// Register a fresh ComponentCallbacks2 instance on the app's exact
    /// Application object, not the short-lived Activity context.
    ///
    /// # Safety
    /// context must be a live app-owned Android Context in this JNI frame
    /// or a strong global in the same VM. callback must be a fresh,
    /// initialized app-owned instance. Publish its receiver state before
    /// this call and do not reenter a held Rust mutable borrow from JNI.
    pub unsafe fn register_app_trim_callbacks<'owner>(
        &'owner self,
        main: &MainThread<'_, '_>,
        context: NonNull<c_void>,
        callback: &LocalInstance<'_, '_>,
    ) -> Result<AppTrimRegistration<'owner, 'vm>, Error> {
        let env = main.env();
        self.check_env(env)?;
        let callback_class = env.find_class(TRIM_CALLBACK)?;
        if !unsafe { callback_class.is_instance(callback.0.ptr) }? {
            return Ok(AppTrimRegistration::WrongCallbackType);
        }
        let context_class = env.find_class(c"android/content/Context")?;
        if !unsafe { context_class.is_instance(context) }? {
            return Err(Error::UnexpectedJavaType("Context"));
        }
        let application = unsafe {
            object_no_args(
                env,
                context,
                &context_class,
                c"getApplicationContext",
                c"()Landroid/content/Context;",
                "Context.getApplicationContext",
            )
        }?;
        let application = LocalInstance(application);
        if !unsafe { env.find_class(APPLICATION)?.is_instance(application.0.ptr) }? {
            return Err(Error::UnexpectedJavaType("Application"));
        }
        let call = callback_action(env, c"registerComponentCallbacks")?;
        let subscription = AppTrimSubscription {
            application: self.keep_instance(&application)?,
            callback: self.keep_instance(callback)?,
            attempted_close: false,
        };
        Ok(
            match unsafe { dispatch(env, call, application.0.ptr, callback.0.ptr) } {
                Ok(()) => AppTrimRegistration::Registered(subscription),
                Err(error) => AppTrimRegistration::Uncertain {
                    subscription,
                    error,
                },
            },
        )
    }
}

impl AppTrimSubscription<'_, '_> {
    /// Use the exact Application and callback supplied to registration.
    /// A failure before dispatch may be retried; after dispatch, the
    /// preserved JNI exception makes the closure result uncertain.
    pub fn unregister(&mut self, main: &MainThread<'_, '_>) -> Result<AppTrimClose, Error> {
        if self.attempted_close {
            return Ok(AppTrimClose::AlreadyAttempted);
        }
        let env = main.env();
        let application = self.application.local(env)?;
        let callback = self.callback.local(env)?;
        let call = callback_action(env, c"unregisterComponentCallbacks")?;
        self.attempted_close = true;
        Ok(
            match unsafe { dispatch(env, call, application.0.ptr, callback.0.ptr) } {
                Ok(()) => AppTrimClose::Unregistered,
                Err(error) => AppTrimClose::Uncertain(error),
            },
        )
    }
}

type CallbackAction = (super::super::CallVoidMethodAFn, NonNull<c_void>);

fn callback_action(env: &Env<'_>, name: &'static CStr) -> Result<CallbackAction, Error> {
    let app = env.find_class(APPLICATION)?;
    let method = method_id(
        env,
        &app,
        name,
        c"(Landroid/content/ComponentCallbacks;)V",
        "Application ComponentCallbacks method",
    )?;
    let table = env.ready_table()?;
    let run = unsafe { addr_of!((*table).call_void_method_a).read() }
        .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
    Ok((run, method))
}

unsafe fn dispatch(
    env: &Env<'_>,
    (run, method): CallbackAction,
    application: NonNull<c_void>,
    callback: NonNull<c_void>,
) -> Result<(), Error> {
    let args = [JValue {
        object: callback.as_ptr(),
    }];
    // SAFETY: resolved public method and checked strong references.
    unsafe {
        run(
            env.ptr.as_ptr(),
            application.as_ptr(),
            method.as_ptr(),
            args.as_ptr(),
        )
    };
    if env.exception_pending()? {
        Err(Error::PendingException)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::AppTrimSignal;

    #[test]
    fn future_background_levels_do_not_get_collapsed_and_old_running_levels_are_distinct() {
        for level in [-1, 5, 10, 15, 19] {
            let input = AppTrimSignal::from_raw(level);
            assert_eq!(input.raw(), level);
            assert!(!input.ui_no_longer_visible_or_higher());
            assert!(!input.background_or_higher());
        }
        assert!(AppTrimSignal::from_raw(20).ui_no_longer_visible_or_higher());
        assert!(!AppTrimSignal::from_raw(39).background_or_higher());
        for level in [40, 60, 80, 120] {
            let input = AppTrimSignal::from_raw(level);
            assert_eq!(input.raw(), level);
            assert!(input.background_or_higher());
        }
    }
}
