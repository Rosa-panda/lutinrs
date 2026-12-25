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

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkHapticDurations(
    raw: *mut c_void, _class: *mut c_void, vibrator: *mut c_void,
    a: i32, b: i32, c: i32, d: i32,
) -> i32 {
    use core::num::NonZeroU32;
    use lutin_android_bridge::raw::android::PredefinedHapticPrimitive::*;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Some(vibrator) = NonNull::new(vibrator) else { return 2 };
    let requests = [LowTick, Click, QuickRise, LowTick];
    let guard = NonZeroU32::new(u32::MAX);
    let mut output = [guard; 5];
    if unsafe { env.app_haptic_primitive_durations(vibrator, &requests, &mut output[..3]) }
        != Err(HapticSupportError::OutputTooShort) || output != [guard; 5] { return 3; }
    if [a, b, c, d].iter().any(|&duration| duration < 0) { return 4; }
    if unsafe { env.app_haptic_primitive_durations(vibrator, &requests, &mut output) }
        != Ok(Some(4)) || output.map(|entry| entry.map_or(0, NonZeroU32::get))
        != [a as u32, b as u32, c as u32, d as u32, u32::MAX] { return 5; }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyViewHaptics(
    raw: *mut c_void,
    _: *mut c_void,
    recording: *mut c_void,
    detached: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::{ViewHapticFeedback, ViewHapticOutcome};
    let (Ok(env), Some(recording), Some(detached), Some(wrong)) = (
        unsafe { Env::from_raw(raw) },
        NonNull::new(recording),
        NonNull::new(detached),
        NonNull::new(wrong),
    ) else { return 1 };
    let Ok(Some(main)) = env.android_main_thread() else { return 2 };
    if unsafe { main.perform_view_haptic_feedback(wrong, ViewHapticFeedback::LongPress) }
        != Err(Error::UnexpectedJavaType("View"))
    { return 3; }
    if unsafe { main.perform_view_haptic_feedback(recording, ViewHapticFeedback::SegmentTick) }
        != Ok(ViewHapticOutcome::Accepted)
    { return 4; }
    if unsafe { main.perform_view_haptic_feedback(recording, ViewHapticFeedback::Reject) }
        != Ok(ViewHapticOutcome::NotPerformed)
    { return 5; }
    if unsafe { main.perform_view_haptic_feedback(detached, ViewHapticFeedback::LongPress) }
        != Ok(ViewHapticOutcome::NotPerformed)
    { return 6; }
    0
}
