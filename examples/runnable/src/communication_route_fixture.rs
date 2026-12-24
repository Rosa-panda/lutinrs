//! Disposable ART fixture for the generated route-listener JNI signature.
use core::{cell::Cell, ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::Env;

const CLASS: &str = "Ldev/lutinrs/runnable/OwnCommunicationRouteListener;";
static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/communication-route-listener.dex"));
thread_local! {
    static OBSERVED: Cell<u8> = const { Cell::new(0) };
}

unsafe extern "system" fn route_changed(
    _: *mut c_void, receiver: *mut c_void, device: *mut c_void,
) {
    let _ = OBSERVED.try_with(|seen| {
        let next = match (seen.get(), receiver.is_null(), device.is_null()) {
            (0, false, true) => 1,
            (1, false, false) => 2,
            _ => u8::MAX,
        };
        seen.set(next);
    });
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_newCommunicationRouteFixture(
    raw: *mut c_void, _: *mut c_void, parent: *mut c_void,
) -> *mut c_void {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return core::ptr::null_mut() };
    let Some(parent) = NonNull::new(parent) else { return core::ptr::null_mut() };
    // SAFETY: the DEX was generated at build time from this exact class spec,
    // with a stateless native callback and the instrumentation's own loader.
    let Ok(Some(class)) = (unsafe { env.bind_communication_route_listener_class(
        Some(parent), CLASS, DEX, route_changed,
    ) }) else { return core::ptr::null_mut() };
    let Ok(listener) = (unsafe { class.alloc_instance() }) else { return core::ptr::null_mut() };
    OBSERVED.set(0);
    listener.into_raw()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_communicationRouteFixtureCount(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    OBSERVED.try_with(|seen| i32::from(seen.replace(0))).unwrap_or(-1)
}

const FOCUS_CLASS: &str = "Ldev/lutinrs/runnable/OwnAudioFocusListener;";
static FOCUS_DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/audio-focus-listener.dex"));

thread_local! {
    static FOCUS_OBSERVED: Cell<u8> = const { Cell::new(0) };
}

unsafe extern "system" fn focus_changed(_: *mut c_void, owner: *mut c_void, value: i32) {
    let _ = FOCUS_OBSERVED.try_with(|seen| {
        let next = match (seen.get(), owner.is_null(), value) {
            (0, false, 1) => 1,
            (1, false, -2) => 2,
            (2, false, i32::MIN) => 3,
            _ => u8::MAX,
        };
        seen.set(next);
    });
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_newAudioFocusFixture(
    raw: *mut c_void, _: *mut c_void, parent: *mut c_void,
) -> *mut c_void {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return core::ptr::null_mut() };
    let Some(parent) = NonNull::new(parent) else { return core::ptr::null_mut() };
    // SAFETY: trusted build-time DEX with this fixture's exact native ABI.
    let Ok(Some(class)) = (unsafe { env.bind_audio_focus_listener_class(
        Some(parent), FOCUS_CLASS, FOCUS_DEX, focus_changed,
    ) }) else { return core::ptr::null_mut() };
    let Ok(object) = (unsafe { class.alloc_instance() }) else { return core::ptr::null_mut() };
    FOCUS_OBSERVED.set(0);
    object.into_raw()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_audioFocusFixtureCount(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    FOCUS_OBSERVED.try_with(|seen| i32::from(seen.replace(0))).unwrap_or(-1)
}

static LIVE_FOCUS_TID: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
static LIVE_FOCUS_EVENTS: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

#[link(name = "c")]
unsafe extern "C" {
    fn gettid() -> i32;
}

unsafe extern "system" fn live_focus_changed(_: *mut c_void, receiver: *mut c_void, value: i32) {
    use core::sync::atomic::Ordering;
    let expected = LIVE_FOCUS_TID.load(Ordering::Acquire);
    if expected == 0 { return; }
    // SAFETY: the bionic function takes no arguments and reads only the
    // current calling thread ID. No system-wide focus or audio is read.
    if receiver.is_null() || unsafe { gettid() } != expected {
        LIVE_FOCUS_EVENTS.store(u8::MAX, Ordering::Release);
        return;
    }
    let _ = LIVE_FOCUS_EVENTS.try_update(Ordering::AcqRel, Ordering::Acquire, |phase| {
        Some(match (phase, value) {
            (0, -2) => 1, // AUDIOFOCUS_LOSS_TRANSIENT
            (1, 1) => 2,  // AUDIOFOCUS_GAIN on restore
            (2, -1) => 3, // AUDIOFOCUS_LOSS, not eligible for restore
            _ => u8::MAX,
        })
    });
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_newLiveAudioFocusFixture(
    raw: *mut c_void, _: *mut c_void, parent: *mut c_void,
) -> *mut c_void {
    if !super::is_virtual_smoke_device() { return core::ptr::null_mut(); }
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return core::ptr::null_mut() };
    let Some(parent) = NonNull::new(parent) else { return core::ptr::null_mut() };
    // SAFETY: exact generated stateless focus-listener class. Only this
    // instance is registered with the native callback in this fixture.
    let Ok(Some(class)) = (unsafe { env.bind_audio_focus_listener_class(
        Some(parent), FOCUS_CLASS, FOCUS_DEX, live_focus_changed,
    ) }) else { return core::ptr::null_mut() };
    let Ok(object) = (unsafe { class.alloc_instance() }) else { return core::ptr::null_mut() };
    object.into_raw()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_armLiveAudioFocusFixture(
    _: *mut c_void, _: *mut c_void, handler_tid: i32,
) {
    use core::sync::atomic::Ordering;
    LIVE_FOCUS_TID.store(0, Ordering::Release);
    LIVE_FOCUS_EVENTS.store(0, Ordering::Release);
    if handler_tid > 0 {
        LIVE_FOCUS_TID.store(handler_tid, Ordering::Release);
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_liveAudioFocusPhase(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    i32::from(LIVE_FOCUS_EVENTS.load(core::sync::atomic::Ordering::Acquire))
}

unsafe extern "system" fn focus_only_fixture_callback(_: *mut c_void, _: *mut c_void, _: i32) {}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyRustFocusOnlyRequest(
    ptr: *mut c_void, _: *mut c_void, context: *mut c_void, parent: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::{
        AppFocusContent, AppFocusGain, AppFocusOptions, AppFocusState, AppFocusUsage, FocusDecision,
    };
    if !super::is_virtual_smoke_device() { return 1; }
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 2; };
    let Some(context) = NonNull::new(context) else { return 3; };
    let Some(parent) = NonNull::new(parent) else { return 4; };
    let Ok(Some(main)) = env.android_main_thread() else { return 5; };
    let Ok(vm) = env.java_vm() else { return 6; };
    let Ok(Some(class)) = (unsafe { env.bind_audio_focus_listener_class(
        Some(parent), FOCUS_CLASS, FOCUS_DEX, focus_only_fixture_callback,
    ) }) else { return 7; };
    let Ok(listener) = (unsafe { class.alloc_instance() }) else { return 8; };
    let Ok(Some(mut request)) = (unsafe { main.prepare_app_audio_focus(
        &vm, context, &listener, AppFocusOptions {
            gain: AppFocusGain::Transient, usage: AppFocusUsage::Media, content: AppFocusContent::Speech,
            accept_delayed_gain: false, pause_when_ducked: true,
        },
    ) }) else { return 9; };
    use lutin_android_bridge::audio::{
        open_gated_output_with_options, AppOutputPermit, AudioOutputOptions, AudioUsage, OutputConfig,
        OutputPerformanceMode, OutputPerformancePreference,
    };
    if request.state() != AppFocusState::Prepared { return 10; }
    let config = OutputConfig { sample_rate_hz: 0, channels: 2, ring_frames: 256, usage: AudioUsage::Media };
    let options = AudioOutputOptions::new().with_performance_preference(OutputPerformancePreference::None)
        .with_control_notices();
    let Ok((mut output, control)) = open_gated_output_with_options::<i16>(
        config, options.with_platform_sample_rate(),
    ) else { return 13; };
    let Ok(selected_rate) = u32::try_from(output.stream.format().sample_rate_hz) else { return 18; };
    if selected_rate == 0 { return 18; }
    if output.stream.spatialization().is_some() || output.stream.content_type().is_some() { return 22; }
    if output.stream.format().negotiated_performance() != OutputPerformanceMode::None { return 17; }
    if request.attach_owned_output(&main, control).is_err()
        || request.arm_owned_output(&main) != Ok(AppOutputPermit::Ineligible)
        || request.owned_output_ready() {
        return 14;
    }
    let decision = request.request(&main);
    let granted = matches!(decision, Ok(FocusDecision::Granted))
        && request.state() == AppFocusState::Granted;
    if env.exception_pending().unwrap_or(true) {
        // This is a CI native boundary with no caller handling the request
        // exception; clear it only to attempt exact fixture cleanup.
        let _ = env.discard_pending_exception();
    }
    let armed_without_start = granted
        && request.arm_owned_output(&main) == Ok(AppOutputPermit::AwaitingCallback)
        && !request.owned_output_ready();
    if request.abandon(&main).is_err() || request.state() != AppFocusState::Closed { return 11; }
    if !granted { return 12; }
    if !armed_without_start || request.owned_output_ready()
        || request.arm_owned_output(&main) != Ok(AppOutputPermit::NotAttached) {
        return 15;
    }
    use lutin_android_bridge::audio::{open_output_with_options, AudioError, OutputContentType, OutputSpatialization, PcmRingError};
    if output.producer.push(&[11, 12]) != Ok(1) || output.stream.close().is_err() { return 16; }
    let Some(mut old_notices) = output.notices else { return 26; };
    if !output.producer.is_input_closed() || output.producer.free_frames() != 0
        || output.producer.push(&[13, 14]) != Err(PcmRingError::InputClosed)
        || !old_notices.drain().is_ok_and(|snapshot| snapshot.retired && snapshot.fault.is_none())
    { return 27; }
    if !matches!(open_output_with_options::<i16>(config, options), Err(AudioError::InvalidConfig)) {
        return 19;
    }
    if !matches!(open_output_with_options::<i16>(
        OutputConfig { sample_rate_hz: selected_rate, usage: AudioUsage::VoiceCommunication, ..config },
        options.with_content_type(OutputContentType::Music),
    ), Err(AudioError::InvalidConfig)) { return 24; }
    let Ok(mut exact) = open_output_with_options::<i16>(
        OutputConfig { sample_rate_hz: selected_rate, ..config },
        options.with_spatialization(OutputSpatialization::Never).with_content_type(OutputContentType::Speech),
    ) else { return 20; };
    if exact.stream.spatialization() != Some(OutputSpatialization::Never) { return 23; }
    if exact.stream.content_type() != Some(OutputContentType::Speech) { return 25; }
    let Some(mut fresh_notices) = exact.notices.take() else { return 28; };
    if exact.producer.is_input_closed() || exact.producer.free_frames() != config.ring_frames
        || exact.producer.push(&[21, 22]) != Ok(1)
        || !fresh_notices.drain().is_ok_and(|snapshot| !snapshot.wake && !snapshot.retired && snapshot.fault.is_none())
        || !old_notices.drain().is_ok_and(|snapshot| snapshot.retired)
    { return 29; }
    if u32::try_from(exact.stream.format().sample_rate_hz) != Ok(selected_rate)
        || exact.stream.close().is_err() {
        return 21;
    }
    0
}
