//! API 35 read-only AudioProfile fixture. No playback, capture or routing.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::Env;

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyOutputProfiles(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, expected_sinks: i32, expected_profiles: i32,
) -> i32 {
    // SAFETY: Android supplies the live JNI frame and disposable own-app Context.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    let Ok(Some(outputs)) = (unsafe { env.app_audio_output_profiles(context) }) else {
        let _ = env.discard_pending_exception();
        return 3;
    };
    if i32::try_from(outputs.len()) != Ok(expected_sinks) ||
        i32::try_from(outputs.iter().map(|output| output.profiles.len()).sum::<usize>()) != Ok(expected_profiles)
    {
        return 4;
    }
    0
}
