//! Basic app-owned UI interactions guarded by the Android main thread.
use super::super::{Error, JValue};
use super::{
    calls::{method_id, object_no_args},
    intent::new_key,
    MainThread,
};
use core::{
    ffi::c_void,
    ptr::{addr_of, NonNull},
};

/// Android Toast's two normal duration hints.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLength {
    Short = 0,
    Long = 1,
}

/// Common View haptic effects. These use normal user/device settings;
/// no override flags or background vibration are provided.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HapticFeedback {
    LongPress = 0,
    VirtualKey = 1,
    KeyboardTap = 3,
    ClockTick = 4,
    ContextClick = 6,
}

impl MainThread<'_, '_> {
    /// Request a standard text Toast from this app. Android decides actual
    /// visibility and timing (including foreground/background constraints).
    /// # Safety
    /// context is a live app Context in this VM and current JNI frame.
    pub unsafe fn show_toast(
        &self,
        context: NonNull<c_void>,
        text: &str,
        length: ToastLength,
    ) -> Result<(), Error> {
        let env = self.env();
        let class = env.find_class(c"android/widget/Toast")?;
        let text = new_key(env, text)?;
        let table = env.ready_table()?;
        // SAFETY: exact static method lookup/object call and local deletion slots.
        let (get, make, delete) = unsafe {
            (
                addr_of!((*table).get_static_method_id).read(),
                addr_of!((*table).call_static_object_method_a).read(),
                addr_of!((*table).delete_local_ref).read(),
            )
        };
        let get = get.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
        let make = make.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
        let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
        // SAFETY: exact Toast.makeText(Context,CharSequence,int) declaration.
        let id = unsafe {
            get(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                c"makeText".as_ptr(),
                c"(Landroid/content/Context;Ljava/lang/CharSequence;I)Landroid/widget/Toast;"
                    .as_ptr(),
            )
        };
        let id = env.checked_pointer(id, "Toast.makeText")?;
        let args = [
            JValue {
                object: context.as_ptr(),
            },
            JValue {
                object: text.ptr.as_ptr(),
            },
            JValue { int: length as i32 },
        ];
        // SAFETY: live Context/String, exact length id, matching declaration.
        let toast = unsafe {
            make(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        };
        let toast = env.owned_ref(toast, delete, "Toast.makeText")?;
        let show = method_id(env, &class, c"show", c"()V", "Toast.show")?;
        let table = env.ready_table()?;
        // SAFETY: exact CallVoidMethodA slot.
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        // SAFETY: exact no-argument Toast.show.
        unsafe {
            call(
                env.ptr.as_ptr(),
                toast.ptr.as_ptr(),
                show.as_ptr(),
                core::ptr::null(),
            )
        };
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }

    /// Keep this Activity's window awake only while visible, or remove that
    /// request. Other Window flags remain untouched.
    /// # Safety
    /// activity is a live, usable app-owned Activity in this current frame.
    pub unsafe fn set_keep_screen_on(
        &self,
        activity: NonNull<c_void>,
        keep_on: bool,
    ) -> Result<(), Error> {
        let env = self.env();
        let class = env.find_class(c"android/app/Activity")?;
        // SAFETY: live Activity; exact public getter returns Window.
        let window = unsafe {
            object_no_args(
                env,
                activity,
                &class,
                c"getWindow",
                c"()Landroid/view/Window;",
                "Activity.getWindow",
            )
        }?;
        let window_class = env.find_class(c"android/view/Window")?;
        let method = if keep_on { c"addFlags" } else { c"clearFlags" };
        let id = method_id(env, &window_class, method, c"(I)V", "Window screen-on flag")?;
        let table = env.ready_table()?;
        // SAFETY: CallVoidMethodA exact slot.
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        let args = [JValue { int: 128 }]; // FLAG_KEEP_SCREEN_ON
                                          // SAFETY: live Window, exact int flag modifier.
        unsafe {
            call(
                env.ptr.as_ptr(),
                window.ptr.as_ptr(),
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

    /// Request normal haptic feedback through this Activity's decor View.
    /// Return Android's own success indication and respect user settings.
    /// # Safety
    /// activity is a live, usable app-owned Activity in this current frame.
    pub unsafe fn activity_haptic_feedback(
        &self,
        activity: NonNull<c_void>,
        feedback: HapticFeedback,
    ) -> Result<bool, Error> {
        let env = self.env();
        let class = env.find_class(c"android/app/Activity")?;
        // SAFETY: live Activity, exact getter signatures.
        let window = unsafe {
            object_no_args(
                env,
                activity,
                &class,
                c"getWindow",
                c"()Landroid/view/Window;",
                "Activity.getWindow",
            )
        }?;
        let window_class = env.find_class(c"android/view/Window")?;
        let view = unsafe {
            object_no_args(
                env,
                window.ptr,
                &window_class,
                c"getDecorView",
                c"()Landroid/view/View;",
                "Window.getDecorView",
            )
        }?;
        let view_class = env.find_class(c"android/view/View")?;
        let id = method_id(
            env,
            &view_class,
            c"performHapticFeedback",
            c"(I)Z",
            "View.performHapticFeedback",
        )?;
        let table = env.ready_table()?;
        // SAFETY: CallBooleanMethodA exact slot.
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        let args = [JValue {
            int: feedback as i32,
        }];
        // SAFETY: live View and documented feedback constant, no bypass flags.
        let result = unsafe {
            call(
                env.ptr.as_ptr(),
                view.ptr.as_ptr(),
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
}
