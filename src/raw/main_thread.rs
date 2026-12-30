//! Ordinary Activity operations that require the app's Android main thread.
use super::super::{Env, Error, JValue, LocalClass};
use super::{
    calls::{copy_string, method_id, object_no_args},
    intent::new_key,
};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

/// A thread-scoped proof that this Env is running on Android's main Looper.
/// The underlying Env is neither Send nor Sync.
pub struct MainThread<'env, 'thread> {
    env: &'env Env<'thread>,
}

/// Separate observations of one app Activity window. Focus is not
/// equivalent to resumed, visible, top-resumed, or focused-view state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActivityWindowSnapshot {
    pub window_focused: bool,
    pub finishing: bool,
    pub destroyed: bool,
    pub in_multi_window: bool,
    pub in_picture_in_picture: bool,
}

/// JNI-frame-local reader that reuses the platform method IDs. Holds
/// the public Activity class, not an Activity instance or a global cache.
pub struct ActivityWindowReader<'env, 'thread> {
    env: &'env Env<'thread>,
    class: LocalClass<'env, 'thread>,
    getters: [NonNull<c_void>; 5],
}

impl ActivityWindowReader<'_, '_> {
    /// Read each boolean sequentially on the app's main thread. This is
    /// not an atomic snapshot or a process-wide foreground signal.
    ///
    /// # Safety
    /// `activity` must be a live strong app reference valid on this
    /// thread and in the current JNI frame until the call returns.
    pub unsafe fn snapshot(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<ActivityWindowSnapshot, Error> {
        // SAFETY: caller holds a valid reference in this frame.
        if !unsafe { self.class.is_instance(activity) }? {
            return Err(Error::UnexpectedJavaType("Activity"));
        }
        let env = self.env;
        let table = env.ready_table()?;
        // SAFETY: a typed CallBooleanMethodA in the current JNI table.
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let read = |id: NonNull<c_void>| {
            // SAFETY: the retained class keeps these exact public zero-
            // argument boolean methods valid, and the receiver was checked.
            let raw = unsafe { call(env.ptr.as_ptr(), activity.as_ptr(), id.as_ptr(), core::ptr::null()) };
            if env.exception_pending()? {
                Err(Error::PendingException)
            } else {
                Ok(raw != 0)
            }
        };
        let [focus, finishing, destroyed, multi, pip] = self.getters;
        Ok(ActivityWindowSnapshot {
            window_focused: read(focus)?,
            finishing: read(finishing)?,
            destroyed: read(destroyed)?,
            in_multi_window: read(multi)?,
            in_picture_in_picture: read(pip)?,
        })
    }
}

impl<'env, 'thread> MainThread<'env, 'thread> {
    /// Resolve the five public Activity methods once for repeated reads in
    /// this JNI frame. No window flags, modes or lifecycle are changed.
    pub fn activity_window_reader(&self) -> Result<ActivityWindowReader<'env, 'thread>, Error> {
        let class = self.env.find_class(c"android/app/Activity")?;
        let id = |name, label| method_id(self.env, &class, name, c"()Z", label);
        let getters = [
            id(c"hasWindowFocus", "Activity.hasWindowFocus")?,
            id(c"isFinishing", "Activity.isFinishing")?,
            id(c"isDestroyed", "Activity.isDestroyed")?,
            id(c"isInMultiWindowMode", "Activity.isInMultiWindowMode")?,
            id(c"isInPictureInPictureMode", "Activity.isInPictureInPictureMode")?,
        ];
        // JNI method IDs do not pin the class; keep the owned local class
        // reference alive for the reader's entire lifetime.
        Ok(ActivityWindowReader { env: self.env, class, getters })
    }
}

/// Public Android ActivityInfo screen orientation constants.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestedOrientation {
    Unspecified = -1,
    Landscape = 0,
    Portrait = 1,
    User = 2,
    Behind = 3,
    Sensor = 4,
    NoSensor = 5,
    SensorLandscape = 6,
    SensorPortrait = 7,
    ReverseLandscape = 8,
    ReversePortrait = 9,
    FullSensor = 10,
    UserLandscape = 11,
    UserPortrait = 12,
    FullUser = 13,
    Locked = 14,
}

impl<'thread> Env<'thread> {
    /// Verify the current thread against the app's actual main Looper.
    /// None on other attached threads; errors remain distinct from false.
    pub fn android_main_thread(&self) -> Result<Option<MainThread<'_, 'thread>>, Error> {
        let class = self.find_class(c"android/os/Looper")?;
        let table = self.ready_table()?;
        // SAFETY: exact typed JNI slots.
        let (get, get_main, call, delete) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_object_method_a).read(),
                addr_of!((*table).call_boolean_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let get_main = get_main.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let call = call.ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: public Looper.getMainLooper() exact static descriptor.
        let id = unsafe {
            get(
                self.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                c"getMainLooper".as_ptr(),
                c"()Landroid/os/Looper;".as_ptr(),
            )
        };
        let id = self.checked_pointer(id, "Looper.getMainLooper method ID")?;
        // SAFETY: the resolved method has zero arguments.
        let looper = unsafe {
            get_main(
                self.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        let looper = self.owned_ref(looper, delete, "Looper.getMainLooper")?;
        let current = method_id(
            self,
            &class,
            c"isCurrentThread",
            c"()Z",
            "Looper.isCurrentThread",
        )?;
        // SAFETY: API 23+ method on the returned live main Looper.
        let result = unsafe {
            call(
                self.ptr.as_ptr(),
                looper.ptr.as_ptr(),
                current.as_ptr(),
                core::ptr::null(),
            )
        };
        if self.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok((result != 0).then_some(MainThread { env: self }))
        }
    }
}

#[cfg(target_os = "android")]
impl<'env, 'thread> MainThread<'env, 'thread> {
    /// Without the Looper proof, only for services Android documents as usable
    /// from any thread, such as NotificationManager. Never pass it a View.
    pub(crate) fn unchecked(env: &'env Env<'thread>) -> Self {
        Self { env }
    }
}

impl MainThread<'_, '_> {
    /// Borrow the verified thread's Env.
    pub fn env(&self) -> &Env<'_> {
        self.env
    }

    /// Read public window/mode and lifecycle booleans on Android's main
    /// thread. All are sequential observations of this exact Activity,
    /// not a global foreground signal or transition notification.
    /// No window flags, modes, visibility or lifecycle are changed.
    ///
    /// # Safety
    /// `activity` is a live strong reference for the calling app, valid
    /// in this JNI frame and on this thread through the call.
    pub unsafe fn activity_window_snapshot(
        &self, activity: NonNull<c_void>,
    ) -> Result<ActivityWindowSnapshot, Error> {
        // SAFETY: caller's app Activity reference remains live.
        unsafe { self.activity_window_reader()?.snapshot(activity) }
    }

    /// Android's finishing state for this Activity.
    /// # Safety
    /// activity is a live app-owned Activity reference usable in this frame.
    pub unsafe fn activity_is_finishing(&self, activity: NonNull<c_void>) -> Result<bool, Error> {
        // SAFETY: supplied live Activity and exact method.
        unsafe { self.activity_bool(activity, c"isFinishing", c"()Z", &[]) }
    }

    /// Android's destroyed state for this still-live Java Activity object.
    /// # Safety
    /// activity is a live app-owned Activity reference usable in this frame,
    /// even if Android has already destroyed its native Activity resources.
    pub unsafe fn activity_is_destroyed(&self, activity: NonNull<c_void>) -> Result<bool, Error> {
        // SAFETY: supplied live Activity and exact method.
        unsafe { self.activity_bool(activity, c"isDestroyed", c"()Z", &[]) }
    }

    /// Get the Activity title as plain text. Styled spans are not retained.
    /// # Safety
    /// activity is a live app-owned Activity reference usable in this frame.
    pub unsafe fn activity_title(
        &self,
        activity: NonNull<c_void>,
    ) -> Result<Option<String>, Error> {
        let env = self.env;
        let class = env.find_class(c"android/app/Activity")?;
        // SAFETY: exact optional CharSequence return from live Activity.
        let title = match unsafe {
            object_no_args(
                env,
                activity,
                &class,
                c"getTitle",
                c"()Ljava/lang/CharSequence;",
                "Activity.getTitle",
            )
        } {
            Ok(title) => title,
            Err(Error::NullResult(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let object = env.find_class(c"java/lang/Object")?;
        // SAFETY: returned CharSequence is a Java Object with virtual toString().
        let text = unsafe {
            object_no_args(
                env,
                title.ptr,
                &object,
                c"toString",
                c"()Ljava/lang/String;",
                "CharSequence.toString",
            )
        }?;
        copy_string(text).map(Some)
    }

    /// Set the current Activity's plain title with exact UTF-16 conversion.
    /// # Safety
    /// activity must be a currently usable, live, app-owned Activity reference.
    pub unsafe fn set_activity_title(
        &self,
        activity: NonNull<c_void>,
        title: &str,
    ) -> Result<(), Error> {
        let value = new_key(self.env, title)?;
        let args = [JValue {
            object: value.ptr.as_ptr(),
        }];
        // SAFETY: String implements CharSequence, exact Activity signature.
        unsafe { self.activity_void(activity, c"setTitle", c"(Ljava/lang/CharSequence;)V", &args) }
    }

    /// Request that Android finish this Activity. Delivery and teardown are
    /// asynchronous; the object must not be assumed destroyed on return.
    /// # Safety
    /// activity must be a currently usable, live, app-owned Activity reference.
    pub unsafe fn finish_activity(&self, activity: NonNull<c_void>) -> Result<(), Error> {
        // SAFETY: caller supplies the live Activity and exact void signature.
        unsafe { self.activity_void(activity, c"finish", c"()V", &[]) }
    }

    /// Ask Android to move this app's Activity task to the background.
    /// The boolean is Android's result, not a guarantee of future visibility.
    /// # Safety
    /// activity must be a currently usable, live, app-owned Activity reference.
    pub unsafe fn move_activity_task_to_back(
        &self,
        activity: NonNull<c_void>,
        non_root: bool,
    ) -> Result<bool, Error> {
        let args = [JValue {
            boolean: u8::from(non_root),
        }];
        // SAFETY: exact boolean signature on the caller's own Activity.
        unsafe { self.activity_bool(activity, c"moveTaskToBack", c"(Z)Z", &args) }
    }

    /// Make this Activity translucent or opaque. Android keeps whatever is
    /// behind a translucent Activity started and visible. API 30; earlier
    /// versions return false.
    /// # Safety
    /// activity must be a currently usable, live, app-owned Activity reference.
    pub unsafe fn set_activity_translucent(
        &self,
        activity: NonNull<c_void>,
        translucent: bool,
    ) -> Result<bool, Error> {
        if self.env.android_api_level()? < 30 {
            return Ok(false);
        }
        let args = [JValue {
            boolean: u8::from(translucent),
        }];
        // SAFETY: exact boolean signature on the caller's own Activity.
        unsafe { self.activity_bool(activity, c"setTranslucent", c"(Z)Z", &args) }
    }

    /// Return the current requested orientation constant (including unknown
    /// future constants). This is not the measured screen orientation.
    /// # Safety
    /// activity is a live app-owned Activity reference usable in this frame.
    pub unsafe fn requested_orientation(&self, activity: NonNull<c_void>) -> Result<i32, Error> {
        let env = self.env;
        let class = env.find_class(c"android/app/Activity")?;
        let id = method_id(
            env,
            &class,
            c"getRequestedOrientation",
            c"()I",
            "Activity.getRequestedOrientation",
        )?;
        let table = env.ready_table()?;
        // SAFETY: exact CallIntMethodA slot.
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        // SAFETY: exact no-arg int method.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(result)
        }
    }

    /// Request a known Activity orientation constant. Android may recreate the
    /// Activity; do not retain Activity references solely because this returned.
    /// # Safety
    /// activity must be a currently usable, live, app-owned Activity reference.
    pub unsafe fn set_requested_orientation(
        &self,
        activity: NonNull<c_void>,
        orientation: RequestedOrientation,
    ) -> Result<(), Error> {
        let args = [JValue {
            int: orientation as i32,
        }];
        // SAFETY: exact Activity int setter.
        unsafe { self.activity_void(activity, c"setRequestedOrientation", c"(I)V", &args) }
    }

    unsafe fn activity_bool(
        &self,
        activity: NonNull<c_void>,
        name: &CStr,
        signature: &CStr,
        args: &[JValue],
    ) -> Result<bool, Error> {
        let env = self.env;
        let class = env.find_class(c"android/app/Activity")?;
        let id = method_id(env, &class, name, signature, "Activity boolean method")?;
        let table = env.ready_table()?;
        // SAFETY: exact CallBooleanMethodA slot.
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        // SAFETY: private callers supply exact signature and corresponding args.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(result != 0)
        }
    }

    unsafe fn activity_void(
        &self,
        activity: NonNull<c_void>,
        name: &CStr,
        signature: &CStr,
        args: &[JValue],
    ) -> Result<(), Error> {
        let env = self.env;
        let class: LocalClass<'_, '_> = env.find_class(c"android/app/Activity")?;
        let id = method_id(env, &class, name, signature, "Activity void method")?;
        let table = env.ready_table()?;
        // SAFETY: exact CallVoidMethodA slot.
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        // SAFETY: private callers supply exact signature and corresponding args.
        unsafe {
            call(
                env.ptr.as_ptr(),
                activity.as_ptr(),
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
