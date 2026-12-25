//! Exercise distinct storage Contexts and JNI error behavior on ART.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, Error};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkDirectBoot(
    raw: *mut c_void, _class: *mut c_void, context: *mut c_void,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return -10 };
    let Some(context) = NonNull::new(context) else { return -11 };
    match unsafe { env.app_direct_boot_state(context) } {
        Ok(state) => i32::from(state.device_protected_context) * 4 + match state.user_unlocked {
            None => 0, Some(false) => 1, Some(true) => 2,
        },
        Err(Error::UnexpectedJavaType("Context")) => -1,
        Err(Error::PendingException) => -2,
        Err(_) => -12,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_makeDeviceProtectedContext(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> *mut c_void {
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return core::ptr::null_mut(); };
    let Ok(Some(protected)) = (unsafe { env.app_device_protected_context(context) })
        else { return core::ptr::null_mut(); };
    protected.into_instance().into_raw()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_verifyBootPreferenceNamespaces(
    raw: *mut c_void, _: *mut c_void, context: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::PreferenceStringRead;
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context))
        else { return 1; };
    let Ok(state) = (unsafe { env.app_direct_boot_state(context) }) else { return 2; };
    if state.device_protected_context || state.user_unlocked != Some(true) { return 3; }
    let Ok(Some(device)) = (unsafe { env.app_device_protected_context(context) }) else { return 4; };
    const FILE: &str = "lutinrs-disposable-storage-namespace-fixture";
    const KEY: &str = "fixture-only";
    let Ok(normal) = (unsafe { env.app_preferences(context, FILE) }) else { return 5; };
    let Ok(protected) = device.preferences(FILE) else { return 6; };

    let test = || -> Result<bool, lutin_android_bridge::raw::Error> {
        let mut first = normal.edit()?;
        first.put_string(KEY, "regular")?;
        if !first.commit()? { return Ok(false); }
        let mut second = protected.edit()?;
        second.put_string(KEY, "device")?;
        if !second.commit()? { return Ok(false); }
        let mut scratch = [0xffff; 8];
        let normal_snapshot = normal.string_utf16_into(KEY, &mut scratch)?;
        if !matches!(normal_snapshot, PreferenceStringRead::Value(value)
            if "regular".encode_utf16().eq(value.iter().copied()))
        {
            return Ok(false);
        }
        let device_snapshot = protected.string_utf16_into(KEY, &mut scratch)?;
        Ok(matches!(device_snapshot, PreferenceStringRead::Value(value)
            if "device".encode_utf16().eq(value.iter().copied())))
    };
    let outcome = test();
    if !matches!(env.exception_pending(), Ok(false)) { return 7; }
    for prefs in [&normal, &protected] {
        let Ok(mut editor) = prefs.edit() else { return 8; };
        if editor.remove(KEY).is_err() || !matches!(editor.commit(), Ok(true)) { return 9; }
    }
    if matches!(outcome, Ok(true)) { 0 } else { 10 }
}
