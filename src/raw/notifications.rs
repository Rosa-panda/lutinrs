//! Ordinary app-owned local notifications through Android's normal OS policy.
use super::super::{Env, Error, JValue, LocalClass, OwnedRef};
use super::{calls::method_id, intent::new_key, AppIntent, MainThread, PermissionState};
use core::{
    ffi::{c_void, CStr},
    num::NonZeroI32,
    ptr::{addr_of, NonNull},
};

const ACTIVITY_NEW_TASK: i32 = 0x1000_0000;
const PENDING_ONE_SHOT: i32 = 0x4000_0000;
const TAP_FLAGS: i32 = 0x0800_0000 | 0x0400_0000; // UPDATE_CURRENT | IMMUTABLE

unsafe fn activity_tap<'env, 'thread>(
    env: &'env Env<'thread>,
    context: NonNull<c_void>,
    request_code: NonZeroI32,
    intent: &AppIntent<'_, '_>,
    one_shot: bool,
) -> Result<OwnedRef<'env, 'thread>, Error> {
    // SAFETY: the caller supplies a live app Context. Reject other JNI frames
    // and packages before dereferencing the Intent or creating the token.
    intent.check_owner(env, &unsafe { env.app_package_name(context) }?)?;
    let class = env.find_class(c"android/content/Intent")?;
    let args = [JValue { object: intent.intent_ptr().as_ptr() }];
    // SAFETY: same-environment explicit AppIntent, exact copy constructor.
    let copy = unsafe { construct(env, &class, c"(Landroid/content/Intent;)V", &args) }?;
    let add = method_id(env, &class, c"addFlags", c"(I)Landroid/content/Intent;", "tap NEW_TASK")?;
    let args = [JValue { int: ACTIVITY_NEW_TASK }];
    // SAFETY: set required launch flag only on the private copy.
    let copy = unsafe { object_call(env, copy.ptr, add, &args, "tap NEW_TASK") }?;
    let class = env.find_class(c"android/app/PendingIntent")?;
    let table = env.ready_table()?;
    // SAFETY: exact static object call and local deletion parts of JNI.
    let (lookup, call, delete) = unsafe {
        (
            addr_of!((*table).get_static_method_id).read(),
            addr_of!((*table).call_static_object_method_a).read(),
            addr_of!((*table).delete_local_ref).read(),
        )
    };
    let lookup = lookup.ok_or(Error::MissingFunction("GetStaticMethodID"))?;
    let call = call.ok_or(Error::MissingFunction("CallStaticObjectMethodA"))?;
    let delete = delete.ok_or(Error::MissingFunction("DeleteLocalRef"))?;
    // SAFETY: public PendingIntent.getActivity static signature.
    let get = unsafe {
        lookup(env.ptr.as_ptr(), class.0.ptr.as_ptr(), c"getActivity".as_ptr(),
            c"(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;".as_ptr())
    };
    let get = env.checked_pointer(get, "PendingIntent.getActivity")?;
    let args = [
        JValue { object: context.as_ptr() },
        JValue { int: request_code.get() },
        JValue { object: copy.ptr.as_ptr() },
        JValue { int: TAP_FLAGS | if one_shot { PENDING_ONE_SHOT } else { 0 } },
    ];
    // SAFETY: known own Activity Intent, exact fixed flags, and live Context.
    let token = unsafe { call(env.ptr.as_ptr(), class.0.ptr.as_ptr(), get.as_ptr(), args.as_ptr()) };
    env.owned_ref(token, delete, "PendingIntent.getActivity")
}

/// Initial channel importance. Android and the user retain the final say.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationImportance {
    Min = 1,
    Low = 2,
    Default = 3,
    High = 4,
}

/// Readback importance, which may differ from the initial setting an
/// app requested. Unknown platform values are retained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportedChannelImportance {
    Unspecified,
    None,
    Min,
    Low,
    Default,
    High,
    Max,
    Unknown(i32),
}

impl ReportedChannelImportance {
    fn from_raw(raw: i32) -> Self {
        match raw {
            -1000 => Self::Unspecified,
            0 => Self::None,
            1 => Self::Min,
            2 => Self::Low,
            3 => Self::Default,
            4 => Self::High,
            5 => Self::Max,
            other => Self::Unknown(other),
        }
    }

    pub const fn raw(self) -> i32 {
        match self {
            Self::Unspecified => -1000,
            Self::None => 0,
            Self::Min => 1,
            Self::Low => 2,
            Self::Default => 3,
            Self::High => 4,
            Self::Max => 5,
            Self::Unknown(raw) => raw,
        }
    }
}

/// Own notification group readback. A group being unblocked does not
/// override app permission, the channel setting, or Do Not Disturb.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationChannelGroupState {
    MissingChannel,
    Ungrouped,
    Unavailable,
    Blocked,
    NotBlocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppNotificationChannelPolicy {
    /// App-level setting plus its ordinary notification permission gate.
    pub app_notifications_enabled: bool,
    /// An absent channel is distinct from an existing blocked channel.
    pub channel_importance: Option<ReportedChannelImportance>,
    pub channel_group: NotificationChannelGroupState,
}

/// Per-submission alert behavior for an already-visible own notification.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NotificationUpdateAlert {
    /// Leave the platform builder's behavior unchanged.
    #[default]
    PlatformDefault,
    /// Ask Android not to alert again when replacing a visible notification
    /// with the same identity. This does not silence a new notification.
    OnlyAlertOnce,
}

/// Optional presentation for one app-owned notification. Android chooses
/// whether and how to render its expanded form.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct TextNotificationPresentation<'a> {
    pub update_alert: NotificationUpdateAlert,
    /// Optional longer text, separate from the ordinary collapsed body.
    pub expanded_text: Option<&'a str>,
    /// Only meaningful with an Activity tap. By default (false) Android
    /// removes the notification when the user taps it (`setAutoCancel`)
    /// and the launch token is one-shot. Set true to keep the notification
    /// after a tap; its token is then reusable so later taps still work.
    pub keep_after_tap: bool,
}
impl<'a> TextNotificationPresentation<'a> {
    pub const fn new(update_alert: NotificationUpdateAlert, expanded_text: Option<&'a str>) -> Self {
        Self { update_alert, expanded_text, keep_after_tap: false }
    }
    /// Keep the notification visible after the user taps it, with a tap
    /// token that stays valid for repeated taps.
    #[must_use]
    pub const fn keep_after_tap(mut self) -> Self {
        self.keep_after_tap = true;
        self
    }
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
    if !unsafe { context_class.is_instance(context) }? {
        return Err(Error::UnexpectedJavaType("Context"));
    }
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
    if !unsafe { class.is_instance(value.ptr) }? {
        return Err(Error::UnexpectedJavaType("NotificationManager"));
    }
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
    fn channel_policy(
        &self,
        channel_id: &str,
        sdk: i32,
    ) -> Result<(Option<ReportedChannelImportance>, NotificationChannelGroupState), Error> {
        let env = self.value.env;
        let key = new_key(env, channel_id)?;
        let get_channel = method_id(
            env,
            &self.class,
            c"getNotificationChannel",
            c"(Ljava/lang/String;)Landroid/app/NotificationChannel;",
            "NotificationManager.getNotificationChannel",
        )?;
        let args = [JValue { object: key.ptr.as_ptr() }];
        let channel = match unsafe {
            object_call(env, self.value.ptr, get_channel, &args, "NotificationManager.getNotificationChannel")
        } {
            Ok(channel) => channel,
            Err(Error::NullResult("NotificationManager.getNotificationChannel")) => {
                return Ok((None, NotificationChannelGroupState::MissingChannel));
            }
            Err(error) => return Err(error),
        };
        let class = env.find_class(c"android/app/NotificationChannel")?;
        let id = method_id(env, &class, c"getImportance", c"()I", "NotificationChannel.getImportance")?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_int_method_a).read() }
            .ok_or(Error::MissingFunction("CallIntMethodA"))?;
        // SAFETY: the exact Java NotificationChannel descriptor supplies
        // the live receiver for the known integer-returning method.
        let raw = unsafe { call(env.ptr.as_ptr(), channel.ptr.as_ptr(), id.as_ptr(), core::ptr::null()) };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        let group_state = self.channel_group_state(&channel, &class, sdk)?;
        Ok((Some(ReportedChannelImportance::from_raw(raw)), group_state))
    }

    fn channel_group_state(
        &self,
        channel: &OwnedRef<'_, '_>,
        channel_class: &LocalClass<'_, '_>,
        sdk: i32,
    ) -> Result<NotificationChannelGroupState, Error> {
        let env = self.value.env;
        let group_id = method_id(
            env, channel_class, c"getGroup", c"()Ljava/lang/String;", "NotificationChannel.getGroup",
        )?;
        let key = match unsafe {
            object_call(env, channel.ptr, group_id, &[], "NotificationChannel.getGroup")
        } {
            Ok(key) => key,
            Err(Error::NullResult("NotificationChannel.getGroup")) => return Ok(NotificationChannelGroupState::Ungrouped),
            Err(error) => return Err(error),
        };
        if sdk < 28 {
            return Ok(NotificationChannelGroupState::Unavailable);
        }
        let lookup = method_id(
            env, &self.class, c"getNotificationChannelGroup",
            c"(Ljava/lang/String;)Landroid/app/NotificationChannelGroup;",
            "NotificationManager.getNotificationChannelGroup",
        )?;
        // Keep the exact returned Java String local; no identifier
        // is copied to Rust or included in the public readback.
        let args = [JValue { object: key.ptr.as_ptr() }];
        let group = match unsafe {
            object_call(env, self.value.ptr, lookup, &args, "NotificationManager.getNotificationChannelGroup")
        } {
            Ok(group) => group,
            Err(Error::NullResult("NotificationManager.getNotificationChannelGroup")) => {
                return Ok(NotificationChannelGroupState::Unavailable);
            }
            Err(error) => return Err(error),
        };
        let group_class = env.find_class(c"android/app/NotificationChannelGroup")?;
        let method = method_id(
            env, &group_class, c"isBlocked", c"()Z", "NotificationChannelGroup.isBlocked",
        )?;
        let table = env.ready_table()?;
        let call = unsafe { addr_of!((*table).call_boolean_method_a).read() }
            .ok_or(Error::MissingFunction("CallBooleanMethodA"))?;
        // SAFETY: typed local group and the exact boolean method.
        let blocked = unsafe { call(env.ptr.as_ptr(), group.ptr.as_ptr(), method.as_ptr(), core::ptr::null()) };
        if env.exception_pending()? {
            return Err(Error::PendingException);
        }
        Ok(if blocked == 0 {
            NotificationChannelGroupState::NotBlocked
        } else {
            NotificationChannelGroupState::Blocked
        })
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
    /// Read app-level notification policy and the existing channel's
    /// current importance and group blocking without creating anything,
    /// posting, or requesting permission. This says nothing about DND
    /// or whether a particular notification displays.
    ///
    /// # Safety
    /// Context is this app's live ordinary Context in this JNI frame,
    /// not a delegated or alternate-package context.
    pub unsafe fn app_notification_channel_policy(
        &self,
        context: NonNull<c_void>,
        channel_id: &str,
    ) -> Result<AppNotificationChannelPolicy, Error> {
        if !valid_channel(channel_id) {
            return Err(Error::InvalidNotification);
        }
        let env = self.env();
        let manager = unsafe { manager(env, context) }?;
        let sdk = env.android_api_level()?;
        let permission = sdk < 33
            || unsafe { env.self_permission(context, "android.permission.POST_NOTIFICATIONS") }?
                == PermissionState::Granted;
        let app_notifications_enabled = permission && manager.enabled()?;
        let (channel_importance, channel_group) = manager.channel_policy(channel_id, sdk)?;
        Ok(AppNotificationChannelPolicy { app_notifications_enabled, channel_importance, channel_group })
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
        // SAFETY: the caller supplies this app's live Context.
        unsafe { self.post_notification(context, notification, None, TextNotificationPresentation::default()) }
    }

    /// Submit ordinary text with an explicit per-update alert policy.
    /// Permission, channel and presentation still belong to Android.
    ///
    /// # Safety
    /// The Context is live and owned by the app, and the icon is its resource.
    pub unsafe fn post_text_notification_with_alert_policy(
        &self, context: NonNull<c_void>, notification: TextNotification<'_>, alert: NotificationUpdateAlert,
    ) -> Result<bool, Error> {
        // SAFETY: the caller supplies this app's live Context.
        unsafe { self.post_notification(context, notification, None, TextNotificationPresentation::new(alert, None)) }
    }

    /// Use optional expanded text and update-alert settings on one own notification.
    ///
    /// # Safety
    /// The Context is live and app-owned and the caller supplies its icon.
    pub unsafe fn post_text_notification_with_presentation(
        &self,
        context: NonNull<c_void>,
        notification: TextNotification<'_>,
        presentation: TextNotificationPresentation<'_>,
    ) -> Result<bool, Error> {
        // SAFETY: the caller supplies this app's Context and own resource.
        unsafe { self.post_notification(context, notification, None, presentation) }
    }

    /// Like `post_text_notification`, with an explicit same-app Activity
    /// target for the user's notification tap. Android removes the
    /// notification when it is tapped, and the launch token is immutable
    /// and one-shot (see `TextNotificationPresentation::keep_after_tap` to
    /// keep it instead). Assign different stable request codes to independent
    /// notifications; changing only Intent extras does not split identities.
    /// Reusing a code for the same component updates that token's extras,
    /// including tokens already held by the system. Android keeps the extras
    /// with the token.
    ///
    /// Android decides whether and how to deliver a later tap. This does not
    /// start an Activity, request permissions, or implement warm intent routing.
    ///
    /// # Safety
    /// `context` is a live own app Context in the current JNI frame. The
    /// explicit Intent must address an Activity owned by this application.
    pub unsafe fn post_text_notification_with_activity_tap(
        &self,
        context: NonNull<c_void>,
        notification: TextNotification<'_>,
        request_code: NonZeroI32,
        intent: &AppIntent<'_, '_>,
    ) -> Result<bool, Error> {
        // SAFETY: caller supplies same-frame own Context and own Activity target.
        unsafe { self.post_notification(
            context, notification, Some((request_code, intent)), TextNotificationPresentation::default(),
        ) }
    }

    /// Combine the same-app Activity tap with a per-update alert policy.
    /// This does not change token identity or automatically dispatch it.
    ///
    /// # Safety
    /// The Context is live and owned by this app; the explicit Intent must
    /// target its Activity in the same JNI frame.
    pub unsafe fn post_text_notification_with_activity_tap_and_alert_policy(
        &self,
        context: NonNull<c_void>,
        notification: TextNotification<'_>,
        request_code: NonZeroI32,
        intent: &AppIntent<'_, '_>,
        alert: NotificationUpdateAlert,
    ) -> Result<bool, Error> {
        // SAFETY: the caller supplies the live own Context and Activity target.
        unsafe { self.post_notification(
            context, notification, Some((request_code, intent)), TextNotificationPresentation::new(alert, None),
        ) }
    }

    /// Combine optional expanded text and alert policy with the same-app
    /// immutable tap. The notification is removed on tap and the token is
    /// one-shot unless `presentation.keep_after_tap` is set, in which case
    /// the notification stays and the token remains reusable. The tap is
    /// not sent by this method.
    ///
    /// # Safety
    /// The Context and explicit Activity Intent belong to this app and
    /// are valid in the current JNI frame.
    pub unsafe fn post_text_notification_with_activity_tap_and_presentation(
        &self,
        context: NonNull<c_void>,
        notification: TextNotification<'_>,
        request_code: NonZeroI32,
        intent: &AppIntent<'_, '_>,
        presentation: TextNotificationPresentation<'_>,
    ) -> Result<bool, Error> {
        // SAFETY: caller supplies the live own Context and Activity target.
        unsafe { self.post_notification(context, notification, Some((request_code, intent)), presentation) }
    }

    unsafe fn post_notification(
        &self,
        context: NonNull<c_void>,
        notification: TextNotification<'_>,
        tap: Option<(NonZeroI32, &AppIntent<'_, '_>)>,
        presentation: TextNotificationPresentation<'_>,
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
        if let Some(expanded_text) = presentation.expanded_text {
            let style_class = env.find_class(c"android/app/Notification$BigTextStyle")?;
            let expanded_text = new_key(env, expanded_text)?;
            // SAFETY: exact public no-argument BigTextStyle constructor.
            let style = unsafe { construct(env, &style_class, c"()V", &[]) }?;
            let set_big_text = method_id(
                env, &style_class, c"bigText",
                c"(Ljava/lang/CharSequence;)Landroid/app/Notification$BigTextStyle;",
                "Notification.BigTextStyle.bigText",
            )?;
            // SAFETY: the argument is a Java String (CharSequence).
            let style = unsafe { object_call(
                env, style.ptr, set_big_text, &[JValue { object: expanded_text.ptr.as_ptr() }],
                "Notification.BigTextStyle.bigText",
            ) }?;
            let set_style = method_id(
                env, &class, c"setStyle", c"(Landroid/app/Notification$Style;)Landroid/app/Notification$Builder;",
                "Notification.Builder.setStyle",
            )?;
            // SAFETY: BigTextStyle is a live subclass of Notification.Style.
            builder = unsafe { object_call(
                env, builder.ptr, set_style, &[JValue { object: style.ptr.as_ptr() }],
                "Notification.Builder.setStyle",
            ) }?;
        }
        if presentation.update_alert == NotificationUpdateAlert::OnlyAlertOnce {
            let setter = method_id(
                env, &class, c"setOnlyAlertOnce", c"(Z)Landroid/app/Notification$Builder;",
                "Notification.Builder.setOnlyAlertOnce",
            )?;
            // SAFETY: exact Boolean setter on the fresh live builder.
            builder = unsafe { object_call(
                env, builder.ptr, setter, &[JValue { boolean: 1 }], "Notification.Builder.setOnlyAlertOnce",
            ) }?;
        }
        if let Some((request_code, intent)) = tap {
            // SAFETY: the current app Context is valid and the helper checks package/thread ownership.
            let token = unsafe {
                activity_tap(env, context, request_code, intent, !presentation.keep_after_tap)
            }?;
            let setter = method_id(
                env, &class, c"setContentIntent",
                c"(Landroid/app/PendingIntent;)Landroid/app/Notification$Builder;",
                "Notification.Builder.setContentIntent",
            )?;
            let args = [JValue { object: token.ptr.as_ptr() }];
            // SAFETY: this is an exact live PendingIntent argument for the configured builder.
            builder = unsafe { object_call(env, builder.ptr, setter, &args, "Notification.Builder.setContentIntent") }?;
            // A tapped notification otherwise stays in the shade with a spent
            // one-shot token, so a second tap does nothing.
            let auto_cancel = method_id(
                env, &class, c"setAutoCancel", c"(Z)Landroid/app/Notification$Builder;",
                "Notification.Builder.setAutoCancel",
            )?;
            let args = [JValue { boolean: u8::from(!presentation.keep_after_tap) }];
            // SAFETY: exact Boolean setter on the same live builder.
            builder = unsafe { object_call(env, builder.ptr, auto_cancel, &args, "Notification.Builder.setAutoCancel") }?;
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

#[cfg(test)]
mod reported_channel_tests {
    use super::*;

    #[test]
    fn importance_readback_preserves_platform_and_unknown_values() {
        assert_eq!(ReportedChannelImportance::from_raw(-1000), ReportedChannelImportance::Unspecified);
        assert_eq!(ReportedChannelImportance::from_raw(0), ReportedChannelImportance::None);
        assert_eq!(ReportedChannelImportance::from_raw(5), ReportedChannelImportance::Max);
        assert_eq!(ReportedChannelImportance::from_raw(17), ReportedChannelImportance::Unknown(17));
        for raw in [-1000, -1, 0, 1, 2, 3, 4, 5, 17] {
            assert_eq!(ReportedChannelImportance::from_raw(raw).raw(), raw);
        }
    }
}
