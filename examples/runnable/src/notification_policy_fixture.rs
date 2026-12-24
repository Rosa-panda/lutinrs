use lutin_android_bridge::raw::{android::NotificationChannelGroupState, Env, Error};
use std::{ffi::c_void, ptr::NonNull};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkNativeNotificationChannel(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    present: u8,
    expected_importance: i32,
    expected_app_enabled: u8,
) -> i32 {
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context)) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    if !matches!(
        unsafe { main.app_notification_channel_policy(context, "") },
        Err(Error::InvalidNotification)
    ) {
        return 3;
    }
    let Ok(policy) = (unsafe {
        main.app_notification_channel_policy(context, "lutinrs-native-channel-policy-fixture")
    }) else {
        return 4;
    };
    let expected = (present != 0).then_some(expected_importance);
    if policy.channel_importance.map(|value| value.raw()) != expected
        || policy.app_notifications_enabled != (expected_app_enabled != 0)
        || policy.channel_group
            != if present == 0 {
                NotificationChannelGroupState::MissingChannel
            } else {
                NotificationChannelGroupState::Ungrouped
            }
    {
        return 5;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkNativeNotificationGroup(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    present: u8,
    blocked: u8,
) -> i32 {
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context)) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    let Ok(policy) = (unsafe {
        main.app_notification_channel_policy(context, "lutinrs-native-grouped-channel-fixture")
    }) else {
        return 3;
    };
    let expected = match (present != 0, blocked != 0) {
        (false, _) => NotificationChannelGroupState::MissingChannel,
        (true, true) => NotificationChannelGroupState::Blocked,
        (true, false) => NotificationChannelGroupState::NotBlocked,
    };
    if policy.app_notifications_enabled
        || policy.channel_importance.is_some() != (present != 0)
        || policy.channel_group != expected
    {
        return 4;
    }
    0
}
