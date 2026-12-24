//! Public Vibrator JNI support query; never vibrates the emulator.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, Error, android::{
    HapticEffectSupport, HapticSupportError, PredefinedHapticEffect,
}};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkHapticSupport(
    raw: *mut c_void, _class: *mut c_void, vibrator: *mut c_void, wrong: *mut c_void,
    a: i32, b: i32, c: i32, d: i32, e: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(vibrator), Some(wrong)) = (NonNull::new(vibrator), NonNull::new(wrong))
        else { return 2 };
    use PredefinedHapticEffect::*;
    const PAD: HapticEffectSupport = HapticEffectSupport::Unrecognized(12345);
    let effects = [Tick, Click, HeavyClick, DoubleClick, Tick];
    let mut result = [PAD; 6];
    if !matches!(unsafe { env.app_haptic_effect_support(wrong, &effects, &mut result) },
        Err(HapticSupportError::Jni(Error::UnexpectedJavaType("Vibrator"))))
        || result != [PAD; 6] { return 3; }
    if !matches!(unsafe { env.app_haptic_effect_support(vibrator, &[Click; 9], &mut result) },
        Err(HapticSupportError::EffectLimit))
        || !matches!(unsafe { env.app_haptic_effect_support(vibrator, &effects, &mut result[..4]) },
        Err(HapticSupportError::OutputTooShort))
        || result != [PAD; 6] { return 4; }
    if unsafe { env.app_haptic_effect_support(vibrator, &[], &mut result) } != Ok(Some(0))
        || result != [PAD; 6] { return 5; }
    if unsafe { env.app_haptic_effect_support(vibrator, &effects, &mut result) } != Ok(Some(5))
        || result.map(HapticEffectSupport::raw) != [a, b, c, d, e, PAD.raw()] { return 6; }
    0
}
