//! Scoped Android main Looper Handler for app-owned UI callback scheduling.
use super::super::{Env, Error, JValue, LocalInstance, Vm, VmGlobalInstance};
use super::calls::method_id;
use core::{ptr::addr_of, time::Duration};

/// Old name of [`Handler`].
#[deprecated(note = "renamed to Handler")]
pub type AppMainHandler<'env, 'thread> = Handler<'env, 'thread>;

/// A Handler bound explicitly to Android's main Looper. Queued callbacks
/// belong to this specific Handler object; dropping a reference is not
/// cancellation. The app controls its Activity lifecycle.
#[doc(alias = "android.os.Handler")]
#[doc(alias = "AppMainHandler")]
pub struct Handler<'env, 'thread>(LocalInstance<'env, 'thread>);
pub struct RetainedMainHandler<'owner, 'vm>(VmGlobalInstance<'owner, 'vm>);

impl<'thread> Env<'thread> {
    /// Create a Handler explicitly bound to the app's main Looper. Can
    /// be called from an attached app worker; does not start a thread,
    /// service, repeating task or process.
    pub fn app_main_handler(&self) -> Result<Handler<'_, 'thread>, Error> {
        let looper = self.find_class(c"android/os/Looper")?;
        let handler = self.find_class(c"android/os/Handler")?;
        let ctor = method_id(
            self,
            &handler,
            c"<init>",
            c"(Landroid/os/Looper;)V",
            "Handler constructor",
        )?;
        let table = self.ready_table()?;
        let (get, call, new, delete) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_object_method_a).read(),
                addr_of!((*table).new_object_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact static public Looper getter.
        let id = unsafe {
            get(
                self.ptr.as_ptr(),
                looper.0.ptr.as_ptr(),
                c"getMainLooper".as_ptr(),
                c"()Landroid/os/Looper;".as_ptr(),
            )
        };
        let id = self.checked_pointer(id, "Looper.getMainLooper")?;
        let main = self.owned_ref(
            unsafe {
                call(
                    self.ptr.as_ptr(),
                    looper.0.ptr.as_ptr(),
                    id.as_ptr(),
                    core::ptr::null(),
                )
            },
            delete,
            "Looper.getMainLooper",
        )?;
        let args = [JValue {
            object: main.ptr.as_ptr(),
        }];
        // SAFETY: exact Handler(Looper) constructor.
        let value = self.owned_ref(
            unsafe {
                new(
                    self.ptr.as_ptr(),
                    handler.0.ptr.as_ptr(),
                    ctor.as_ptr(),
                    args.as_ptr(),
                )
            },
            delete,
            "Handler constructor",
        )?;
        Ok(Handler(LocalInstance(value)))
    }
}
impl Handler<'_, '_> {
    #[cfg_attr(not(feature = "audio"), allow(dead_code))]
    pub(super) fn as_raw(&self) -> *mut core::ffi::c_void {
        self.0.as_raw()
    }
    /// Keep the same Handler across separate attached JNI frames.
    pub fn retain<'owner, 'vm>(
        &self,
        vm: &'owner Vm<'vm>,
    ) -> Result<RetainedMainHandler<'owner, 'vm>, Error> {
        vm.keep_instance(&self.0).map(RetainedMainHandler)
    }
    /// Enqueue a single app-owned Runnable on the Android main Looper.
    /// Android's boolean response means queued, not already executed.
    /// # Safety
    /// runnable must implement java.lang.Runnable and be usable in the
    /// current JNI frame; app is responsible for its owner lifecycle.
    pub unsafe fn post(&self, runnable: &LocalInstance<'_, '_>) -> Result<bool, Error> {
        // SAFETY: caller guarantees Runnable's exact interface.
        unsafe { self.enqueue(runnable, None) }
    }
    /// Enqueue a single delayed callback based on Android uptime.
    /// Does not wake the device or guarantee execution after process exit.
    /// # Safety
    /// runnable must implement java.lang.Runnable and be valid here.
    pub unsafe fn post_delayed(
        &self,
        runnable: &LocalInstance<'_, '_>,
        delay: Duration,
    ) -> Result<bool, Error> {
        let delay = i64::try_from(delay.as_millis()).map_err(|_| Error::InvalidCallbackDelay)?;
        // SAFETY: caller guarantees Runnable's exact interface.
        unsafe { self.enqueue(runnable, Some(delay)) }
    }
    unsafe fn enqueue(
        &self,
        runnable: &LocalInstance<'_, '_>,
        delay: Option<i64>,
    ) -> Result<bool, Error> {
        let env = self.0 .0.env;
        if runnable.0.env.ptr != env.ptr {
            return Err(Error::WrongVm);
        }
        let class = env.find_class(c"android/os/Handler")?;
        let (name, signature) = match delay {
            Some(_) => (c"postDelayed", c"(Ljava/lang/Runnable;J)Z"),
            None => (c"post", c"(Ljava/lang/Runnable;)Z"),
        };
        let id = method_id(env, &class, name, signature, "Handler enqueue")?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [
            JValue {
                object: runnable.as_raw(),
            },
            JValue {
                long: delay.unwrap_or(0),
            },
        ];
        // SAFETY: caller guarantees matching Runnable; method consumes only
        // the declared parameters (one for post, two for postDelayed).
        let queued = unsafe {
            call(
                env.ptr.as_ptr(),
                self.0 .0.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        } != 0;
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(queued)
        }
    }
    /// Remove this exact Runnable's pending callbacks from this Handler.
    /// Running callbacks are not interrupted; other handlers are untouched.
    /// # Safety
    /// runnable is a live matching Runnable in this JNI environment.
    pub unsafe fn remove(&self, runnable: &LocalInstance<'_, '_>) -> Result<(), Error> {
        let env = self.0 .0.env;
        if runnable.0.env.ptr != env.ptr {
            return Err(Error::WrongVm);
        }
        let class = env.find_class(c"android/os/Handler")?;
        let id = method_id(
            env,
            &class,
            c"removeCallbacks",
            c"(Ljava/lang/Runnable;)V",
            "Handler.removeCallbacks",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue {
            object: runnable.as_raw(),
        }];
        // SAFETY: exact descriptor and matching live Runnable.
        unsafe {
            call(
                env.ptr.as_ptr(),
                self.0 .0.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
}
impl RetainedMainHandler<'_, '_> {
    pub fn local<'env, 'thread>(
        &self,
        env: &'env Env<'thread>,
    ) -> Result<Handler<'env, 'thread>, Error> {
        self.0.local(env).map(Handler)
    }
    /// Release retained reference; does not remove pending callbacks.
    pub fn close(self) -> Result<(), Error> {
        self.0.close()
    }
}
