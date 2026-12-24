use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{android::AppDialerRoleState, Env, Error};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkOwnDialerRole(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    wrong: *mut c_void,
    expected: i32,
) -> i32 {
    let (Ok(env), Some(context), Some(wrong)) = (
        unsafe { Env::from_raw(raw) },
        NonNull::new(context),
        NonNull::new(wrong),
    ) else {
        return 1;
    };
    if !matches!(
        unsafe { env.app_dialer_role_state(wrong) },
        Err(Error::UnexpectedJavaType("Context"))
    ) {
        return 2;
    }
    let observed = match unsafe { env.app_dialer_role_state(context) } {
        Ok(AppDialerRoleState::UnsupportedApi) => 0,
        Ok(AppDialerRoleState::ServiceUnavailable) => 1,
        Ok(AppDialerRoleState::RoleUnavailable) => 2,
        Ok(AppDialerRoleState::NotHeld) => 3,
        Ok(AppDialerRoleState::Held) => 4,
        Err(_) => return 3,
    };
    if observed == expected {
        0
    } else {
        4
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkDeviceTelecomFeatures(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    wrong: *mut c_void,
    expected: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::TelecomFeatureState;
    let (Ok(env), Some(context), Some(wrong)) = (
        unsafe { Env::from_raw(raw) },
        NonNull::new(context),
        NonNull::new(wrong),
    ) else {
        return 1;
    };
    if !matches!(
        unsafe { env.device_telecom_features(wrong) },
        Err(Error::UnexpectedJavaType("Context"))
    ) {
        return 2;
    }
    let Ok(features) = (unsafe { env.device_telecom_features(context) }) else {
        return 3;
    };
    let state = |flag| match flag {
        TelecomFeatureState::NotDefinedOnApi => 0,
        TelecomFeatureState::NotAdvertised => 1,
        TelecomFeatureState::Advertised => 2,
    };
    let observed = state(features.telecom_api)
        | (state(features.telephony_calling_api) << 2)
        | (i32::from(features.telephony_radio) << 4);
    if observed == expected {
        0
    } else {
        4
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyIncomingDial(
    ptr: *mut c_void, _: *mut c_void, intent: *mut c_void, scenario: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::IncomingDialIntent as D;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let Some(intent) = NonNull::new(intent) else { return 2 };
    let Ok(view) = (unsafe { env.borrow_intent(intent) }) else { return 3 };
    let Ok(result) = view.incoming_plain_dial() else { return 4 };
    match (scenario, result) {
        (0, D::Number(number)) if number.as_str() == "+12025550123" => {
            if format!("{number:?}").contains("5550123") { return 5; }
        }
        (1, D::Number(number)) if number.as_str() == "2025550123" => {}
        (2, D::WithoutNumber) | (3, D::Unrelated) | (4..=11, D::UnsupportedNumber) => {}
        _ => return 6,
    }
    0
}
