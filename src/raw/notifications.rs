//! Ordinary app-owned local notifications through Android's normal OS policy.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::{calls::method_id, intent::new_key, MainThread, PermissionState};
use core::{
    ffi::{c_void, CStr},
    ptr::{addr_of, NonNull},
};

/// Initial channel importance. Android and the user retain the final say.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationImportance {
    Min = 1,
    Low = 2,
    Default = 3,
    High = 4,
}

/// User-visible text for an app-owned local notification. Resource icon
/// belongs to the caller's app; no full-screen intents or external actions.
pub struct TextNotification<'a> {
    pub id: i32,
    pub channel_id: &'a str,
    pub small_icon: i32,
    pub title: &'a str,
    pub text: &'a str,
}

fn valid_channel(id: &str) -> bool {
    !id.is_empty() && !id.contains('\0')
}

struct Manager<'env, 'thread> {
    value: OwnedRef<'env, 'thread>,
    class: LocalClass<'env, 'thread>,
}
unsafe fn manager<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
) -> Result<Manager<'env, 'thread>, Error> {
    let context_class = env.find_class(c"android/content/Context")?;
    let name = new_key(env, "notification")?;
    let id = method_id(
        env,
        &context_class,
        c"getSystemService",
        c"(Ljava/lang/String;)Ljava/lang/Object;",
        "Context.getSystemService",
    )?;
    let args = [JValue {
        object: name.ptr.as_ptr(),
    }];
    // SAFETY: Context contract specifies NotificationManager for this service.
    let value = unsafe { object_call(env, context, id, &args, "NotificationManager service") }?;
    let class = env.find_class(c"android/app/NotificationManager")?;
    Ok(Manager { value, class })
}
/// Every caller supplies exact method, live receiver and matching args.
unsafe fn object_call<'env, 'thread>(
    env: &'env Env<'thread>,
    receiver: NonNull<c_void>,
    id: NonNull<c_void>,
    args: &[JValue],
    operation: &'static str,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let table = env.ready_table()?;
    // SAFETY: exact typed JNI slots.
    let (call, delete) = unsafe {
        (
            addr_of!((*table).call_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let call = call.ok_or(Error::MissingFunction("CallObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    let ptr = if args.is_empty() {
        core::ptr::null()
    } else {
        args.as_ptr()
    };
    // SAFETY: exact method descriptor and live args guaranteed by caller.
    env.owned_ref(
        unsafe { call(env.ptr.as_ptr(), receiver.as_ptr(), id.as_ptr(), ptr) },
        delete,
        operation,
    )
}
/// Caller supplies exact Java constructor signature and matching arguments.
unsafe fn construct<'env, 'thread>(
    env: &'env Env<'thread>,
    class: &LocalClass<'_, 'thread>,
    signature: &CStr,
    args: &[JValue],
) -> Result<OwnedRef<'env, 'thread>, Error> {
    let id = method_id(env, class, c"<init>", signature, "Notification constructor")?;
    let table = env.ready_table()?;
    let (new, delete) = unsafe {
        (
            addr_of!((*table).new_object_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let new = new.ok_or(Error::MissingFunction("NewObjectA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: exact constructor and matching live args.
    env.owned_ref(
        unsafe {
            new(
                env.ptr.as_ptr(),
                class.0.ptr.as_ptr(),
                id.as_ptr(),
                args.as_ptr(),
            )
        },
        delete,
        "Notification constructor",
    )
}

impl Manager<'_, '_> {
    fn enabled(&self) -> Result<bool, Error> {
        let env = self.value.env;
        let id = method_id(
            env,
            &self.class,
            c"areNotificationsEnabled",
            c"()Z",
            "NotificationManager.areNotificationsEnabled",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        // SAFETY: live manager, exact boolean getter.
        let enabled = unsafe {
            call(
                env.ptr.as_ptr(),
                self.value.ptr.as_ptr(),
                id.as_ptr(),
                core::ptr::null(),
            )
        } != 0;
        if env.exception_pending()? {
            Err(Error::PendingException)
        } else {
            Ok(enabled)
        }
    }
    /// Private callers select fixed matching void descriptors.
    fn call_void(&self, name: &CStr, signature: &CStr, args: &[JValue]) -> Result<(), Error> {
        let env = self.value.env;
        let id = method_id(
            env,
            &self.class,
            name,
            signature,
            "NotificationManager call",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_void_method_a).read() }
            .ok_or(Error::MissingFunction("CallVoidMethodA"))?;
        // SAFETY: private callers use exact descriptors and live args.
        unsafe {
            call(
                env.ptr.as_ptr(),
                self.value.ptr.as_ptr(),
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
impl MainThread<'_, '_> {
    /// Query existing app notification policy; never trigger permission UI.
    /// # Safety
    /// context is a live app-owned Context obeying the system-service contract.
    pub unsafe fn app_notifications_enabled(
        &self,
        context: NonNull<c_void>,
    ) -> Result<bool, Error> {
        let env = self.env();
        if env.android_api_level()? >= 33
            && unsafe { env.self_permission(context, "android.permission.POST_NOTIFICATIONS") }?
                != PermissionState::Granted
        {
            return Ok(false);
        }
        unsafe { manager(env, context) }?.enabled()
    }
    /// Ensure a normal app-owned channel exists. Android preserves user
    /// changes to existing channels; this cannot override them.
    /// # Safety
    /// context is a live app-owned Context in the current JNI frame.
    pub unsafe fn ensure_notification_channel(
        &self,
        context: NonNull<c_void>,
        channel_id: &str,
        label: &str,
        importance: NotificationImportance,
    ) -> Result<(), Error> {
        if !valid_channel(channel_id) || label.is_empty() {
            return Err(Error::InvalidNotification);
        }
        let env = self.env();
        let manager = unsafe { manager(env, context) }?;
        let class = env.find_class(c"android/app/NotificationChannel")?;
        let channel = new_key(env, channel_id)?;
        let label = new_key(env, label)?;
        let args = [
            JValue {
                object: channel.ptr.as_ptr(),
            },
            JValue {
                object: label.ptr.as_ptr(),
            },
            JValue {
                int: importance as i32,
            },
        ];
        // SAFETY: exact constructor and String implements CharSequence.
        let value = unsafe {
            construct(
                env,
                &class,
                c"(Ljava/lang/String;Ljava/lang/CharSequence;I)V",
                &args,
            )
        }?;
        manager.call_void(
            c"createNotificationChannel",
            c"(Landroid/app/NotificationChannel;)V",
            &[JValue {
                object: value.ptr.as_ptr(),
            }],
        )
    }
    /// Submit a local app notification only after the app has an enabled
    /// notification policy. The existing channel and OS decide presentation.
    /// True means submitted, not guaranteed displayed. No implicit permission
    /// request, background scheduling, external routing or notification access.
    /// # Safety
    /// context is a live app-owned Context; caller supplies its own icon resource.
    pub unsafe fn post_text_notification(
        &self,
        context: NonNull<c_void>,
        notification: TextNotification<'_>,
    ) -> Result<bool, Error> {
        if !valid_channel(notification.channel_id) || notification.small_icon == 0 {
            return Err(Error::InvalidNotification);
        }
        // SAFETY: caller supplies matching Context.
        if !unsafe { self.app_notifications_enabled(context) }? {
            return Ok(false);
        }
        let env = self.env();
        let manager = unsafe { manager(env, context) }?;
        let class = env.find_class(c"android/app/Notification$Builder")?;
        let channel = new_key(env, notification.channel_id)?;
        let args = [
            JValue {
                object: context.as_ptr(),
            },
            JValue {
                object: channel.ptr.as_ptr(),
            },
        ];
        // SAFETY: exact ordinary API26+ builder constructor.
        let mut builder = unsafe {
            construct(
                env,
                &class,
                c"(Landroid/content/Context;Ljava/lang/String;)V",
                &args,
            )
        }?;
        let title = new_key(env, notification.title)?;
        let text = new_key(env, notification.text)?;
        for (name, signature, arg) in [
            (
                c"setSmallIcon",
                c"(I)Landroid/app/Notification$Builder;",
                JValue {
                    int: notification.small_icon,
                },
            ),
            (
                c"setContentTitle",
                c"(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;",
                JValue {
                    object: title.ptr.as_ptr(),
                },
            ),
            (
                c"setContentText",
                c"(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;",
                JValue {
                    object: text.ptr.as_ptr(),
                },
            ),
            (
                c"setVisibility",
                c"(I)Landroid/app/Notification$Builder;",
                JValue { int: 0 },
            ), // VISIBILITY_PRIVATE
        ] {
            let id = method_id(env, &class, name, signature, "Notification.Builder setter")?;
            // SAFETY: private fixed builder declarations and live arguments.
            builder = unsafe {
                object_call(env, builder.ptr, id, &[arg], "Notification.Builder setter")
            }?;
        }
        let build = method_id(
            env,
            &class,
            c"build",
            c"()Landroid/app/Notification;",
            "Notification.Builder.build",
        )?;
        let value =
            unsafe { object_call(env, builder.ptr, build, &[], "Notification.Builder.build") }?;
        manager.call_void(
            c"notify",
            c"(ILandroid/app/Notification;)V",
            &[
                JValue {
                    int: notification.id,
                },
                JValue {
                    object: value.ptr.as_ptr(),
                },
            ],
        )?;
        Ok(true)
    }
    /// Cancel only the supplied ID in this app's own notifications.
    /// # Safety
    /// context is a live app-owned Context in the current JNI frame.
    pub unsafe fn cancel_notification(
        &self,
        context: NonNull<c_void>,
        id: i32,
    ) -> Result<(), Error> {
        unsafe { manager(self.env(), context) }?.call_void(
            c"cancel",
            c"(I)V",
            &[JValue { int: id }],
        )
    }
}
