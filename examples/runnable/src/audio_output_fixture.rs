//! Disposable real Android framework registration/retirement test.
use super::FIXTURE_VM;
use lutin_android_bridge::raw::{
    android::{
        AppAudioOutputClose, AppAudioOutputRegistration, AppAudioOutputSubscription, MainThread,
    },
    Env, NativeMethod, VmGlobalInstance,
};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::NonNull,
};

type Subscription = AppAudioOutputSubscription<'static, 'static>;
type CallbackRef = VmGlobalInstance<'static, 'static>;

thread_local! {
    static CURRENT: RefCell<Option<Subscription>> = const { RefCell::new(None) };
    static RETIRED: RefCell<Option<(Subscription, CallbackRef)>> = const { RefCell::new(None) };
    static OUTCOME: Cell<i32> = const { Cell::new(1) };
}

extern "system" fn added(raw: *mut c_void, receiver: *mut c_void, payload: *mut c_void) {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return };
    let Ok(Some(main)) = env.android_main_thread() else { return };
    let (Some(receiver), Some(payload)) = (NonNull::new(receiver), NonNull::new(payload)) else {
        return;
    };
    let active = CURRENT.with(|cell| {
        let Ok(slot) = cell.try_borrow() else { return Ok(false) };
        let Some(sub) = slot.as_ref() else { return Ok(false) };
        // SAFETY: these are actual framework callback arguments in this frame.
        unsafe { sub.output_categories_from_event(&main, receiver, payload) }
            .map(|categories| categories.is_some_and(|v| !v.is_empty()))
    });
    if let Err(_error) = active {
        OUTCOME.with(|s| s.set(3));
        return;
    }
    let retired_rejected = RETIRED.with(|cell| {
        let Ok(slot) = cell.try_borrow() else { return false };
        let Some((retired, object)) = slot.as_ref() else { return false };
        let Ok(old) = object.local(&env) else { return false };
        let Some(old) = NonNull::new(old.as_raw()) else { return false };
        // An actual late Java invocation is permitted but cannot publish.
        // Also exercise retired suppression with the exact old receiver
        // and a real framework payload even if Android canceled its post.
        matches!(
            unsafe { retired.output_categories_from_event(&main, old, payload) },
            Ok(None)
        )
    });
    if !retired_rejected {
        OUTCOME.with(|s| s.set(4));
    } else if matches!(active, Ok(true)) {
        OUTCOME.with(|s| {
            if s.get() == 1 {
                s.set(0);
            }
        });
    }
}

extern "system" fn removed(_: *mut c_void, _: *mut c_void, _: *mut c_void) {
    // This fixture does not change or remove a platform device.
}

fn clean(main: &MainThread<'_, '_>) -> i32 {
    let current = CURRENT.with(|slot| slot.take());
    let result = match current {
        Some(mut sub) => match sub.unregister(main) {
            Ok(AppAudioOutputClose::Unregistered) => 0,
            _ => 11,
        },
        None => 0,
    };
    RETIRED.with(|slot| slot.take());
    result
}

fn registered_fixture(
    main: &MainThread<'_, '_>,
    attempt: Result<AppAudioOutputRegistration<'static, 'static>, lutin_android_bridge::raw::Error>,
) -> Option<Subscription> {
    match attempt {
        Ok(AppAudioOutputRegistration::Registered(guard)) => Some(guard),
        Ok(AppAudioOutputRegistration::Uncertain { mut subscription, .. }) => {
            // Only the test owns this JNI exception boundary. Preserve
            // normal production behavior and attempt explicit cleanup.
            let _ = main.env().discard_pending_exception();
            let _ = subscription.unregister(main);
            None
        }
        Err(_) => None,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_audioOutputsStep(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    loader: *mut c_void,
    phase: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 2 };
    let Ok(Some(main)) = env.android_main_thread() else { return 3 };
    if phase == 1 {
        return OUTCOME.with(Cell::get);
    }
    if phase == 2 {
        return clean(&main);
    }
    let (Some(context), Some(loader), Some(vm)) =
        (NonNull::new(context), NonNull::new(loader), FIXTURE_VM.get())
    else { return 4 };
    if phase != 0 || CURRENT.with(|slot| slot.borrow().is_some()) {
        return 5;
    }
    const DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/audio-output-inventory.dex"));
    let Ok(class) = (unsafe {
        env.load_embedded_dex_class(Some(loader), DEX, c"dev.lutinrs.runnable.AudioOutputInventory")
    }) else { return 6 };
    let Some(added) = NonNull::new(added as *mut c_void).and_then(|target|
        NativeMethod::new(c"onAudioDevicesAdded", c"([Landroid/media/AudioDeviceInfo;)V", target)
    ) else { return 7 };
    let Some(removed) = NonNull::new(removed as *mut c_void).and_then(|target|
        NativeMethod::new(c"onAudioDevicesRemoved", c"([Landroid/media/AudioDeviceInfo;)V", target)
    ) else { return 7 };
    // SAFETY: generated DEX has these exact public overrides.
    if unsafe { class.register_natives(&[added, removed]) }.is_err() { return 7 }
    let Ok(first) = (unsafe { class.construct_no_args() }) else { return 8 };
    let Ok(second) = (unsafe { class.construct_no_args() }) else { return 8 };
    let Ok(retired_ref) = vm.keep_instance(&first) else { return 8 };
    let Some(mut old) = registered_fixture(&main, unsafe {
        vm.register_app_audio_outputs(&main, context, &first)
    }) else {
        return 9;
    };
    if !matches!(old.unregister(&main), Ok(AppAudioOutputClose::Unregistered)) {
        return 9;
    }
    RETIRED.with(|slot| *slot.borrow_mut() = Some((old, retired_ref)));
    OUTCOME.with(|value| value.set(1));
    let Some(current) = registered_fixture(&main, unsafe {
        vm.register_app_audio_outputs(&main, context, &second)
    }) else {
        return 10;
    };
    CURRENT.with(|slot| *slot.borrow_mut() = Some(current));
    0
}


#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkAudioOutputSnapshot(
    raw: *mut c_void,
    class: *mut c_void,
    context: *mut c_void,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(class), Some(context)) = (NonNull::new(class), NonNull::new(context)) else {
        return 2;
    };
    if !matches!(
        unsafe { env.app_audio_output_snapshot(class) },
        Err(lutin_android_bridge::raw::Error::UnexpectedJavaType("Context"))
    ) {
        return 3;
    }
    match unsafe { env.app_audio_output_snapshot(context) } {
        Ok(types) if !types.is_empty() => 0,
        Ok(_) => 4,
        Err(_) => 5,
    }
}


#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkAudioOutputHints(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    expected_rate: i32,
    expected_frames: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Some(context) = NonNull::new(context) else { return 2 };
    let Ok(hints) = (unsafe { env.app_audio_output_hints(context) }) else { return 3 };
    let from_java = |value| u32::try_from(value).ok().and_then(std::num::NonZeroU32::new);
    if hints.sample_rate_hz != from_java(expected_rate) {
        return 4;
    }
    if hints.frames_per_buffer != from_java(expected_frames) {
        return 5;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyNativeStreamUsage(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::audio::{
        open_output_with_options, AudioOutputOptions, AudioUsage, OutputConfig, OutputContentType,
        PlaybackState, ReportedOutputContentType, ReportedOutputUsage,
    };
    for (usage, expected, requested_content, native_content) in [
        (AudioUsage::Media, ReportedOutputUsage::Media, Some(OutputContentType::Movie), OutputContentType::Movie),
        (AudioUsage::VoiceCommunication, ReportedOutputUsage::VoiceCommunication, None, OutputContentType::Speech),
        (AudioUsage::Media, ReportedOutputUsage::Media, Some(OutputContentType::Music), OutputContentType::Music),
    ] {
        let options = requested_content.map_or_else(AudioOutputOptions::new, |content| {
            AudioOutputOptions::new().with_content_type(content)
        });
        let Ok(opened) = open_output_with_options::<i16>(OutputConfig {
            sample_rate_hz: 48_000, channels: 1, ring_frames: 4_096, usage,
        }, options) else { return 831 };
        let stream = opened.stream;
        if stream.state() != Ok(PlaybackState::Open) { return 832; }
        let Ok(reported) = stream.reported_usage() else { return 833 };
        if reported != Some(expected) {
            return 834;
        }
        if stream.content_type() != requested_content
            || stream.reported_content_type() != Ok(Some(ReportedOutputContentType::Known(native_content)))
        {
            return 836;
        }
        if stream.close().is_err() { return 835; }
    }
    0
}
