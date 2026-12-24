//! API 35 read-only AudioProfile fixture. No playback, capture or routing.
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::{
    audio::OutputChannelLayout as L,
    raw::{android::{AudioProfileChannels as C, AudioProfileRequest as Q}, Env},
};

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyOutputProfiles(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, expected_sinks: i32, expected_profiles: i32,
    pcm16: i32, pcm_float: i32, no_encapsulation: i32, stereo: i32, back51: i32, side51: i32,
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
    for (layout, mask) in [(L::Stereo, stereo), (L::Surround51Back, back51), (L::Surround51Side, side51)] {
        let expected = Q {
            format: pcm16,
            encapsulation: no_encapsulation,
            sample_rate_hz: 48_000,
            channels: C::PositionMask(mask),
        };
        if Q::for_pcm::<i16>(48_000, layout) != Some(expected) ||
            Q::for_pcm::<f32>(48_000, layout) != Some(Q { format: pcm_float, ..expected })
        {
            return 5;
        }
    }
    0
}
