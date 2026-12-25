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

const TEST_PERMISSION: &str = "android.permission.POST_NOTIFICATIONS";

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_AudioFocusFixtureActivity_requestAlreadyGrantedNotification(
    raw: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::PermissionState;
    let (Ok(env), Some(activity)) = (unsafe { Env::from_raw(raw) }, NonNull::new(activity)) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    // Only re-request an existing grant in the disposable emulator; never interact with a prompt.
    if unsafe { env.self_permission(activity, TEST_PERMISSION) } != Ok(PermissionState::Granted) {
        return 3;
    }
    if unsafe { main.request_permissions(activity, &[TEST_PERMISSION], i32::MAX) }.is_err() {
        return 4;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_AudioFocusFixtureActivity_decodeNotificationPermission(
    raw: *mut c_void,
    _: *mut c_void,
    code: i32,
    names: *mut c_void,
    states: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::PermissionState;
    let (Ok(env), Some(names), Some(states)) = (
        unsafe { Env::from_raw(raw) },
        NonNull::new(names),
        NonNull::new(states),
    ) else {
        return 1;
    };
    let Ok(result) = (unsafe { env.borrow_platform_permission_results(code, names, states, 1) })
    else {
        return 2;
    };
    if result.request_code != i32::MAX
        || !matches!(
            result.decisions.as_slice(),
            [entry] if entry.permission == TEST_PERMISSION && entry.state == PermissionState::Granted
        )
    {
        return 3;
    }
    0
}
