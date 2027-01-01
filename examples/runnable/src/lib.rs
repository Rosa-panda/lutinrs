#![cfg(target_os = "android")]
#![deny(unsafe_op_in_unsafe_fn)]

use android_activity::{AndroidApp, MainEvent, PollEvent};
use core::{
    ffi::c_void,
    ptr::NonNull,
    sync::atomic::{AtomicUsize, Ordering},
};
use lutin_android_bridge::{
    binding,
    raw::{Env, Vm},
};

#[path = "../callback.rs"]
mod callback;
use callback::{CALLBACK_SPEC, RUN};
#[path = "../frames.rs"]
mod frames;
use frames::{
    ACCEPT_BOOLEAN, BOOLEAN_CONSUMER_SPEC, DO_FRAME, FRAME_SPEC, HANDLER_SPEC, RUN_HANDLER,
};

mod avc_encode_fixture;
#[cfg(debug_assertions)]
mod video_bench;
mod avc_fixture;
mod back_fixture;
mod encoded_shared_fixture;
mod dialer_role_fixture;
mod camera_metadata_fixture;
mod document_fixture;
mod audio_profile_fixture;
mod communication_route_fixture;
mod proximity_fixture;
mod thermal_fixture;
mod file_allocation_fixture;
mod network_fixture;
mod network_delivery_fixture;
mod window_insets_fixture;
mod battery_fixture;
mod background_policy_fixture;
mod direct_boot_fixture;
mod job_reason_fixture;
mod haptic_support_fixture;
mod gallery_image_fixture;
mod preference_callback_fixture;
mod motion_preflight_fixture;
mod application_identity_fixture;
mod thread_scheduling_fixture;
mod worker_runqueue_fixture;
mod native_heap_fixture;
mod process_resident_fixture;

const APP_PACKAGE: &str = "dev.lutinrs.runnable";
static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/callback.dex"));

static HANDLER_DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/handler.dex"));
static FRAME_DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/frame.dex"));

thread_local! {
    static FIXTURE_ACKS: core::cell::Cell<(usize, usize)> = const { core::cell::Cell::new((0, 0)) };
}
extern "system" fn voip_fixture_ack(env: *mut c_void, _this: *mut c_void, value: *mut c_void) {
    // SAFETY: private generated Consumer receives only Boolean.valueOf
    // from the synthetic test below. No Android call is active.
    let result = unsafe { Env::from_raw(env) }.and_then(|env| {
        let value = NonNull::new(value).ok_or(lutin_android_bridge::raw::Error::NullResult(
            "Boolean fixture",
        ))?;
        unsafe { env.read_boxed_boolean(value) }
    });
    match result {
        Ok(value) => {
            let _ = FIXTURE_ACKS.try_with(|cell| {
                let (yes, no) = cell.get();
                cell.set(if value {
                    (yes.saturating_add(1), no)
                } else {
                    (yes, no.saturating_add(1))
                });
            });
        }
        Err(error) => log::error!("synthetic Boolean Consumer: {error:?}"),
    }
}
// Used only by the instrumentation class packaged into the disposable
// cloud APK. The production bridge does not construct synthetic endpoints.
#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyChoices(
    env: *mut c_void,
    _class: *mut c_void,
    choices: *mut c_void,
    replacement: *mut c_void,
    first: *mut c_void,
    second: *mut c_void,
    third: *mut c_void,
    reported: *mut c_void,
    unmatched: *mut c_void,
    duplicate_ids: *mut c_void,
) -> i32 {
    use lutin_android_bridge::{
        raw::android::{VoipEndpointKind, VoipRouteCatalog, VoipRouteError},
        telecom::{AppCallSession, CallDirection},
    };
    let result = (|| -> Result<i32, Box<dyn std::error::Error>> {
        // SAFETY: all pointers come from the fixture's current JNI frame.
        let env = unsafe { Env::from_raw(env) }?;
        let choices = NonNull::new(choices).ok_or("missing test list")?;
        let routes = unsafe { env.voip_endpoint_list(choices) }?;
        if routes.len() != 3 || routes.get(3)?.is_some() {
            return Ok(1);
        }
        let expected = [
            (first, VoipEndpointKind::Speaker),
            (second, VoipEndpointKind::Speaker),
            (third, VoipEndpointKind::Earpiece),
        ];
        for (index, (expected, kind)) in expected.into_iter().enumerate() {
            let choice = routes.get(index)?.ok_or("missing test route")?;
            let expected = NonNull::new(expected).ok_or("missing test endpoint")?;
            if choice.kind() != kind || !unsafe { env.is_same_object(choice.as_raw(), expected) }? {
                return Ok(2);
            }
            if index == 0 {
                let other = NonNull::new(second).ok_or("missing second test endpoint")?;
                if unsafe { env.is_same_object(choice.as_raw(), other) }? {
                    return Ok(3);
                }
            }
        }
        let vm = env.java_vm()?;
        let mut session = AppCallSession::new(CallDirection::Outgoing)?;
        session.platform_ready(true)?;
        let replacement = NonNull::new(replacement).ok_or("missing replacement options")?;
        let mut catalog = VoipRouteCatalog::new(&vm, &session);
        let mut second_catalog = VoipRouteCatalog::new(&vm, &session);
        unsafe {
            catalog.refresh(&env, &session, choices)?;
            second_catalog.refresh(&env, &session, choices)?;
        }
        let (removed, second_token) = {
            let mut all = catalog.choices(&session)?;
            (
                all.next().ok_or("missing old route")?,
                all.next().ok_or("missing another old route")?,
            )
        };
        if removed == second_token || removed.kind() != second_token.kind() {
            return Ok(5);
        }
        if !matches!(
            second_catalog.endpoint(&env, &session, removed),
            Err(VoipRouteError::StaleChoice)
        ) {
            return Ok(6);
        }
        let reported = NonNull::new(reported).ok_or("missing reported test endpoint")?;
        let other_id = NonNull::new(unmatched).ok_or("missing unmatched test endpoint")?;
        let second_wrapper = NonNull::new(second).ok_or("missing selectable test endpoint")?;
        if unsafe { env.is_same_object(reported, second_wrapper)? }
            || unsafe { catalog.resolve_reported_endpoint(&env, &session, reported)? } != Some(second_token)
            || unsafe { catalog.resolve_reported_endpoint(&env, &session, other_id)? }.is_some()
        {
            return Ok(10);
        }
        let duplicates = NonNull::new(duplicate_ids).ok_or("missing duplicate test list")?;
        unsafe { second_catalog.refresh(&env, &session, duplicates)? };
        if !matches!(
            unsafe { second_catalog.resolve_reported_endpoint(&env, &session, reported) },
            Err(VoipRouteError::AmbiguousEndpointIdentity)
        ) {
            return Ok(11);
        }
        unsafe { catalog.refresh(&env, &session, replacement)? };
        if !matches!(
            catalog.endpoint(&env, &session, removed),
            Err(VoipRouteError::StaleChoice)
        ) {
            return Ok(7);
        }
        let choice = catalog
            .choices(&session)?
            .next()
            .ok_or("missing refreshed route")?;
        {
            let chosen = catalog.endpoint(&env, &session, choice)?;
            let expected = NonNull::new(second).ok_or("missing second endpoint")?;
            if !unsafe { env.is_same_object(chosen.as_raw(), expected) }? {
                return Ok(8);
            }
        }
        if unsafe { catalog.resolve_reported_endpoint(&env, &session, reported)? } != Some(choice) {
            return Ok(12);
        }
        session.platform_closed();
        if !matches!(
            catalog.endpoint(&env, &session, choice),
            Err(VoipRouteError::InactiveSession)
        ) {
            return Ok(9);
        }
        Ok(0)
    })();
    result.unwrap_or(4)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyNetworkRefusal(
    raw: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
    context: *mut core::ffi::c_void,
    callback: *mut core::ffi::c_void,
) -> i32 {
    use core::ptr::NonNull;
    use lutin_android_bridge::raw::android::{DefaultNetworkRegistration, PermissionState};
    use lutin_android_bridge::raw::{Env, Error};

    let checked = || -> Result<bool, Error> {
        // SAFETY: actual Java caller supplies its environment and live
        // app-owned references of the declared fixture types.
        let env = unsafe { Env::from_raw(raw) }?;
        let vm = env.java_vm()?;
        let context = NonNull::new(context).ok_or(Error::NullResult("context"))?;
        let callback = NonNull::new(callback).ok_or(Error::NullResult("callback"))?;
        let subscription = unsafe { vm.register_app_default_network(&env, context, callback) }?;
        Ok(matches!(
            subscription,
            DefaultNetworkRegistration::PermissionUnavailable(PermissionState::Denied)
        ))
    };
    match checked() {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(_) => 2,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyFailureCodes(
    env: *mut c_void,
    _class: *mut c_void,
    not_tracked: *mut c_void,
    timed_out: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::VoipFailureCode;
    let Ok(env) = (unsafe { Env::from_raw(env) }) else {
        return 1;
    };
    let (Some(not_tracked), Some(timed_out)) = (NonNull::new(not_tracked), NonNull::new(timed_out))
    else {
        return 2;
    };
    if unsafe { env.voip_failure_code(not_tracked) } != Ok(VoipFailureCode::NotTracked) {
        return 3;
    }
    if unsafe { env.voip_failure_code(timed_out) } != Ok(VoipFailureCode::TimedOut) {
        return 4;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyDisconnectRequest(
    env: *mut c_void,
    _: *mut c_void,
    cause: *mut c_void,
    consumer: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::{
        raw::android::{VoipAckBudget, VoipDisconnectCause, VoipHandshakeError},
        telecom::{AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition, Completion},
    };
    let result = (|| -> Result<i32, Box<dyn std::error::Error>> {
        let env = unsafe { Env::from_raw(env) }?;
        let vm = env.java_vm()?;
        let cause = NonNull::new(cause).ok_or("missing disconnect cause")?;
        let consumer = NonNull::new(consumer).ok_or("missing disconnect Consumer")?;
        let wrong = NonNull::new(wrong).ok_or("missing wrong-object fixture")?;
        let mut session = AppCallSession::new(CallDirection::Incoming)?;
        session.platform_ready(true)?;
        let answer = session.begin(CallOrigin::Platform, CallTransition::Answer)?;
        if !matches!(
            unsafe { env.retain_voip_disconnect_handshake(&vm, &session, answer, cause, consumer) },
            Err(VoipHandshakeError::WrongTransaction)
        ) {
            return Ok(1);
        }
        session.complete(answer.id(), true)?;
        let pending = session.begin(CallOrigin::Platform, CallTransition::Disconnect)?;
        if !matches!(
            unsafe { env.retain_voip_disconnect_handshake(&vm, &session, pending, wrong, consumer) },
            Err(VoipHandshakeError::WrongDisconnectCauseObject)
        ) || !matches!(
            unsafe { env.retain_voip_disconnect_handshake(&vm, &session, pending, cause, wrong) },
            Err(VoipHandshakeError::WrongConsumerObject)
        ) {
            return Ok(2);
        }
        let (reason, mut handshake) =
            unsafe { env.retain_voip_disconnect_handshake(&vm, &session, pending, cause, consumer) }?;
        if reason != VoipDisconnectCause::Remote || session.pending() != Some(pending) {
            return Ok(3);
        }
        let budget = VoipAckBudget::capture(pending, std::time::Duration::from_secs(3))?;
        handshake.bind_ack_budget(budget)?;
        if !matches!(handshake.bind_ack_budget(VoipAckBudget::capture(pending, std::time::Duration::from_secs(4))?),
            Err(VoipHandshakeError::BudgetAlreadyBound))
        {
            return Ok(7);
        }
        if handshake.acknowledge(&env, &mut session, true)?
            != Completion::Applied(CallPhase::Disconnected)
            || !matches!(
                handshake.acknowledge(&env, &mut session, true),
                Err(VoipHandshakeError::AlreadyAttempted)
            )
        {
            return Ok(4);
        }
        // A second synthetic session has its own local transition. Its
        // expired budget must never submit a duplicate Boolean to Java.
        let mut late = AppCallSession::new(CallDirection::Incoming)?;
        late.platform_ready(true)?;
        let pending_late = late.begin(CallOrigin::Platform, CallTransition::Answer)?;
        let expired = VoipAckBudget::capture(pending_late, std::time::Duration::from_nanos(1))?;
        let mut late_handshake = unsafe { env.retain_voip_handshake(&vm, consumer, &late, pending_late) }?;
        if !matches!(late_handshake.bind_ack_budget(VoipAckBudget::capture(pending, std::time::Duration::from_secs(1))?),
            Err(VoipHandshakeError::WrongTransaction))
        {
            return Ok(8);
        }
        late_handshake.bind_ack_budget(expired)?;
        // Ensure a real boot-time advancement without a long or flaky sleep.
        let start = lutin_android_bridge::native::TimerClock::BootTime.now()?;
        let stop = std::time::Instant::now() + std::time::Duration::from_millis(10);
        while lutin_android_bridge::native::TimerClock::BootTime.now()? <= start {
            if std::time::Instant::now() >= stop { return Ok(9); }
            std::thread::yield_now();
        }
        if !matches!(late_handshake.acknowledge(&env, &mut late, true), Err(VoipHandshakeError::BudgetElapsed))
            || late.phase() != CallPhase::Uncertain || late.pending().is_some()
            || !matches!(late_handshake.acknowledge(&env, &mut late, true), Err(VoipHandshakeError::AlreadyAttempted))
        {
            return Ok(10);
        }
        let mut timer_call = AppCallSession::new(CallDirection::Incoming)?;
        timer_call.platform_ready(true)?;
        let timer_pending = timer_call.begin(CallOrigin::Platform, CallTransition::Answer)?;
        let timer_budget = VoipAckBudget::capture(timer_pending, std::time::Duration::from_nanos(1))?;
        let mut timed = unsafe { env.retain_voip_handshake(&vm, consumer, &timer_call, timer_pending) }?;
        timed.bind_ack_budget(timer_budget)?;
        let cutoff = timed.ack_timer_deadline()?.ok_or("missing VoIP timer cutoff")?;
        let mut timer = lutin_android_bridge::native::NativeTimer::new(cutoff.clock())?;
        timer.arm_at(cutoff, None)?;
        let end = std::time::Instant::now() + std::time::Duration::from_millis(50);
        while timer.read_expirations()?.is_none() {
            if std::time::Instant::now() >= end { return Ok(11); }
            std::thread::yield_now();
        }
        if !timed.retire_expired_budget(&mut timer_call)?
            || timer_call.phase() != CallPhase::Uncertain || timed.ack_timer_deadline()?.is_some()
        {
            return Ok(12);
        }
        Ok(0)
    })();
    result.unwrap_or(5)
}

// Disposable same-process JNI test. Java unmaps and seals its own buffer
// before passing it; no external writer, process launch or descriptor export.
#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifySharedMemory(
    raw: *mut c_void,
    _: *mut c_void,
    memory: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::SharedMemoryError;
    use lutin_android_bridge::raw::android::JavaSharedMemoryError;
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(memory), Some(wrong)) = (NonNull::new(memory), NonNull::new(wrong)) else { return 2 };
    if !matches!(
        unsafe { env.duplicate_app_shared_memory(wrong, 32) },
        Err(JavaSharedMemoryError::Jni(Error::UnexpectedJavaType("SharedMemory")))
    ) || !matches!(
        unsafe { env.duplicate_app_shared_memory(memory, 4) },
        Err(JavaSharedMemoryError::Memory(SharedMemoryError::InvalidSize))
    ) {
        return 3;
    }
    let Ok(owned) = (unsafe { env.duplicate_app_shared_memory(memory, 32) }) else { return 4 };
    if owned.size() != 32 {
        return 5;
    }
    let Ok(mapping) = (unsafe { owned.map_read() }) else { return 6 };
    if unsafe { mapping.bytes(0, 4) }.ok() != Some(&[17, 34, 51, 68][..])
        || !matches!(unsafe { mapping.bytes(31, 2) }, Err(SharedMemoryError::InvalidRange))
    {
        return 7;
    }
    if mapping.close().is_err() {
        return 8;
    }
    drop(owned);
    0
}

type RetainedHardware = (
    lutin_android_bridge::native::JavaHardwareBuffer,
    lutin_android_bridge::native::HardwareBufferId,
);

thread_local! {
    static RETAINED_JAVA_HARDWARE: std::cell::RefCell<Option<RetainedHardware>> =
        const { std::cell::RefCell::new(None) };
    static EXPORTED_HARDWARE_ID: std::cell::Cell<Option<lutin_android_bridge::native::HardwareBufferId>> =
        const { std::cell::Cell::new(None) };
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_holdOwnHardwareBuffer(
    raw: *mut c_void,
    _: *mut c_void,
    buffer: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(buffer), Some(wrong)) = (NonNull::new(buffer), NonNull::new(wrong)) else { return 2 };
    if !matches!(
        unsafe { env.retain_app_hardware_buffer(wrong) },
        Err(Error::UnexpectedJavaType("HardwareBuffer"))
    ) {
        return 3;
    }
    let Ok(owned) = (unsafe { env.retain_app_hardware_buffer(buffer) }) else { return 4 };
    let Ok(Some(id)) = owned.allocation_id() else { return 5 };
    let Ok(second) = (unsafe { env.retain_app_hardware_buffer(buffer) }) else { return 6 };
    if !matches!(second.allocation_id(), Ok(Some(other)) if other == id) {
        return 7;
    }
    use lutin_android_bridge::native::{HardwareBuffer, HardwareBufferUsage, PixelFormat};
    let Ok(separate) =
        HardwareBuffer::allocate(7, 3, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite)
    else { return 8 };
    if !matches!(separate.allocation_id(), Ok(Some(other)) if other != id) {
        return 10;
    }
    let _ = RETAINED_JAVA_HARDWARE.with(|state| state.replace(Some((owned, id))));
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_inspectRetainedHardwareBuffer(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    // The Java fixture already closed its reference, and calls back on the
    // same instrumentation thread. Taking the Rust slot also releases it.
    let Some((owner, id)) = RETAINED_JAVA_HARDWARE.with(|state| state.take()) else { return 1 };
    if !matches!(owner.allocation_id(), Ok(Some(retained_id)) if retained_id == id) {
        return 11;
    }
    let got = owner.describe();
    if (got.width, got.height, got.layers, got.raw_format) != (7, 3, 1, 1) || got.stride_pixels < got.width {
        return 2;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_exportOwnHardwareBuffer(
    raw: *mut c_void,
    _: *mut c_void,
) -> *mut c_void {
    use lutin_android_bridge::native::{HardwareBuffer, HardwareBufferUsage, PixelFormat};
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return core::ptr::null_mut() };
    let Ok(buffer) = HardwareBuffer::allocate(9, 5, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite)
    else { return core::ptr::null_mut() };
    let Ok(Some(id)) = buffer.allocation_id() else { return core::ptr::null_mut() };
    EXPORTED_HARDWARE_ID.with(|slot| slot.set(Some(id)));
    // SAFETY: just allocated by this fixture, no CPU/GPU access was started.
    unsafe { env.export_app_hardware_buffer(buffer) }
        .map_or(core::ptr::null_mut(), |object| object.into_raw())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_inspectExportedHardwareIdentity(
    raw: *mut c_void,
    _: *mut c_void,
    java: *mut c_void,
) -> i32 {
    let Some(expected) = EXPORTED_HARDWARE_ID.with(|slot| slot.take()) else { return 12 };
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 13 };
    let Some(java) = NonNull::new(java) else { return 14 };
    // The app-owned Java export is still open on the instrumentation thread.
    let Ok(retained) = (unsafe { env.retain_app_hardware_buffer(java) }) else { return 15 };
    if matches!(retained.allocation_id(), Ok(Some(actual)) if actual == expected) {
        0
    } else {
        16
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyOwnKeyEvent(
    raw: *mut c_void,
    _: *mut c_void,
    event: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(event), Some(wrong)) = (NonNull::new(event), NonNull::new(wrong)) else { return 2 };
    if !matches!(unsafe { env.copy_app_key_event(wrong) }, Err(Error::UnexpectedJavaType("KeyEvent"))) {
        return 3;
    }
    let Ok(snapshot) = (unsafe { env.copy_app_key_event(event) }) else { return 4 };
    let key = snapshot.key;
    if snapshot.source != 0x101 || snapshot.device_id != 7 || snapshot.scan_code != 42
        || snapshot.flags != 0x80 || key.action != 0 || key.key_code != 23
        || key.meta_state != 0x1001 || key.repeat_count != 2
        || key.down_time_nanos != 1_100_000_000 || key.event_time_nanos != 1_125_000_000
    {
        return 5;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyOwnKeyCharacter(
    raw: *mut c_void,
    _: *mut c_void,
    mapped: *mut c_void,
    unmapped: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::{
        android::{AppKeyCharacter, AppKeyCharacterError}, Error,
    };
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(mapped), Some(unmapped), Some(wrong)) =
        (NonNull::new(mapped), NonNull::new(unmapped), NonNull::new(wrong))
    else { return 2 };
    if !matches!(unsafe { env.app_key_character(wrong, None) },
        Err(AppKeyCharacterError::Jni(Error::UnexpectedJavaType("KeyEvent"))))
    {
        return 3;
    }
    if unsafe { env.app_key_character(mapped, None) } != Ok(AppKeyCharacter::Character('A'))
        || unsafe { env.app_key_character(mapped, Some(0)) } != Ok(AppKeyCharacter::Character('a'))
        || unsafe { env.app_key_character(unmapped, None) } != Ok(AppKeyCharacter::Unmapped)
    {
        return 4;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyOwnDeadKey(
    raw: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::AppKeyCharacterError;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    if env.compose_app_dead_key('`', 'e') != Ok(Some('è'))
        || env.compose_app_dead_key('^', ' ') != Ok(Some('^'))
        || env.compose_app_dead_key('^', '3') != Ok(None)
        || env.compose_app_dead_key('`', '😀') != Err(AppKeyCharacterError::UnsupportedCompositionOperand)
    {
        return 2;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyAppDirectBytes(
    raw: *mut c_void,
    _: *mut c_void,
    direct: *mut c_void,
    slice: *mut c_void,
    heap: *mut c_void,
    empty: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::{android::DirectBytesError, Error};
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(direct), Some(slice), Some(heap), Some(empty), Some(wrong)) = (
        NonNull::new(direct), NonNull::new(slice), NonNull::new(heap), NonNull::new(empty), NonNull::new(wrong),
    ) else { return 2 };
    let called = core::cell::Cell::new(false);
    if unsafe { env.with_app_direct_bytes(direct, 3, |_| called.set(true)) }
        != Err(DirectBytesError::ByteBudget) || called.get()
    {
        return 3;
    }
    if unsafe { env.with_app_direct_bytes(direct, 4, |b| b == [0x12, 0x13, 0x14, 0x15]) } != Ok(true)
        || unsafe { env.with_app_direct_bytes(slice, 3, |b| b == [0x13, 0x14, 0x15]) } != Ok(true)
        || unsafe { env.with_app_direct_bytes(empty, 0, |b| b.is_empty()) } != Ok(true)
    {
        return 4;
    }
    if unsafe { env.with_app_direct_bytes(heap, 8, |_| called.set(true)) }
        != Err(DirectBytesError::Unavailable)
        || unsafe { env.with_app_direct_bytes(wrong, 8, |_| called.set(true)) }
            != Err(DirectBytesError::Jni(Error::UnexpectedJavaType("ByteBuffer")))
        || called.get()
    {
        return 5;
    }
    if unsafe { env.with_app_direct_bytes_mut(slice, 3, |_| called.set(true)) }
        != Err(DirectBytesError::ReadOnly)
        || unsafe { env.with_app_direct_bytes_mut(direct, 3, |_| called.set(true)) }
            != Err(DirectBytesError::ByteBudget)
        || called.get()
    {
        return 6;
    }
    // SAFETY: Java's synthetic buffer is exclusively held for this call;
    // the overlapping readonly view is not accessed during the write.
    if unsafe { env.with_app_direct_bytes_mut(direct, 4, |b| {
        b.copy_from_slice(&[0xa1, 0xa2, 0xa3, 0xa4]);
    }) }.is_err()
        || unsafe { env.with_app_direct_bytes_mut(empty, 0, |b| b.is_empty()) } != Ok(true)
    {
        return 7;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyAppByteRegion(
    raw: *mut c_void,
    _: *mut c_void,
    bytes: *mut c_void,
    ints: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(bytes), Some(ints)) = (NonNull::new(bytes), NonNull::new(ints)) else { return 2 };
    let mut out = [0x7b_u8; 8];
    if unsafe { env.byte_array_region_into(ints, 0, &mut out[..1]) }
        != Err(Error::UnexpectedJavaType("byte[]"))
        || unsafe { env.byte_array_region_into(bytes, 4, &mut out[..3]) } != Err(Error::ArrayTooLarge)
        || unsafe { env.byte_array_region_into(bytes, usize::MAX, &mut out[..1]) } != Err(Error::ArrayTooLarge)
        || out != [0x7b; 8]
    {
        return 3;
    }
    if unsafe { env.byte_array_region_into(bytes, 1, &mut out[1..5]) }.is_err()
        || unsafe { env.byte_array_region_into(bytes, 6, &mut []) }.is_err()
        || unsafe { env.byte_array_region_into(bytes, 7, &mut []) } != Err(Error::ArrayTooLarge)
        || out != [0x7b, 0, 0x80, 0xff, 0x41, 0x7b, 0x7b, 0x7b]
    {
        return 4;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyAppByteWrite(
    raw: *mut c_void,
    _: *mut c_void,
    bytes: *mut c_void,
    ints: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(bytes), Some(ints)) = (NonNull::new(bytes), NonNull::new(ints)) else { return 2 };
    if unsafe { env.byte_array_region_from(ints, 0, &[0x70]) }
        != Err(Error::UnexpectedJavaType("byte[]"))
        || unsafe { env.byte_array_region_from(bytes, 4, &[1, 2, 3]) } != Err(Error::ArrayTooLarge)
        || unsafe { env.byte_array_region_from(bytes, usize::MAX, &[1]) }
            != Err(Error::ArrayTooLarge)
        || unsafe { env.byte_array_region_from(bytes, 7, &[]) } != Err(Error::ArrayTooLarge)
        || unsafe { env.byte_array_region_from(bytes, 6, &[]) }.is_err()
    {
        return 3;
    }
    let mut check = [0; 6];
    if unsafe { env.byte_array_region_into(bytes, 0, &mut check) }.is_err() || check != [0x72; 6] {
        return 4;
    }
    if unsafe { env.byte_array_region_from(bytes, 2, &[0, 0x80, 0xff]) }.is_err() {
        return 5;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_makeJavaMotionPeer(
    raw: *mut c_void,
    _: *mut c_void,
    event: *mut c_void,
) -> *mut c_void {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return core::ptr::null_mut() };
    let Some(event) = NonNull::new(event) else { return core::ptr::null_mut() };
    let Ok(native) = (unsafe { env.copy_app_motion_event(event) }) else { return core::ptr::null_mut() };
    let borrow = native.event();
    let Some(motion) = borrow.motion() else { return core::ptr::null_mut() };
    let Ok(peer) = env.copy_native_motion_to_java(&motion) else {
        return core::ptr::null_mut();
    };
    peer.into_raw()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyMotionClassification(
    raw: *mut c_void,
    _: *mut c_void,
    event: *mut c_void,
    sdk_value: i32,
) -> i32 {
    use lutin_android_bridge::native::MotionClassification;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Some(event) = NonNull::new(event) else { return 2 };
    let Ok(native) = (unsafe { env.copy_app_motion_event(event) }) else { return 3 };
    let borrow = native.event();
    let Some(motion) = borrow.motion() else { return 4 };
    if sdk_value != 0 || motion.classification() != Some(MotionClassification::Unclassified) {
        return 5;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyAppSoftwareBitmap(
    raw: *mut c_void,
    _: *mut c_void,
    image: *mut c_void,
    alternative: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::{android::AppBitmapError, Error};
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(image), Some(alternative), Some(wrong)) =
        (NonNull::new(image), NonNull::new(alternative), NonNull::new(wrong)) else { return 2 };
    if unsafe { env.with_app_rgba_bitmap_rows(wrong, 1024, |_| true) }
        != Err(AppBitmapError::Bridge(Error::UnexpectedJavaType("Bitmap")))
        || unsafe { env.with_app_rgba_bitmap_rows(alternative, 1024, |_| true) }
            != Err(AppBitmapError::NotSoftwareRgba8888)
        || unsafe { env.with_app_rgba_bitmap_rows(image, 15, |_| true) }
            != Err(AppBitmapError::ByteLimit)
    {
        return 3;
    }
    let check = unsafe {
        env.with_app_rgba_bitmap_rows(image, 1024, |view| {
            view.width() == 2 && view.height() == 2
                && view.row(0) == Some(&[255, 0, 0, 255, 0, 255, 0, 255][..])
                && view.row(1) == Some(&[0, 0, 255, 255, 255, 255, 255, 255][..])
                && view.row(2).is_none()
        })
    };
    if check == Ok(true) { 0 } else { 4 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_exerciseBitmapUnwind(
    raw: *mut c_void,
    _: *mut c_void,
    bitmap: *mut c_void,
) -> i32 {
    use std::panic::{catch_unwind, panic_any, AssertUnwindSafe};
    const SENTINEL: u32 = 0x4c_42_88;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Some(bitmap) = NonNull::new(bitmap) else { return 2 };
    let outcome = catch_unwind(AssertUnwindSafe(|| unsafe {
        env.with_app_rgba_bitmap_rows(bitmap, 64, |view| {
            if view.row(0) == Some(&[0x12, 0x34, 0x56, 0xff][..]) {
                panic_any(SENTINEL);
            }
        })
    }));
    match outcome {
        Err(error) if error.downcast_ref::<u32>() == Some(&SENTINEL) => 0,
        _ => 3,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_editOwnBitmapRows(
    raw: *mut c_void,
    _: *mut c_void,
    writable: *mut c_void,
    immutable: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::AppBitmapError;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(writable), Some(immutable)) = (NonNull::new(writable), NonNull::new(immutable)) else { return 2 };
    let mut called = false;
    if unsafe { env.with_app_rgba_bitmap_rows_mut(immutable, 64, |_| called = true) }
        != Err(AppBitmapError::Immutable)
        || called
    {
        return 3;
    }
    if unsafe { env.with_app_rgba_bitmap_rows_mut(writable, 7, |_| called = true) }
        != Err(AppBitmapError::ByteLimit)
        || called
    {
        return 4;
    }
    let outcome = unsafe {
        env.with_app_rgba_bitmap_rows_mut(writable, 64, |mut view| {
            if view.width() != 2 || view.height() != 1 || view.row_mut(1).is_some()
                || view.row(0) != Some(&[255, 0, 0, 255, 0, 255, 0, 255][..])
            {
                return false;
            }
            let Some(row) = view.row_mut(0) else { return false };
            row[4..].copy_from_slice(&[0x34, 0x56, 0x78, 0xff]);
            true
        })
    };
    if outcome == Ok(true) { 0 } else { 5 }
}

thread_local! {
    static RETAINED_BITMAP_METADATA: std::cell::RefCell<Option<lutin_android_bridge::native::JavaHardwareBuffer>> =
        const { std::cell::RefCell::new(None) };
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_retainHardwareBitmapMetadata(
    raw: *mut c_void,
    _: *mut c_void,
    bitmap: *mut c_void,
    original: *mut c_void,
    software: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::AppBitmapError;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(bitmap), Some(original), Some(software)) =
        (NonNull::new(bitmap), NonNull::new(original), NonNull::new(software)) else { return 2 };
    if !matches!(
        unsafe { env.retain_app_bitmap_hardware_buffer(software) },
        Err(AppBitmapError::NotHardware)
    ) {
        return 3;
    }
    let Ok(expected) = (unsafe { env.retain_app_hardware_buffer(original) }) else { return 4 };
    let Ok(actual) = (unsafe { env.retain_app_bitmap_hardware_buffer(bitmap) }) else { return 5 };
    let Ok(Some(id)) = expected.allocation_id() else { return 6 };
    if actual.allocation_id() != Ok(Some(id)) || actual.describe() != expected.describe() {
        return 7;
    }
    RETAINED_BITMAP_METADATA.with(|slot| *slot.borrow_mut() = Some(actual));
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_inspectRetainedBitmapMetadata(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    let Some(owner) = RETAINED_BITMAP_METADATA.with(|slot| slot.borrow_mut().take()) else { return 1 };
    let layout = owner.describe();
    if layout.width != 3 || layout.height != 2 || layout.layers != 1 {
        return 2;
    }
    0
}

thread_local! {
    static RETAINED_JAVA_MOTION: std::cell::RefCell<Option<lutin_android_bridge::native::AppMotionSnapshot>> =
        const { std::cell::RefCell::new(None) };
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_copyOwnMotionEvent(
    raw: *mut c_void,
    _: *mut c_void,
    event: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(event), Some(wrong)) = (NonNull::new(event), NonNull::new(wrong)) else { return 2 };
    if !matches!(unsafe { env.copy_app_motion_event(wrong) }, Err(Error::UnexpectedJavaType("MotionEvent"))) {
        return 3;
    }
    // Only our synthetic app fixture, not an event intercepted or injected.
    let Ok(owned) = (unsafe { env.copy_app_motion_event(event) }) else { return 4 };
    let _ = RETAINED_JAVA_MOTION.with(|state| state.replace(Some(owned)));
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_inspectCopiedMotionEvent(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    // Java already recycled its own source event on this thread.
    let Some(owned) = RETAINED_JAVA_MOTION.with(|state| state.take()) else { return 1 };
    let borrowed = owned.event();
    if borrowed.key_snapshot().is_some() { return 10; }
    let Some(event) = borrowed.motion() else { return 2 };
    let (Some(now), Some(prior)) = (event.pointer(0), event.historical_pointer(0, 0)) else { return 3 };
    if event.pointer_count() != 1 || event.history_count() != 1
        || (now.x, now.y, now.pressure) != (5.25, 6.5, 0.75)
        || (prior.x, prior.y) != (3.5, 4.25)
        || event.time_nanos() != 1_020_000_000
        || event.historical_time_nanos(0) != Some(1_010_000_000)
    {
        return 4;
    }
    use lutin_android_bridge::native::{InputError, MotionAxis, MotionSampleTime};
    let mut values = [99.0; 6];
    let mut times = [-5; 2];
    let axes = [MotionAxis::X, MotionAxis::Y, MotionAxis::Pressure];
    let bad = [MotionSampleTime::Current, MotionSampleTime::Historical(1)];
    if !matches!(
        event.axes_batch_into(0, &bad, &axes, &mut values, &mut times),
        Err(InputError::HistoryOutOfRange)
    ) || values != [99.0; 6] || times != [-5; 2] {
        return 5;
    }
    let samples = [MotionSampleTime::Current, MotionSampleTime::Historical(0)];
    let Ok(batch) = event.axes_batch_into(0, &samples, &axes, &mut values, &mut times)
    else { return 6; };
    let mut single = [0.0; 3];
    let Ok(current) = event.axes_into(0, MotionSampleTime::Current, &axes, &mut single)
    else { return 7; };
    if values != [now.x, now.y, now.pressure, prior.x, prior.y, prior.pressure]
        || times != [1_020_000_000, 1_010_000_000]
        || batch.pointer_id != current.pointer_id || batch.tool != current.tool
        || batch.source != current.source || batch.button_state != current.button_state
    {
        return 8;
    }
    if event.axes_batch_into(0, &samples, &[], &mut [], &mut times).is_err()
        || times != [1_020_000_000, 1_010_000_000] {
        return 9;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_inspectContactChange(
    _: *mut c_void,
    _: *mut c_void,
    kind: i32,
    pointer_id: i32,
    index: i32,
) -> i32 {
    use lutin_android_bridge::native::MotionContactChange;
    let Some(owner) = RETAINED_JAVA_MOTION.with(|state| state.take()) else { return 1; };
    let borrowed = owner.event();
    let Some(event) = borrowed.motion() else { return 2; };
    let index = index as usize;
    let expected = match kind {
        0 => None,
        1 => Some(MotionContactChange::Pressed { pointer_id, index }),
        2 => Some(MotionContactChange::Released { pointer_id, index }),
        3 => Some(MotionContactChange::PointerCancelled { pointer_id, index }),
        4 => Some(MotionContactChange::GestureCancelled),
        _ => return 3,
    };
    if event.contact_change() == Ok(expected) { 0 } else { 4 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_inspectMultiMotionEvent(
    _: *mut c_void,
    _: *mut c_void,
    reversed: u8,
) -> i32 {
    use lutin_android_bridge::native::{InputError, MotionAxis, MotionSampleTime, PointerTool};
    let Some(owner) = RETAINED_JAVA_MOTION.with(|state| state.take()) else { return 1; };
    let borrowed = owner.event();
    let Some(event) = borrowed.motion() else { return 2; };
    if event.pointer_count() != 2 || event.history_count() != 1 {
        return 3;
    }
    let (first_index, second_index) = if reversed == 0 { (0, 1) } else { (1, 0) };
    if event.pointer_index(2) != Some(first_index)
        || event.pointer_index(8) != Some(second_index)
        || event.pointer_index(-1).is_some()
        || event.pointer_indices(&[8, 2, 8]) != Some([second_index, first_index, second_index])
    {
        return 23;
    }
    let axes = [MotionAxis::X, MotionAxis::Y, MotionAxis::Pressure];
    let samples = [MotionSampleTime::Historical(0), MotionSampleTime::Current];
    let mut values = [-9.0; 12];
    let mut times = [-3; 2];
    let mut pointers = [None; 2];
    if !matches!(
        event.axes_for_pointers_into(&[1, 2], &samples, &axes, &mut values, &mut times, &mut pointers),
        Err(InputError::PointerOutOfRange)
    ) || values != [-9.0; 12] || times != [-3; 2] || pointers != [None; 2] {
        return 4;
    }
    if !matches!(
        event.axes_for_pointer_ids_into(&[8, 3], &samples, &axes, &mut values, &mut times, &mut pointers),
        Err(InputError::PointerOutOfRange)
    ) || values != [-9.0; 12] || times != [-3; 2] || pointers != [None; 2] {
        return 24;
    }
    if event.axes_for_pointer_ids_into(&[8, 2], &samples, &axes, &mut values, &mut times, &mut pointers).is_err()
        || values != [43.5, 8.25, 0.5, 33.5, -1.75, 0.25, 45.5, 10.25, 0.625, 35.5, 0.25, 0.75]
        || times != [2_010_000_000, 2_020_000_000]
    {
        return 5;
    }
    let [Some(second), Some(first)] = pointers else { return 6; };
    if (second.pointer_id, first.pointer_id) != (8, 2)
        || second.tool != PointerTool::Finger || first.tool != PointerTool::Finger
        || second.source != first.source || second.button_state != first.button_state {
        return 7;
    }
    use lutin_android_bridge::native::MotionCoordinateSpaces;
    if event.coordinate_spaces(first_index) != Some(MotionCoordinateSpaces {
            local: [35.5, 0.25], display: [3.5, 4.25]
        })
        || event.coordinate_spaces(second_index) != Some(MotionCoordinateSpaces {
            local: [45.5, 10.25], display: [13.5, 14.25]
        })
        || event.coordinate_spaces(2).is_some()
    {
        return 19;
    }
    if event.historical_coordinate_spaces(first_index, 0) != Some(MotionCoordinateSpaces {
            local: [33.5, -1.75], display: [1.5, 2.25]
        })
        || event.historical_coordinate_spaces(second_index, 0) != Some(MotionCoordinateSpaces {
            local: [43.5, 8.25], display: [11.5, 12.25]
        })
        || event.historical_coordinate_spaces(2, 0).is_some()
        || event.historical_coordinate_spaces(0, 1).is_some()
    {
        return 20;
    }
    if event.metadata() != (lutin_android_bridge::native::NativeMotionMetadata {
        action: lutin_android_bridge::native::MotionAction::Move,
        source: 0x1002,
        device_id: 23,
        flags: 2,
        edge_flags: 5,
        meta_state: 1,
        button_state: 0,
        down_time_nanos: 2_000_000_000,
        event_time_nanos: 2_020_000_000,
        precision: [0.5, 2.0],
    }) {
        return 21;
    }
    0
}

thread_local! {
    static SURFACE_READER: std::cell::RefCell<Option<lutin_android_bridge::native::AppYuvReader>> =
        const { std::cell::RefCell::new(None) };
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_exportOwnSurface(
    raw: *mut c_void,
    _: *mut c_void,
) -> *mut c_void {
    use lutin_android_bridge::native::AppYuvReader;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return core::ptr::null_mut() };
    let Ok(mut owner) = AppYuvReader::new(12, 8, 2) else { return core::ptr::null_mut() };
    let (window, _) = owner.split();
    // SAFETY: app-private reader producer, still retained below. The Java
    // fixture checks ownership only; no producer writes or displays frames.
    let Ok(surface) = (unsafe { env.java_surface_from_native_window(window) })
    else { return core::ptr::null_mut() };
    let _ = SURFACE_READER.with(|state| state.replace(Some(owner)));
    surface.into_raw()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkOwnSurfaceImport(
    raw: *mut c_void,
    _: *mut c_void,
    surface: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(surface), Some(wrong)) = (NonNull::new(surface), NonNull::new(wrong)) else { return 2 };
    if unsafe { env.native_window_from_surface(wrong) }.is_ok() {
        return 3;
    }
    let Ok(mut window) = (unsafe { env.native_window_from_surface(surface) }) else { return 4 };
    if !matches!(window.dimensions(), Ok((12, 8, _))) {
        return 5;
    }
    use lutin_android_bridge::native::BufferRotation;
    if window.set_buffer_rotation(BufferRotation::Clockwise90).is_err() {
        return 6;
    }
    if window.set_buffer_rotation(BufferRotation::Identity).is_err() {
        return 7;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_closeOwnSurfaceFixture(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    let Some(mut owner) = SURFACE_READER.with(|state| state.take()) else { return 1 };
    // The Java fixture released its Surface. The app-owned reader still
    // owns the original producer; check geometry and release it locally.
    let (window, _) = owner.split();
    if matches!(window.dimensions(), Ok((12, 8, _))) { 0 } else { 2 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyFencedOwnYuvImage(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{NativeEventCounter, YuvFrameWaitError};
    use std::{num::NonZeroU64, os::fd::AsRawFd, time::{Duration, Instant}};
    SURFACE_READER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(reader) = slot.as_mut() else { return 1 };
        let (_, mut consumer) = reader.split();
        let expires = Instant::now() + Duration::from_millis(900);
        let pending = loop {
            match consumer.try_next_async() {
                Ok(Some(frame)) => break frame,
                Ok(None) if Instant::now() < expires => std::thread::sleep(Duration::from_millis(2)),
                Ok(None) => return 2,
                Err(_) => return 3,
            }
        };
        let Some(original_fence) = pending.acquire_fence_fd().map(|fd| fd.as_raw_fd()) else {
            return 4;
        };
        let Ok(mut cancel) = NativeEventCounter::new() else { return 5 };
        if cancel.sender().and_then(|sender| sender.notify(NonZeroU64::MIN)).is_err() {
            return 5;
        }
        let Err((pending, YuvFrameWaitError::Cancelled)) =
            pending.wait_into_ready_cancellable(Duration::ZERO, &cancel)
        else {
            return 6;
        };
        if pending.acquire_fence_fd().map(|fd| fd.as_raw_fd()) != Some(original_fence)
            || cancel.try_take().ok().flatten() != Some(NonZeroU64::MIN)
        {
            return 10;
        }
        let remaining = expires.saturating_duration_since(Instant::now());
        let mut frame = match pending.wait_into_ready_cancellable(remaining, &cancel) {
            Ok(frame) => frame,
            Err(_) => return 11,
        };
        match frame.view() {
            Ok(view) if view.sample(2, 2) == Some([41, 119, 173]) => 0,
            Ok(_) => 7,
            Err(_) => 8,
        }
    })
}


#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_exportOwnP010Surface(
    raw: *mut c_void,
    _: *mut c_void,
) -> *mut c_void {
    use lutin_android_bridge::native::{AndroidDataSpace, AppYuvReader};
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return core::ptr::null_mut() };
    let Ok(mut owner) = AppYuvReader::new_p010(32, 32, 2, AndroidDataSpace::from_raw(0))
    else { return core::ptr::null_mut() };
    let (window, _) = owner.split();
    // SAFETY: private producer remains owned below for the Java fixture.
    let Ok(surface) = (unsafe { env.java_surface_from_native_window(window) })
    else { return core::ptr::null_mut() };
    let _ = SURFACE_READER.with(|state| state.replace(Some(owner)));
    surface.into_raw()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyOwnP010Image(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{PackedRgba10, P010RgbaMatrix, YuvFrameWaitError};
    use std::time::{Duration, Instant};
    SURFACE_READER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(reader) = slot.as_mut() else { return 1 };
        let (_, mut consumer) = reader.split();
        let deadline = Instant::now() + Duration::from_millis(900);
        let mut pending = loop {
            match consumer.try_next_async() {
                Ok(Some(image)) => break image,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(2)),
                Ok(None) => return 2,
                Err(_) => return 3,
            }
        };
        let mut frame = loop {
            match pending.try_into_ready() {
                Ok(frame) => break frame,
                Err((owner, YuvFrameWaitError::Pending)) if Instant::now() < deadline => {
                    pending = owner;
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err((_, YuvFrameWaitError::Pending)) => return 4,
                Err(_) => return 5,
            }
        };
        if frame.timestamp_nanos() != Ok(1_235_000_000) { return 6; }
        let view = match frame.view_p010() {
            Ok(view) => view,
            Err(error) => {
                log::info!("LutinRS actual queued P010 view error: {error:?}");
                return 7;
            }
        };
        if view.dimensions() != (32, 32) || view.sample(32, 0).is_some()
            || view.sample(0, 0) != Some([64, 512, 512])
            || view.sample(9, 11) != Some([146, 529, 506])
            || view.sample(31, 31) != Some([312, 572, 497])
        {
            return 8;
        }
        let mut output = [0x123; 32 * 33];
        if view.to_rgba10(P010RgbaMatrix::Bt709Limited, &mut output, 33) != Ok(1055)
            || output[32] != 0x123 || output[1055] != 0x123
            || PackedRgba10::from_word(output[0]) != (PackedRgba10 { red: 0, green: 0, blue: 0, alpha: 3 })
        {
            return 9;
        }
        use lutin_android_bridge::native::{HardwareBuffer, HardwareBufferUsage, PixelFormat, YuvCrop};
        let tile = match view.subcrop(YuvCrop { left: 3, top: 5, right: 8, bottom: 9 }) {
            Ok(tile) => tile,
            Err(_) => return 11,
        };
        let mut target = match HardwareBuffer::allocate(
            5, 4, PixelFormat::Rgba1010102, HardwareBufferUsage::CpuReadWrite,
        ) {
            Ok(target) => target,
            Err(_) => return 12,
        };
        // SAFETY: fresh app-owned allocation with exclusive access and no GPU work.
        let Ok(mut write) = (unsafe { target.lock_write() }) else { return 13 };
        if tile.to_hardware_rgba10(P010RgbaMatrix::Bt709Limited, &mut write).is_err()
            || write.unlock_sync().is_err()
        {
            return 14;
        }
        // SAFETY: all visible packed pixels were written and unlocked synchronously.
        let Ok(read) = (unsafe { target.lock_read() }) else { return 15 };
        for row in 0..4 {
            let Some(bytes) = read.row(row) else { return 16 };
            let expected = &output[(row + 5) * 33 + 3..(row + 5) * 33 + 8];
            if bytes.len() != 20 || bytes.as_chunks::<4>().0.iter().copied()
                .map(u32::from_le_bytes).ne(expected.iter().copied())
            {
                return 16;
            }
        }
        if read.unlock_sync().is_err() { return 17; }
        log::info!("LutinRS verified native P010 odd tile writes exact RGBA10 hardware words");
        drop(frame);
        let empty = matches!(consumer.try_next(), Ok(None));
        if empty { 0 } else { 10 }
    })
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_closeOwnP010Fixture(
    _: *mut c_void,
    _: *mut c_void,
) {
    let _ = SURFACE_READER.with(|state| state.take());
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyLongArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 841 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 842 };
    let mut region = [-77; 2];
    if unsafe { env.long_array_region_into(wrong, 0, &mut region) } != Err(Error::UnexpectedJavaType("long[]"))
        || unsafe { env.long_array_region_from(wrong, 0, &[9]) } != Err(Error::UnexpectedJavaType("long[]"))
        || unsafe { env.long_array_region_into(values, 3, &mut region) } != Err(Error::ArrayTooLarge)
        || region != [-77; 2]
    {
        return 843;
    }
    if unsafe { env.long_array_region_into(values, 1, &mut region) }.is_err()
        || region != [0x2_0000_0001, -0x3_0000_0002]
    {
        return 844;
    }
    let new_pair = [i64::MIN + 7, 0x1_0000_0003];
    if unsafe { env.long_array_region_from(values, 3, &new_pair) } != Err(Error::ArrayTooLarge)
        || unsafe { env.long_array_region_from(values, 0, &[]) }.is_err()
        || unsafe { env.long_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.long_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.long_array_region_into(values, 5, &mut []) } != Err(Error::ArrayTooLarge)
        || unsafe { env.long_array_region_from(values, 1, &new_pair) }.is_err()
    {
        return 845;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyIntArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 881 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 882 };
    let mut region = [-77; 2];
    if unsafe { env.int_array_region_into(wrong, 0, &mut region) } != Err(Error::UnexpectedJavaType("int[]"))
        || unsafe { env.int_array_region_from(wrong, 0, &[9]) } != Err(Error::UnexpectedJavaType("int[]"))
        || unsafe { env.int_array_region_into(values, 3, &mut region) } != Err(Error::ArrayTooLarge)
        || region != [-77; 2]
    {
        return 883;
    }
    if unsafe { env.int_array_region_into(values, 1, &mut region) }.is_err()
        || region != [0x6000_0001, -0x5000_0002]
    {
        return 884;
    }
    let new_pair = [i32::MIN + 9, 0x7000_0007];
    if unsafe { env.int_array_region_from(values, 3, &new_pair) } != Err(Error::ArrayTooLarge)
        || unsafe { env.int_array_region_from(values, 0, &[]) }.is_err()
        || unsafe { env.int_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.int_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.int_array_region_into(values, 5, &mut []) } != Err(Error::ArrayTooLarge)
        || unsafe { env.int_array_region_from(values, 1, &new_pair) }.is_err()
    {
        return 885;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyShortArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 891 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 892 };
    let mut region = [-77; 2];
    if unsafe { env.short_array_region_into(wrong, 0, &mut region) } != Err(Error::UnexpectedJavaType("short[]"))
        || unsafe { env.short_array_region_from(wrong, 0, &[9]) } != Err(Error::UnexpectedJavaType("short[]"))
        || unsafe { env.short_array_region_into(values, 3, &mut region) } != Err(Error::ArrayTooLarge)
        || region != [-77; 2]
    {
        return 893;
    }
    if unsafe { env.short_array_region_into(values, 1, &mut region) }.is_err()
        || region != [0x6001, -0x5002]
    {
        return 894;
    }
    let new_pair = [i16::MIN + 9, 0x7007];
    if unsafe { env.short_array_region_from(values, 3, &new_pair) } != Err(Error::ArrayTooLarge)
        || unsafe { env.short_array_region_from(values, 0, &[]) }.is_err()
        || unsafe { env.short_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.short_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.short_array_region_into(values, 5, &mut []) } != Err(Error::ArrayTooLarge)
        || unsafe { env.short_array_region_from(values, 1, &new_pair) }.is_err()
    {
        return 895;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyCharArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 911 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 912 };
    let mut region = [0xbbbb; 2];
    if unsafe { env.char_array_region_into(wrong, 0, &mut region) } != Err(Error::UnexpectedJavaType("char[]"))
        || unsafe { env.char_array_region_from(wrong, 0, &[9]) } != Err(Error::UnexpectedJavaType("char[]"))
        || unsafe { env.char_array_region_into(values, 3, &mut region) } != Err(Error::ArrayTooLarge)
        || region != [0xbbbb; 2]
    {
        return 913;
    }
    if unsafe { env.char_array_region_into(values, 1, &mut region) }.is_err()
        || region != [0xd83d, 0xde80]
    {
        return 914;
    }
    let new_pair = [0xd800, 0];
    if unsafe { env.char_array_region_from(values, 3, &new_pair) } != Err(Error::ArrayTooLarge)
        || unsafe { env.char_array_region_from(values, 0, &[]) }.is_err()
        || unsafe { env.char_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.char_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.char_array_region_into(values, 5, &mut []) } != Err(Error::ArrayTooLarge)
        || unsafe { env.char_array_region_from(values, 1, &new_pair) }.is_err()
    {
        return 915;
    }
    0
}




#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyFloatArrayRegion(
    raw: *mut c_void,
    _: *mut c_void,
    values: *mut c_void,
    empty: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(values), Some(empty)) = (NonNull::new(values), NonNull::new(empty)) else { return 2 };
    // Signatures in the synthetic Java fixture use float[] for both refs.
    let mut short = [-77.0f32; 2];
    if unsafe { env.float_array_into(values, &mut short) } != Err(Error::ArrayTooLarge)
        || short != [-77.0; 2] {
        return 3;
    }
    let mut result = [-77.0f32; 5];
    if unsafe { env.float_array_into(empty, &mut result) } != Ok(0) || result != [-77.0; 5] {
        return 4;
    }
    if unsafe { env.float_array_into(values, &mut result) } != Ok(3)
        || result.map(f32::to_bits) != [
            59.94f32.to_bits(), (-0.0f32).to_bits(), 144.0f32.to_bits(), (-77.0f32).to_bits(), (-77.0f32).to_bits(),
        ] {
        return 5;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_compareWindowBounds(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void,
    maximum: u8, left: i32, top: i32, right: i32, bottom: i32,
) -> u8 {
    use lutin_android_bridge::raw::android::AppWindowBoundsKind;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 0; };
    let Some(activity) = NonNull::new(activity) else { return 0; };
    let Ok(Some(main)) = env.android_main_thread() else { return 0; };
    let kind = if maximum == 0 { AppWindowBoundsKind::Current } else { AppWindowBoundsKind::Maximum };
    let Ok(Some(bounds)) = (unsafe { main.app_window_bounds(activity, kind) }) else { return 0; };
    u8::from(bounds.edges() == [left, top, right, bottom]
        && i64::from(bounds.width_pixels()) == i64::from(right) - i64::from(left)
        && i64::from(bounds.height_pixels()) == i64::from(bottom) - i64::from(top))
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkStableWindowLayoutNative(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void,
    left: i32, top: i32, right: i32, bottom: i32,
    inset_left: i32, inset_top: i32, inset_right: i32, inset_bottom: i32,
) -> u8 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 0; };
    let Some(activity) = NonNull::new(activity) else { return 0; };
    let Ok(Some(main)) = env.android_main_thread() else { return 0; };
    let Ok(Some(layout)) = (unsafe { main.app_current_window_layout(activity) }) else { return 0; };
    let insets = layout.stable_system_insets;
    u8::from(layout.bounds.edges() == [left, top, right, bottom]
        && [insets.left, insets.top, insets.right, insets.bottom] == [inset_left, inset_top, inset_right, inset_bottom])
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_ownDisplayModeReceipt(
    raw: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i64 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return -1 };
    let Some(activity) = NonNull::new(activity) else { return -2 };
    // The disposable fixture calls this with its active Activity.
    let Ok(Some(modes)) = (unsafe { env.app_display_modes(activity) }) else { return -3 };
    if modes.is_empty() {
        return -4;
    }
    let mut receipt = modes.len() as u64;
    for row in modes {
        for word in [
            row.id as u32, row.width_pixels as u32, row.height_pixels as u32, row.refresh_hz.to_bits(),
        ] {
            receipt = receipt.wrapping_mul(1_000_003) ^ u64::from(word);
        }
        let Some(alternatives) = row.seamless_refresh_hz else { return -5 };
        receipt = receipt.wrapping_mul(1_000_003) ^ alternatives.len() as u64;
        for rate in alternatives {
            receipt = receipt.wrapping_mul(1_000_003) ^ u64::from(rate.to_bits());
        }
    }
    (receipt & i64::MAX as u64) as i64
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_hintOwnWindowPreallocation(
    raw: *mut c_void, _: *mut c_void, surface: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::NativeWindowPreallocation;
    let (Ok(env), Some(surface)) = (unsafe { Env::from_raw(raw) }, NonNull::new(surface))
        else { return 1; };
    let Ok(mut window) = (unsafe { env.native_window_from_surface(surface) }) else { return 2; };
    let Ok(before @ (8, 6, _)) = window.dimensions() else { return 3; };
    if window.hint_preallocate_buffers(47) != Ok(NativeWindowPreallocation::OverPixelBudget { pixels: 48 })
        || window.hint_preallocate_buffers(48) != Ok(NativeWindowPreallocation::HintIssued { width: 8, height: 6 })
        || window.dimensions() != Ok(before)
    {
        return 4;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_postOwnWindowRedraw(
    raw: *mut c_void,
    _: *mut c_void,
    surface: *mut c_void,
    update: u8,
) -> i32 {
    use lutin_android_bridge::native::{PixelFormat, PixelRect};
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 31 };
    let Some(surface) = NonNull::new(surface) else { return 32 };
    let Ok(mut window) = (unsafe { env.native_window_from_surface(surface) }) else { return 33 };
    let Some(requested) = PixelRect::new(2, 1, 5, 3) else { return 70 };
    let Ok(mut locked) = window.lock_dirty(requested) else { return 34 };
    let layout = locked.layout();
    if (layout.width(), layout.height(), layout.format()) != (8, 6, PixelFormat::Rgba8888) {
        return 35;
    }
    let Some(actual) = locked.redraw_rect() else { return 36 };
    if !actual.covers(requested) {
        return 37;
    }
    let full = actual.x().len() == layout.width() && actual.y().len() == layout.height();
    if update == 0 {
        const STRIDE: usize = 36;
        let mut source = [0xde; 6 * STRIDE - 4];
        for y in 0..6 {
            for x in 0..8 {
                let at = y * STRIDE + x * 4;
                source[at..at + 4].copy_from_slice(&[10, 20, 30, 255]);
            }
        }
        if locked.write_redraw_from_frame(&source[..source.len() - 1], STRIDE).is_ok() {
            return 38;
        }
        if locked.write_redraw_from_frame(&source, STRIDE).is_err() {
            return 39;
        }
    } else {
        let row = actual.x().len() * 4;
        let stride = row + 4;
        // `covers(requested)` already implies a non-empty rectangle; checking
        // again keeps this `extern "system"` frame free of an underflow panic.
        let Some(last_row) = actual.y().len().checked_sub(1) else { return 71 };
        let mut pixels = vec![0xee; last_row * stride + row];
        for (iy, y) in actual.y().enumerate() {
            for (ix, x) in actual.x().enumerate() {
                let at = iy * stride + ix * 4;
                pixels[at..at + 4].copy_from_slice(
                    if requested.x().contains(&x) && requested.y().contains(&y) {
                        &[50, 60, 70, 255]
                    } else {
                        &[10, 20, 30, 255]
                    },
                );
            }
        }
        let Some(other) = PixelRect::new(0, 0, 1, 1) else { return 70 };
        if locked.write_redraw_from_tile(other, &pixels, stride).is_ok()
            || locked.write_redraw_from_tile(actual, &pixels[..pixels.len() - 1], stride).is_ok()
            || locked.write_redraw_from_tile(actual, &pixels, stride).is_err()
        {
            return 40;
        }
    }
    if locked.post().is_err() {
        return 41;
    }
    i32::from(full)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_postOwnWindowUniform(
    raw: *mut c_void, _: *mut c_void, surface: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{PixelFormat, PixelRect};
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return -1 };
    let Some(surface) = NonNull::new(surface) else { return -2 };
    let Ok(mut window) = (unsafe { env.native_window_from_surface(surface) }) else { return -3 };
    let Some(requested) = PixelRect::new(5, 2, 8, 5) else { return -11 };
    let Ok(mut locked) = window.lock_dirty(requested) else { return -4 };
    let layout = locked.layout();
    let Some(actual) = locked.redraw_rect() else { return -5 };
    if (layout.width(), layout.height(), layout.format()) != (8, 6, PixelFormat::Rgba8888)
        || !actual.covers(requested) || locked.fill_rgba8888_redraw([90, 100, 110, 255]).is_err()
    {
        return -6;
    }
    let (Some(outside_layout), Some(overlay)) =
        (PixelRect::new(7, 3, 9, 5), PixelRect::new(6, 3, 8, 5))
    else {
        return -11;
    };
    if locked.fill_rgba8888_region(outside_layout, [210, 220, 230, 255]).is_ok() {
        return -8;
    }
    if !actual.x().contains(&0) || !actual.y().contains(&0) {
        let Some(outside_redraw) = PixelRect::new(0, 0, 1, 1) else { return -11 };
        if locked.fill_rgba8888_region(outside_redraw, [210, 220, 230, 255]).is_ok() {
            return -9;
        }
    }
    if locked.fill_rgba8888_region(overlay, [130, 140, 150, 255]).is_err() {
        return -10;
    }
    if locked.post().is_err() { return -7; }
    let (x, y) = (actual.x(), actual.y());
    i32::try_from(x.start | (y.start << 4) | (x.end << 8) | (y.end << 12)).unwrap_or(-11)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkSurfaceTextureProducer(
    raw: *mut c_void,
    _: *mut c_void,
    texture: *mut c_void,
    wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let (Some(texture), Some(wrong)) = (NonNull::new(texture), NonNull::new(wrong)) else { return 2 };
    if !matches!(
        unsafe { env.open_app_surface_texture(wrong) },
        Err(Error::UnexpectedJavaType("SurfaceTexture"))
    ) {
        return 3;
    }
    // The synthetic detached app consumer stays owned by Java; we
    // observe producer metadata only, without EGL, frames or pixel reads.
    let Ok(producer) = (unsafe { env.open_app_surface_texture(texture) }) else { return 4 };
    if matches!(producer.window().dimensions(), Ok((14, 10, _))) { 0 } else { 5 }
}

// Isolated private-service ART fixture; all session operations occur on the
// app's main thread. The normal application never starts this probe.
mod private_service_probe;

// Isolated positive ART fixture: only resolve metadata in its own package.
#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_checkProtectedBinding(
    env: *mut c_void,
    _class: *mut c_void,
    context: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::{PrivateServiceResolution, VoipBindingReadiness};
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(env) }) else {
        return 1;
    };
    let Some(context) = NonNull::new(context) else {
        return 2;
    };
    if unsafe {
        env.inspect_voip_binding_service(context, "dev.lutinrs.bindingprobe.InertConnectionService")
    } != Ok(VoipBindingReadiness::Ready)
    {
        return 3;
    }
    let private = "dev.lutinrs.bindingprobe.InertPrivateService";
    let exported = "dev.lutinrs.bindingprobe.InertConnectionService";
    if unsafe { env.resolve_private_service(context, private) } != Ok(PrivateServiceResolution::Ready)
        || unsafe { env.resolve_private_service(context, exported) } != Ok(PrivateServiceResolution::Exported)
        || unsafe { env.resolve_private_service(context, "dev.lutinrs.bindingprobe.MissingService") } != Ok(PrivateServiceResolution::Unavailable)
        || unsafe { env.resolve_private_service(context, "dev.notourpackage.Worker") } != Err(Error::InvalidComponentName)
    {
        return 6;
    }
    let Ok(account) = (unsafe { env.prepare_voip_account(context, "not-registered", "CI probe") }) else {
        return 4;
    };
    // The disposable package has never registered this account. Querying
    // exact membership is read-only and must not register or bind it.
    if unsafe { account.is_reported_registered(context) } == Ok(false) {
        0
    } else {
        5
    }
}

fn verify_voip_handshake(
    vm: &Vm<'_>,
    env: &Env<'_>,
    activity: NonNull<c_void>,
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::{
        raw::android::VoipHandshakeError,
        telecom::{
            AppCallSession, CallDirection, CallOrigin, CallPhase, CallTransition, Completion,
        },
    };
    let loader = unsafe { env.activity_class_loader(activity) }?;
    let native = binding::NativeBinding {
        method: ACCEPT_BOOLEAN,
        function: NonNull::new(voip_fixture_ack as *mut c_void).ok_or("null fixture consumer")?,
    };
    let dex = include_bytes!(concat!(env!("OUT_DIR"), "/voip-consumer.dex"));
    let class = unsafe {
        binding::bind_embedded(
            env,
            Some(loader.as_raw()),
            &BOOLEAN_CONSUMER_SPEC,
            dex,
            &[native],
        )
    }?;
    let (true_before, false_before) = FIXTURE_ACKS.with(|cell| cell.get());
    let mut session = AppCallSession::new(CallDirection::Incoming)?;
    session.platform_ready(true)?;
    let answer = session.begin(CallOrigin::Platform, CallTransition::Answer)?;
    let consumer = unsafe { class.alloc_instance() }?;
    let raw = NonNull::new(consumer.as_raw()).ok_or("null Consumer")?;
    let mut ack = unsafe { env.retain_voip_handshake(vm, raw, &session, answer) }?;
    drop(consumer);
    let mut wrong = AppCallSession::new(CallDirection::Incoming)?;
    wrong.platform_ready(true)?;
    wrong.begin(CallOrigin::Platform, CallTransition::Answer)?;
    if !matches!(
        ack.acknowledge(env, &mut wrong, true),
        Err(VoipHandshakeError::WrongTransaction)
    ) {
        return Err("cross-session handshake accepted".into());
    }
    if ack.acknowledge(env, &mut session, true)? != Completion::Applied(CallPhase::Active)
        || !matches!(
            ack.acknowledge(env, &mut session, true),
            Err(VoipHandshakeError::AlreadyAttempted)
        )
    {
        return Err("incorrect once-only answer handshake".into());
    }
    let hold = session.begin(CallOrigin::Platform, CallTransition::Hold)?;
    let consumer = unsafe { class.alloc_instance() }?;
    let raw = NonNull::new(consumer.as_raw()).ok_or("null Consumer")?;
    let mut ack = unsafe { env.retain_voip_handshake(vm, raw, &session, hold) }?;
    drop(consumer);
    if ack.acknowledge(env, &mut session, false)? != Completion::Rejected(CallPhase::Active) {
        return Err("incorrect rejection handshake".into());
    }
    let late = session.begin(CallOrigin::Platform, CallTransition::Hold)?;
    let consumer = unsafe { class.alloc_instance() }?;
    let raw = NonNull::new(consumer.as_raw()).ok_or("null Consumer")?;
    let mut ack = unsafe { env.retain_voip_handshake(vm, raw, &session, late) }?;
    drop(consumer);
    session.expire(late.id())?;
    if !matches!(
        ack.acknowledge(env, &mut session, true),
        Err(VoipHandshakeError::WrongTransaction)
    ) || FIXTURE_ACKS.with(|cell| cell.get()) != (true_before + 1, false_before + 1)
    {
        return Err("late or duplicate Consumer callback".into());
    }
    log::info!("LutinRS verified synthetic VoIP Boolean handshake");
    Ok(())
}

extern "system" fn handler_run(ptr: *mut c_void, _this: *mut c_void) {
    // SAFETY: Android supplies the Handler callback's current frame.
    let main = unsafe { Env::from_raw(ptr) }
        .and_then(|env| env.android_main_thread().map(|guard| guard.is_some()));
    if main == Ok(true) {
        log::info!("LutinRS verified app main Handler callback");
    } else {
        log::error!("Handler callback did not execute on main Looper");
    }
}

extern "system" fn do_frame(ptr: *mut c_void, _this: *mut c_void, frame_time_nanos: i64) {
    // SAFETY: Android supplies the frame callback's current JNIEnv.
    let main = unsafe { Env::from_raw(ptr) }
        .and_then(|env| env.android_main_thread().map(|guard| guard.is_some()));
    if main == Ok(true) && frame_time_nanos > 0 {
        log::info!("LutinRS verified main Looper frame callback");
    } else {
        log::error!("Android frame callback did not satisfy the fixture");
    }
}

extern "system" fn run(ptr: *mut c_void, this: *mut c_void) {
    // SAFETY: Android supplies the callback's current JNIEnv.
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let env = unsafe { Env::from_raw(ptr) }?;
        let main = env
            .android_main_thread()?
            .ok_or("not on Android main Looper")?;
        let callback = NonNull::new(this).ok_or("null Runnable reference")?;
        // SAFETY: this is the generated app-owned Runnable instance.
        let loader =
            unsafe { env.object_class_loader(callback) }?.ok_or("missing callback loader")?;
        let native = binding::NativeBinding {
            method: DO_FRAME,
            function: NonNull::new(do_frame as *mut c_void).ok_or("null frame callback")?,
        };
        // SAFETY: same trusted build declaration, app-owned parent and
        // exact doFrame(J)V native signature. One frame only.
        let class = unsafe {
            binding::bind_embedded(
                &env,
                Some(loader.as_raw()),
                &FRAME_SPEC,
                FRAME_DEX,
                &[native],
            )
        }?;
        let frame = unsafe { class.alloc_instance() }?;
        unsafe { main.post_frame_callback(&frame) }?;
        // App-owned one-shot Handler callback; same identity used to cancel
        // an initial delayed request before posting the immediate one.
        let handler_native = binding::NativeBinding {
            method: RUN_HANDLER,
            function: NonNull::new(handler_run as *mut c_void).ok_or("null Handler callback")?,
        };
        let handler_class = unsafe {
            binding::bind_embedded(
                &env,
                Some(loader.as_raw()),
                &HANDLER_SPEC,
                HANDLER_DEX,
                &[handler_native],
            )
        }?;
        let callback = unsafe { handler_class.alloc_instance() }?;
        let handler = env.app_main_handler()?;
        if !unsafe { handler.post_delayed(&callback, std::time::Duration::from_millis(10)) }? {
            return Err("could not enqueue Handler fixture".into());
        }
        unsafe { handler.remove(&callback) }?;
        if !unsafe { handler.post(&callback) }? {
            return Err("could not re-post Handler fixture".into());
        }
        Ok(())
    })();
    if let Err(error) = result {
        log::error!("Runnable frame setup failed: {error:?}");
        return;
    }
    log::info!("LutinRS verified Android main Looper");
    log::info!("Android delivered Runnable.run() to Rust");
}

// This symbol is used only by the disposable cloud-test APK's generated
// non-exported manifest receiver. No untrusted Intent contents are read.
#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_CloudReceiver_onReceive(
    ptr: *mut c_void,
    _this: *mut c_void,
    _context: *mut c_void,
    raw_intent: *mut c_void,
) {
    // SAFETY: Android supplies the live callback frame and Intent. Only the
    // fixed synthetic test keys from this app-local sender are considered.
    let result = (|| -> Result<bool, lutin_android_bridge::raw::Error> {
        let env = unsafe { Env::from_raw(ptr) }?;
        let Some(raw_intent) = NonNull::new(raw_intent) else {
            return Ok(false);
        };
        let intent = unsafe { env.borrow_intent(raw_intent) }?;
        Ok(
            intent.action()?.as_deref() == Some("dev.lutinrs.SMOKE_RECEIVER")
                && intent.string_extra("lutinrs-receiver-text")?.as_deref() == Some("fixture")
                && intent.int_extra("lutinrs-receiver-int", 0)? == -17
                && intent.long_extra("lutinrs-receiver-long", 0)? == i64::MIN
                && intent.float_extra("lutinrs-receiver-float", 0.0)? == -2.25
                && intent.double_extra("lutinrs-receiver-double", 0.0)? == 0.125
                && intent
                    .byte_array_extra("lutinrs-receiver-bytes", 4)?
                    .as_deref()
                    == Some(&[0, 127, 128, 255])
                && intent.string_array_extra("lutinrs-receiver-strings", 3, 3)?
                    == Some(vec![Some("🦀".into()), None, Some("字".into())])
                && intent
                    .int_array_extra("lutinrs-receiver-ints", 2)?
                    .as_deref()
                    == Some(&[i32::MIN, i32::MAX])
                && intent
                    .long_array_extra("lutinrs-receiver-longs", 2)?
                    .as_deref()
                    == Some(&[i64::MIN, i64::MAX])
                && intent.bool_extra("lutinrs-receiver-bool", false)?,
        )
    })();
    if result != Ok(true) {
        log::error!("App-local receiver payload was not verified");
        return;
    }
    log::info!("LutinRS verified typed app-local Intent payload");
    log::info!("Android delivered app-local manifest receiver to Rust");
}

// Smoke harness only: never allow the synthetic motion flag on physical
// hardware. Android NDK's public system property API reads one emulator
// boolean, not hardware serials or other device identifiers.
#[link(name = "c")]
unsafe extern "C" {
    fn __system_property_get(name: *const core::ffi::c_char, out: *mut core::ffi::c_char) -> i32;
}
fn is_virtual_smoke_device() -> bool {
    const PROPERTY_VALUE_MAX: usize = 92;
    let mut value = [0u8; PROPERTY_VALUE_MAX];
    // SAFETY: fixed property name, API's documented minimum buffer capacity.
    let len =
        unsafe { __system_property_get(c"ro.kernel.qemu".as_ptr(), value.as_mut_ptr().cast()) };
    len == 1 && value[0] == b'1'
}
fn verify_virtual_motion_sensor(
    env: &Env<'_>,
    activity: NonNull<c_void>,
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        MotionSample, MotionSampleWithAccuracy, MotionSampling, MotionSensor, MotionSensorSelection,
        NativeLooper, PollEvent, SensorError, TimerClock,
    };
    use std::time::{Duration, Instant};
    // SAFETY: own app Context. No sensor sampling on a real device by
    // default: CI alone supplies a synthetic virtual-sensor test flag.
    let sensors = unsafe { env.sensor_manager(activity) }?;
    let explicit_selection = env.android_api_level()? >= 29;
    std::thread::spawn(move || -> Result<(), String> {
        use lutin_android_bridge::native::DirectMotionChannelError;
        if !matches!(
            sensors.open_inactive_direct_channel(MotionSensor::Accelerometer, 0),
            Err(DirectMotionChannelError::InvalidCapacity)
        ) {
            return Err("direct motion channel accepted an empty record region".into());
        }
        match sensors.open_inactive_direct_channel(MotionSensor::Accelerometer, 8) {
            Ok(Some(channel)) => {
                if channel.record_capacity() != 8 {
                    return Err("inactive sensor direct channel had unexpected capacity".into());
                }
                channel.close();
                log::info!("LutinRS verified native inactive direct motion channel ownership");
            }
            Ok(None) => log::info!("LutinRS virtual motion sensor has no shared-memory direct transport"),
            Err(DirectMotionChannelError::Native(_)) => {
                log::info!("LutinRS Android refused an inactive direct motion channel");
            }
            Err(error) => return Err(error.to_string()),
        }
        let mut owner = NativeLooper::prepare().map_err(|e| e.to_string())?;
        let mut queue = sensors.open(&mut owner).map_err(|e| e.to_string())?;
        let capability = queue
            .capabilities(MotionSensor::Accelerometer)
            .map_err(|e| e.to_string())?;
        use lutin_android_bridge::native::MotionReportingMode;
        let properties = queue.properties(MotionSensor::Accelerometer).map_err(|e| e.to_string())?;
        if properties.reporting_mode != MotionReportingMode::Continuous {
            return Err("unexpected reporting mode for the virtual accelerometer".into());
        }
        log::info!("LutinRS verified native virtual motion properties before sensor registration");
        if !matches!(queue.set_streaming_period(MotionSensor::Accelerometer, Duration::from_millis(35)), Err(SensorError::InactiveSensor)) {
            return Err("sensor period changed without a registration".into());
        }
        let timing = queue
            .enable_with_timing(
                MotionSensor::Accelerometer,
                MotionSampling {
                    period: Duration::from_millis(20),
                    max_report_latency: Duration::from_millis(10),
                },
            )
            .map_err(|e| e.to_string())?;
        if timing.period < Duration::from_millis(20)
            || capability
                .minimum_period
                .is_some_and(|min| timing.period < min)
            || timing.max_report_latency != Duration::from_millis(10)
        {
            return Err("native motion timing normalization".into());
        }
        if !matches!(queue.set_streaming_period(MotionSensor::Accelerometer, Duration::from_millis(35)), Err(SensorError::StreamingOnly)) {
            return Err("sensor period changed a batched registration".into());
        }
        let deadline = Instant::now() + Duration::from_millis(1500);
        let mut samples = [MotionSample::default(); 16];
        let mut received = false;
        while Instant::now() < deadline {
            let poll = queue
                .poll_once(Duration::from_millis(100))
                .map_err(|e| e.to_string())?;
            if let PollEvent::SensorQueue { token } = poll.event {
                if token == queue.token() {
                    let batch = queue.read_batch(&mut samples).map_err(|e| e.to_string())?;
                    if batch.samples > 0 {
                        received = samples[..batch.samples]
                            .iter()
                            .all(|x| x.sensor == MotionSensor::Accelerometer);
                        break;
                    }
                }
            }
        }
        if !received {
            return Err("virtual motion sensor queue no events".into());
        }
        if !queue.disable(MotionSensor::Accelerometer).map_err(|e| e.to_string())? {
            return Err("expected active virtual sensor before restart".into());
        }
        let start = TimerClock::BootTime.now().map_err(|e| e.to_string())?;
        let start = i64::try_from(start.as_nanos()).map_err(|e| e.to_string())?;
        if explicit_selection {
            let kind = MotionSensor::Accelerometer;
            let requested = MotionSampling {
                period: Duration::from_millis(20),
                max_report_latency: Duration::ZERO,
            };
            let wake = sensors.preflight(kind, MotionSensorSelection::WakeUp)
                .map_err(|e| e.to_string())?;
            if wake.is_none() && (!matches!(
                queue.enable_with_selection(kind, MotionSensorSelection::WakeUp, requested),
                Err(SensorError::Unavailable)
            ) || queue.disable(kind).map_err(|e| e.to_string())?) {
                return Err("missing wake-up sensor silently changed queue registration".into());
            }
            let nonwake = sensors.preflight(kind, MotionSensorSelection::NonWakeUp)
                .map_err(|e| e.to_string())?.ok_or("virtual accelerometer has no non-wake variant")?;
            if nonwake.properties.wake_up_sensor {
                return Err("non-wake preflight selected a wake-up sensor".into());
            }
            queue.enable_with_selection(kind, MotionSensorSelection::NonWakeUp, requested)
                .map_err(|e| e.to_string())?;
            if queue.properties(kind).map_err(|e| e.to_string())? != nonwake.properties
                || queue.capabilities(kind).map_err(|e| e.to_string())? != nonwake.capabilities {
                return Err("active motion metadata mismatched registration preflight".into());
            }
            if !matches!(queue.enable_with_selection(kind, MotionSensorSelection::PlatformDefault, requested),
                Err(SensorError::AlreadyEnabled)) {
                return Err("explicit registration allowed a second variant of the same kind".into());
            }
        } else {
            queue.enable(MotionSensor::Accelerometer, Duration::from_millis(20))
                .map_err(|e| e.to_string())?;
        }
        let slower = Duration::from_millis(35);
        let requested = queue.set_streaming_period(MotionSensor::Accelerometer, slower)
            .map_err(|e| e.to_string())?;
        if requested < slower || queue.set_streaming_period(MotionSensor::Accelerometer, slower)
            .map_err(|e| e.to_string())? != requested {
            return Err("native streaming period was not consistently applied".into());
        }
        let deadline = Instant::now() + Duration::from_millis(1500);
        let mut restarted = false;
        let mut annotated = [MotionSampleWithAccuracy::default(); 16];
        while Instant::now() < deadline {
            let poll = queue.poll_once(Duration::from_millis(100)).map_err(|e| e.to_string())?;
            if let PollEvent::SensorQueue { token } = poll.event {
                if token == queue.token() {
                    let batch = queue.read_batch_with_accuracy(&mut annotated).map_err(|e| e.to_string())?;
                    if batch.samples > 0 {
                        restarted = annotated[..batch.samples].iter()
                                                        .all(|reading| {
                                let sample = reading.sample;
                                sample.sensor == MotionSensor::Accelerometer
                                    && sample.timestamp_nanos >= start
                                    && lutin_android_bridge::native::MotionAccuracy::from_native(
                                        reading.accuracy.native_code(),
                                    ) == reading.accuracy
                            });
                        break;
                    }
                }
            }
        }
        if !restarted {
            return Err("virtual sensor restart produced no current boot-time samples".into());
        }
        let empty = queue.read_latest_batch(0).map_err(|e| e.to_string())?;
        if empty != lutin_android_bridge::native::LatestMotionBatch::default() {
            return Err("zero-budget motion read returned a record".into());
        }
        let cutoff = Instant::now() + Duration::from_millis(1500);
        let mut found = false;
        while Instant::now() < cutoff {
            let _ = queue.poll_once(Duration::from_millis(100)).map_err(|e| e.to_string())?;
            let batch = queue.read_latest_batch(4).map_err(|e| e.to_string())?;
            let records = usize::from(batch.accelerometer.is_some()) + batch.coalesced + batch.skipped;
            if batch.gyroscope.is_some() || records > 4 {
                return Err("latest motion read did not honor the enabled sensor and batch budget".into());
            }
            if let Some(reading) = batch.accelerometer {
                if reading.sample.timestamp_nanos < start || reading.sample.sensor != MotionSensor::Accelerometer {
                    return Err("latest motion read accepted stale sensor data".into());
                }
                found = true;
                break;
            }
        }
        if !found || !queue.disable(MotionSensor::Accelerometer).map_err(|e| e.to_string())? {
            return Err("latest motion fixture did not receive a current reading".into());
        }
        if explicit_selection {
            let kind = MotionSensor::Accelerometer;
            let default = sensors.preflight(kind, MotionSensorSelection::PlatformDefault)
                .map_err(|e| e.to_string())?.ok_or("virtual accelerometer default absent after disable")?;
            if queue.properties(kind).map_err(|e| e.to_string())? != default.properties
                || queue.capabilities(kind).map_err(|e| e.to_string())? != default.capabilities {
                return Err("idle motion metadata did not return to platform default".into());
            }
        }
        let disabled = queue.read_latest_batch(4).map_err(|e| e.to_string())?;
        if disabled.accelerometer.is_some() || disabled.gyroscope.is_some() || disabled.coalesced != 0 {
            return Err("latest motion read replayed a disabled sensor".into());
        }
        queue.close().map_err(|e| e.to_string())?;
        Ok(())
    })
    .join()
    .map_err(|_| "sensor fixture worker panicked")??;
    log::info!("LutinRS verified virtual NDK sensor event batches with timing request");
    log::info!("LutinRS verified native virtual sensor restart with boot-time sample boundary");
    if explicit_selection {
        log::info!("LutinRS verified exact non-wake motion registration with fresh samples");
        log::info!("LutinRS verified live motion metadata follows the registered sensor");
    }
    log::info!("LutinRS verified native sensor period update without reregistering");
    log::info!("LutinRS verified bounded last motion readings from enabled virtual sensor only");
    log::info!("LutinRS verified native motion status alongside virtual samples");
    Ok(())
}

fn verify_native_vulkan_hardware_image() -> Result<(), Box<dyn std::error::Error>> {
    let supported = std::thread::spawn(|| -> Result<bool, String> {
        use lutin_android_bridge::native::{
            HardwareBuffer, HardwareBufferUsage, NativeVulkanInstance, PixelFormat, VulkanError,
        };
        let result = (|| -> Result<bool, Box<dyn std::error::Error>> {
            let instance = match NativeVulkanInstance::for_hardware_images() {
                Ok(instance) => instance,
                Err(VulkanError::DeviceUnsupported { .. }) => return Ok(false),
                Err(error) => return Err(error.into()),
            };
            let mut device = match instance.hardware_image_device() {
                Ok(device) => device,
                Err(VulkanError::DeviceUnsupported { .. }) => return Ok(false),
                Err(error) => return Err(error.into()),
            };
            let mut buffer = HardwareBuffer::allocate(
                16,
                8,
                PixelFormat::Rgba8888,
                HardwareBufferUsage::GpuSampled,
            )?;
            // SAFETY: a fresh app-owned allocation with no previous consumer.
            let mut writer = unsafe { buffer.lock_write() }?;
            let bytes = [0x10, 0x20, 0x30, 0xFF].repeat(16 * 8);
            writer.write_packed(&bytes)?;
            writer.unlock_sync()?;
            // SAFETY: synchronized CPU completion and no other producer.
            if !matches!(unsafe { device.bind_rgba10_buffer(&mut buffer) }, Err(VulkanError::DeviceUnsupported { .. })) {
                return Err("Vulkan accepted RGBA8888 as packed RGB10".into());
            }
            let imported = match unsafe { device.bind_rgba_buffer(&mut buffer) } {
                Ok(image) => image,
                Err(VulkanError::DeviceUnsupported { .. }) => return Ok(false),
                Err(error) => return Err(error.into()),
            };
            if imported.dimensions() != (16, 8) || imported.allocation_size() == 0
                || imported.pixel_format() != PixelFormat::Rgba8888
            {
                return Err("Vulkan own AHB allocation geometry".into());
            }
            // Binding/teardown only. No image commands or pixel readback.
            drop(imported);
            use lutin_android_bridge::native::HardwareAllocationSupport;
            let format = PixelFormat::Rgba1010102;
            let usage = HardwareBufferUsage::GpuSampled;
            if HardwareBuffer::allocation_support(16, 8, format, usage)? == HardwareAllocationSupport::Supported {
                let mut packed = HardwareBuffer::allocate(16, 8, format, usage)?;
                // SAFETY: this is a distinct allocation with no outside use.
                let mut writer = unsafe { packed.lock_write() }?;
                writer.write_packed(&0xc000_0222_u32.to_le_bytes().repeat(16 * 8))?;
                writer.unlock_sync()?;
                // SAFETY: sole app allocation; prior CPU writes completed.
                match unsafe { device.bind_rgba10_buffer(&mut packed) } {
                    Ok(image) => {
                        if image.pixel_format() != format || image.dimensions() != (16, 8) || image.allocation_size() == 0 {
                            return Err("Vulkan packed RGB10 hardware image geometry".into());
                        }
                        drop(image);
                        log::info!("LutinRS verified Vulkan packed RGB10 hardware image binding");
                    }
                    Err(VulkanError::DeviceUnsupported { .. }) => log::info!("LutinRS Vulkan packed RGB10 hardware import unavailable"),
                    Err(error) => return Err(error.into()),
                };
            } else {
                log::info!("LutinRS Vulkan packed RGB10 allocation unavailable");
            }
            let format = PixelFormat::RgbaF16;
            if HardwareBuffer::allocation_support(8, 4, format, usage)? == HardwareAllocationSupport::Supported {
                let mut half = HardwareBuffer::allocate(8, 4, format, usage)?;
                // SAFETY: sole current app owner, and no device work has used this allocation.
                let mut writer = unsafe { half.lock_write() }?;
                let word = 0x3c00_0000_3800_3c00_u64;
                writer.write_packed(&word.to_le_bytes().repeat(8 * 4))?;
                writer.unlock_sync()?;
                // SAFETY: the CPU finished writes synchronously and no other owner exists.
                match unsafe { device.bind_f16_buffer(&mut half) } {
                    Ok(image) => {
                        if image.pixel_format() != format || image.dimensions() != (8, 4) || image.allocation_size() == 0 {
                            return Err("Vulkan F16 hardware image geometry".into());
                        }
                        drop(image);
                        log::info!("LutinRS verified Vulkan F16 hardware image binding");
                    }
                    Err(VulkanError::DeviceUnsupported { .. }) => log::info!("LutinRS Vulkan F16 hardware import unavailable"),
                    Err(error) => return Err(error.into()),
                };
            } else {
                log::info!("LutinRS Vulkan F16 allocation unavailable");
            }
            // SAFETY: same private RGBA8888 source, and no GPU access
            // was submitted through any imported image.
            let forgotten = unsafe { device.bind_rgba_buffer(&mut buffer) }?;
            core::mem::forget(forgotten);
            // The device, not the lost Rust destructor, still owns the child.
            if !matches!(unsafe { device.bind_rgba_buffer(&mut buffer) },
                Err(VulkanError::HardwareImageOutstanding))
                || !device.reclaim_unclaimed_binding() || device.reclaim_unclaimed_binding()
            {
                return Err("Vulkan device did not retain and reclaim the forgotten binding".into());
            }
            let another = unsafe { device.bind_rgba_buffer(&mut buffer) }?;
            core::mem::forget(another);
            // Its native image+memory must be destroyed before this device.
            log::info!("LutinRS verified Vulkan device retains forgotten image ownership");
            drop(device);
            drop(instance);
            Ok(true)
        })();
        result.map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "Vulkan image worker panicked")??;
    if supported {
        log::info!("LutinRS verified Vulkan own hardware image binding");
    } else {
        log::info!("LutinRS Vulkan hardware image extension unavailable");
    }
    Ok(())
}

fn verify_native_vulkan_queue() -> Result<(), Box<dyn std::error::Error>> {
    std::thread::spawn(|| -> Result<(), String> {
        use lutin_android_bridge::native::{NativeVulkanInstance, VulkanError, VulkanFenceWait};
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let instance = match NativeVulkanInstance::new() {
                Ok(instance) => instance,
                Err(VulkanError::DeviceUnsupported { .. }) => {
                    log::info!("LutinRS native Vulkan graphics queue unavailable");
                    return Ok(());
                }
                Err(error) => return Err(error.into()),
            };
            let mut queue = match instance.graphics_queue() {
                Ok(queue) => queue,
                Err(VulkanError::DeviceUnsupported { .. }) => {
                    log::info!("LutinRS native Vulkan graphics queue unavailable");
                    return Ok(());
                }
                Err(error) => return Err(error.into()),
            };
            let props = queue.family_properties();
            let bits = props.timestamp_valid_bits();
            if props.flags() & 1 == 0 || props.available_queues() == 0
                || props.min_image_transfer_granularity() != [1, 1, 1]
                || !matches!(bits, 0 | 36..=64)
                || props.elapsed_timestamp_ticks(1, 2) != (bits != 0).then_some(1)
            {
                return Err("Vulkan selected queue family properties disagree with graphics contract".into());
            }
            if queue.wait(std::time::Duration::ZERO)? != VulkanFenceWait::Idle {
                return Err("Vulkan initial fence state".into());
            }
            if queue.timestamp_probe_sample()?.is_some() {
                return Err("Vulkan exposed a timestamp before submission".into());
            }
            if bits == 0 {
                if !matches!(queue.submit_timestamp_probe(), Err(VulkanError::DeviceUnsupported { .. })) {
                    return Err("Vulkan submitted timestamp with no valid bits".into());
                }
                log::info!("LutinRS native Vulkan timestamp not supported on selected queue");
            } else {
                for _ in 0..2 {
                    queue.submit_timestamp_probe()?;
                    if queue.timestamp_probe_sample()?.is_some()
                        || !matches!(queue.submit_timestamp_probe(), Err(VulkanError::Pending)) {
                        return Err("Vulkan exposed or replaced a pending timestamp".into());
                    }
                    let mut ready = false;
                    for _ in 0..20 {
                        if queue.wait(std::time::Duration::from_millis(100))? == VulkanFenceWait::Signaled {
                            ready = true;
                            break;
                        }
                    }
                    if !ready {
                        return Err("Vulkan timestamp fence deadline".into());
                    }
                    let sample = queue.timestamp_probe_sample()?.ok_or("Vulkan timestamp missing after fence")?;
                    if sample.valid_bits != bits
                        || (bits < 64 && sample.ticks >= (1_u64 << bits))
                    {
                        return Err("Vulkan timestamp mask disagrees with exact queue width".into());
                    }
                }
                log::info!("LutinRS verified native Vulkan timestamp query after its exact fence");
            }
            for _ in 0..2 {
                queue.submit_empty()?;
                if queue.timestamp_probe_sample()?.is_some() {
                    return Err("Vulkan exposed a stale timestamp after a new submit".into());
                }
                if !matches!(queue.submit_empty(), Err(VulkanError::Pending)) {
                    return Err("Vulkan reused a pending command buffer".into());
                }
                if !matches!(queue.wait(std::time::Duration::MAX), Err(VulkanError::InvalidTimeout))
                    || !matches!(queue.submit_empty(), Err(VulkanError::Pending)) {
                    return Err("invalid Vulkan wait changed pending command ownership".into());
                }
                let mut complete = false;
                for _ in 0..20 {
                    if queue.wait(std::time::Duration::from_millis(100))?
                        == VulkanFenceWait::Signaled
                    {
                        complete = true;
                        break;
                    }
                }
                if !complete {
                    return Err("Vulkan empty submit fence deadline".into());
                }
            }
            if !matches!(queue.submit_readback_fill(0), Err(VulkanError::ReadbackNotPrepared))
                || queue.readback_words().is_some() {
                return Err("Vulkan readback admitted an unallocated command".into());
            }
            match queue.prepare_readback(257) {
                Ok(()) => {
                    for pattern in [0x7e5a_0183, 0xb126_e94d] {
                        queue.prepare_readback(257)?;
                        if queue.readback_words().is_some() {
                            return Err("Vulkan reprepare exposed the previous fill".into());
                        }
                        queue.submit_readback_fill(pattern)?;
                        if queue.readback_words().is_some()
                            || !matches!(queue.prepare_readback(1), Err(VulkanError::Pending)) {
                            return Err("Vulkan readback exposed or replaced pending memory".into());
                        }
                        let first = queue.wait(std::time::Duration::ZERO)?;
                        if first == VulkanFenceWait::TimedOut && queue.readback_words().is_some() {
                            return Err("Vulkan readback became visible after timeout".into());
                        }
                        if first != VulkanFenceWait::Signaled
                            && queue.wait(std::time::Duration::from_secs(2))? != VulkanFenceWait::Signaled {
                            return Err("Vulkan private transfer deadline".into());
                        }
                        let words = queue.readback_words().ok_or("Vulkan host words absent after fence")?;
                        if words.len() != 257 || words.iter().any(|&word| word != pattern) {
                            return Err("Vulkan private transfer produced different host words".into());
                        }
                    }
                    log::info!("LutinRS verified Vulkan GPU transfer to own coherent readback");
                }
                Err(VulkanError::DeviceUnsupported { .. }) => log::info!("LutinRS Vulkan coherent readback unavailable"),
                Err(error) => return Err(error.into()),
            }
            match queue.prepare_portable_readback(65) {
                Ok(invalidate) => {
                    for pattern in [0x29b5_f06c, 0xf7c0_51a3] {
                        if queue.prepare_portable_readback(65)? != invalidate
                            || queue.readback_words().is_some() {
                            return Err("portable Vulkan reprepare changed mode or exposed stale words".into());
                        }
                        queue.submit_readback_fill(pattern)?;
                        if queue.readback_words().is_some() {
                            return Err("portable Vulkan readback exposed pending bytes".into());
                        }
                        let mut complete = false;
                        for _ in 0..20 {
                            if queue.wait(std::time::Duration::from_millis(100))? == VulkanFenceWait::Signaled {
                                complete = true;
                                break;
                            }
                        }
                        if !complete || !queue.readback_words().is_some_and(|words| {
                            words.len() == 65 && words.iter().all(|&word| word == pattern)
                        }) {
                            return Err("portable Vulkan readback did not expose the exact completed fill".into());
                        }
                    }
                    if invalidate {
                        log::info!("LutinRS verified portable Vulkan readback with explicit invalidation");
                    } else {
                        log::info!("LutinRS verified portable Vulkan readback with coherent memory");
                    }
                }
                Err(VulkanError::DeviceUnsupported { .. }) => {
                    log::info!("LutinRS portable Vulkan host-visible readback unavailable");
                }
                Err(error) => return Err(error.into()),
            }
            match queue.prepare_rgba8_image_readback(7, 3) {
                Ok(()) => {
                    for color in [[0, 255, 0, 255], [255, 0, 255, 0]] {
                        queue.prepare_rgba8_image_readback(7, 3)?;
                        if queue.readback_words().is_some() {
                            return Err("Vulkan image reprepare exposed the previous copy".into());
                        }
                        queue.submit_rgba8_image_readback(color)?;
                        if queue.readback_words().is_some()
                            || !matches!(queue.prepare_rgba8_image_readback(2, 3), Err(VulkanError::Pending)) {
                            return Err("Vulkan accepted a pending private image replacement".into());
                        }
                        if queue.wait(std::time::Duration::from_secs(2))? != VulkanFenceWait::Signaled {
                            return Err("private Vulkan image copy timed out".into());
                        }
                        let words = queue.readback_words().ok_or("private Vulkan image words missing")?;
                        if words.len() != 21 || words.iter().any(|word| word.to_ne_bytes() != color) {
                            return Err("private Vulkan image copy pixel mismatch".into());
                        }
                    }
                    log::info!("LutinRS verified Vulkan private RGBA8 image clear and host copy");
                }
                Err(VulkanError::DeviceUnsupported { .. }) => log::info!("LutinRS Vulkan private RGBA8 image copy unavailable"),
                Err(error) => return Err(error.into()),
            }
            drop(queue);
            drop(instance);
            log::info!("LutinRS verified native Vulkan selected queue family properties with actual submission");
            log::info!("LutinRS verified direct Vulkan own queue submission and fence");
            Ok(())
        })();
        result.map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "Vulkan worker panicked")??;
    Ok(())
}

fn verify_native_adpf_workers(api_level: i32) -> Result<(), String> {
    use lutin_android_bridge::native::{
        with_current_hint_worker, AppHintWorkerGroup, PerformanceHintError,
    };
    use std::time::{Duration, Instant};

    with_current_hint_worker(|parent| {
        std::thread::scope(|scope| {
            scope.spawn(move || {
                with_current_hint_worker(|child| {
                    let target = Duration::from_millis(16);
                    if !matches!(AppHintWorkerGroup::new(&[parent, parent], target),
                        Err(PerformanceHintError::InvalidWorkerGroup))
                    {
                        return Err("duplicate ADPF worker token reached native creation".to_owned());
                    }
                    match AppHintWorkerGroup::new(&[parent, child], target) {
                        Ok(mut group) => {
                            if group.worker_count() != 2 || group.target_duration() != target {
                                return Err("native ADPF group ownership geometry".to_owned());
                            }
                            let start = Instant::now();
                            let mut checksum = 0_u64;
                            for i in 1..256_u64 {
                                checksum = std::hint::black_box(checksum.wrapping_add(i));
                            }
                            std::hint::black_box(checksum);
                            group.report_actual(start.elapsed()).map_err(|error| error.to_string())?;
                            log::info!("LutinRS verified scoped multi-worker Android ADPF session");
                            if api_level >= 34 {
                                match group.replace_workers(&[child]) {
                                    Ok(rebound) if rebound.worker_count() == 1 && rebound.target_duration() == target => {
                                        log::info!("LutinRS verified native ADPF worker replacement on one retained session");
                                    }
                                    Ok(_) => return Err("native ADPF replacement lost the original target".into()),
                                    Err(PerformanceHintError::DeviceUnsupported { .. }) |
                                    Err(PerformanceHintError::Native { operation: "APerformanceHint_setThreads", code: 38 | -38 }) =>
                                        log::info!("LutinRS native ADPF worker replacement unavailable"),
                                    Err(error) => return Err(error.to_string()),
                                }
                            }
                        }
                        Err(PerformanceHintError::Unavailable) => {
                            log::info!("LutinRS Android multi-worker ADPF unavailable after scoped worker validation");
                        }
                        Err(error) => return Err(error.to_string()),
                    }
                    Ok(())
                }).map_err(|error| error.to_string())?
            }).join().map_err(|_| "ADPF fixture worker panicked".to_owned())?
        })
    }).map_err(|error| error.to_string())?
}

fn verify_native_adpf(api_level: i32) -> Result<(), Box<dyn std::error::Error>> {
    std::thread::spawn(move || -> Result<(), String> {
        use lutin_android_bridge::native::{
            AppPerformanceHintSession, NativeThermalError, NativeThermalMonitor,
            PerformanceHintError,
        };
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            if api_level >= 30 {
                match NativeThermalMonitor::open() {
                    Ok(mut monitor) => {
                        let observer = monitor.observer();
                        let _ = monitor.current_status()?;
                        // Query headroom once per process; no artificial
                        // load, device temperature changes or recurring polls.
                        static HEADROOM_CHECKED: std::sync::atomic::AtomicBool =
                            std::sync::atomic::AtomicBool::new(false);
                        if api_level >= 31 && !HEADROOM_CHECKED.swap(true, Ordering::AcqRel) {
                            match monitor.headroom(0) {
                                Ok(_) | Err(NativeThermalError::Unavailable) => {}
                                Err(error) => return Err(error.into()),
                            }
                            if !matches!(monitor.headroom(0), Err(NativeThermalError::RateLimited))
                            {
                                return Err("native thermal headroom rate limit".into());
                            }
                        }
                        // A second local subscriber uses the same native
                        // process listener, but owns its own close state.
                        let (second, mut notifications) = NativeThermalMonitor::open_with_notifications()?;
                        let second_observer = second.observer();
                        use lutin_android_bridge::native::{FdInterest, NativeLooper, PollEvent};
                        let mut looper = NativeLooper::prepare()?;
                        let token = looper.register(notifications.try_clone_poll_fd()?, FdInterest::Read)?;
                        if let Some(initial) = notifications.try_take_latest()? {
                            if initial.closed || initial.status.is_none() {
                                return Err("thermal notification missing seeded state".into());
                            }
                        }
                        monitor.stop()?;
                        if !observer.snapshot().closed
                            || second_observer.snapshot().closed
                            || monitor.current_status() != Err(NativeThermalError::Closed)
                        {
                            return Err("thermal observers did not close independently".into());
                        }
                        if api_level == 35 {
                            use lutin_android_bridge::native::{NativeThermalStatus, NativeThermalThresholdReport};
                            match second.thresholds()? {
                                NativeThermalThresholdReport::Available(table) => {
                                    if table.value(NativeThermalStatus::Severe)
                                        .is_some_and(|severe| severe != 1.0) {
                                        return Err("invalid severe thermal threshold".into());
                                    }
                                    log::info!("LutinRS verified Android borrowed native thermal threshold snapshot");
                                }
                                NativeThermalThresholdReport::DeviceUnavailable => {
                                    log::info!("LutinRS native thermal thresholds unavailable on the Android device");
                                }
                                _ => return Err("unexpected public API-35 thermal threshold contract".into()),
                            }
                        }
                        let _ = second.current_status()?;
                        drop(second);
                        if !second_observer.snapshot().closed {
                            return Err("thermal observer not closed on drop".into());
                        }
                        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
                        let mut ready = false;
                        for _ in 0..4 {
                            let wait = deadline.saturating_duration_since(std::time::Instant::now());
                            match looper.poll_once(wait)?.event {
                                PollEvent::Ready { token: found, events }
                                    if found == token && events.readable() && !events.error() => {
                                    ready = true;
                                    break;
                                }
                                PollEvent::Woken | PollEvent::Stale => {}
                                _ => break,
                            }
                        }
                        if !ready {
                            return Err("thermal close notification did not wake the looper".into());
                        }
                        use lutin_android_bridge::native::{NativeEventCounter, ThermalNotificationWait};
                        let mut cancel = NativeEventCounter::new()?;
                        let permit = core::num::NonZeroU64::MIN;
                        let _ = cancel.sender()?.notify(permit)?;
                        let wait = std::time::Duration::from_millis(250);
                        if notifications.wait_latest_cancellable(wait, &cancel)? != ThermalNotificationWait::Cancelled
                            || cancel.try_take()? != Some(permit)
                            || !matches!(notifications.wait_latest_cancellable(wait, &cancel)?,
                                ThermalNotificationWait::Updated(snapshot) if snapshot.closed)
                            || notifications.try_take_latest()?.is_some()
                            || notifications.wait_latest_cancellable(std::time::Duration::ZERO, &cancel)?
                                != ThermalNotificationWait::TimedOut
                        {
                            return Err("thermal close notification not preserved across cancellation".into());
                        }
                        log::info!("LutinRS verified native thermal listener lifecycle with looper-readable close notification and cancellation-preserved drain");
                    }
                    Err(
                        NativeThermalError::Unavailable
                        | NativeThermalError::Native { code: 1 | 32, .. },
                    ) => {
                        log::info!("LutinRS native thermal listener unavailable");
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            if api_level >= 33 {
                if !matches!(
                    AppPerformanceHintSession::for_current_thread(std::time::Duration::ZERO),
                    Err(PerformanceHintError::InvalidDuration)
                ) {
                    return Err("invalid performance duration accepted".into());
                }
                match AppPerformanceHintSession::for_current_thread(
                    std::time::Duration::from_millis(16),
                ) {
                    Ok(mut session) => {
                        session.update_target(std::time::Duration::from_millis(20))?;
                        session.update_target(std::time::Duration::from_millis(20))?;
                        let start = std::time::Instant::now();
                        let mut value = 0u64;
                        for i in 1..64 {
                            value = std::hint::black_box(value.wrapping_add(i));
                        }
                        std::hint::black_box(value);
                        // Completion of the measured fixture work; no fake
                        // duration and no claim about a frequency/boost.
                        session.report_actual(start.elapsed())?;
                        if api_level >= 35 {
                            use lutin_android_bridge::native::{measure_native_work, NativeWorkBreakdown};
                            // Short work can fit inside one emulator CPU-clock
                            // tick. Retry with bounded larger real work, never
                            // invent a positive component or report it twice.
                            let mut report = None;
                            for rounds in [32_768_u64, 131_072, 524_288] {
                                let (_, raw) = measure_native_work(|| {
                                    let mut checksum = 0_u64;
                                    for value in 1..=rounds {
                                        checksum ^= std::hint::black_box(value).wrapping_mul(17);
                                    }
                                    std::hint::black_box(checksum)
                                });
                                let timing = raw?;
                                if timing.thread_cpu.is_zero() || timing.elapsed.is_zero() {
                                    continue;
                                }
                                report = Some(NativeWorkBreakdown::from_cpu_measurement(timing)
                                    .map_err(|error| format!("native measured work breakdown: {error:?}"))?);
                                break;
                            }
                            let report = report.ok_or("native clock did not resolve a measured ADPF work cycle")?;
                            match session.report_breakdown(report) {
                                Ok(()) => log::info!("LutinRS verified structured native ADPF report of measured app work"),
                                Err(PerformanceHintError::DeviceUnsupported { .. })
                                | Err(PerformanceHintError::Native {
                                    operation: "APerformanceHint_reportActualWorkDuration2",
                                    code: 38 | -38,
                                }) => log::info!("LutinRS structured native ADPF report unavailable"),
                                Err(error) => return Err(error.into()),
                            }
                        }

                        if session.target_duration() != std::time::Duration::from_millis(20) {
                            return Err("performance hint target mismatch".into());
                        }
                        if api_level >= 35 {
                            use lutin_android_bridge::native::HintPowerPreference;
                            if session.last_power_preference().is_some() {
                                return Err("fresh ADPF session inferred a power preference".into());
                            }
                            match session.set_power_preference(HintPowerPreference::PreferEfficiency) {
                                Ok(()) => {
                                    session.set_power_preference(HintPowerPreference::PreferEfficiency)?;
                                    if session.last_power_preference() != Some(HintPowerPreference::PreferEfficiency) {
                                        return Err("ADPF did not keep the accepted preference".into());
                                    }
                                    session.set_power_preference(HintPowerPreference::Default)?;
                                    if session.last_power_preference() != Some(HintPowerPreference::Default) {
                                        return Err("ADPF did not restore the accepted default preference".into());
                                    }
                                    log::info!("LutinRS verified native ADPF efficiency preference and default restore");
                                }
                                Err(PerformanceHintError::DeviceUnsupported { .. })
                                | Err(PerformanceHintError::Native {
                                    operation: "APerformanceHint_setPreferPowerEfficiency",
                                    code: 38 | -38,
                                }) => log::info!("LutinRS native ADPF efficiency preference unavailable"),
                                Err(error) => return Err(error.into()),
                            }
                        }
                        drop(session);
                        log::info!("LutinRS verified own thread native performance hint session");
                    }
                    Err(PerformanceHintError::Unavailable) => {
                        log::info!("LutinRS native performance hint session unavailable");
                    }
                    Err(error) => return Err(error.into()),
                }
                verify_native_adpf_workers(api_level)?;
            }
            Ok(())
        })();
        result.map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "ADPF fixture worker panicked")??;
    Ok(())
}

fn verify_native_system_fonts() -> Result<(), Box<dyn std::error::Error>> {
    use core::num::NonZeroUsize;
    use lutin_android_bridge::native::{
        FontFamilyVariant, FontText, GenericFontFamily, SystemFontCatalog, SystemFontMatcher,
    };
    let mut catalog = SystemFontCatalog::open(NonZeroUsize::MIN)?;
    if catalog.size_hint() != (0, Some(1)) || catalog.remaining_budget() != 1 {
        return Err("unexpected native font catalog budget".into());
    }
    let first_catalog_face = catalog.next().ok_or("native system font catalog was empty")?;
    if catalog.next().is_some() || catalog.next().is_some()
        || catalog.size_hint() != (0, Some(0)) || catalog.remaining_budget() != 0
    {
        return Err("bounded system font catalog was not fused".into());
    }
    drop(catalog);
    let limit = NonZeroUsize::new(2).ok_or("invalid fixture font budget")?;
    let mut early_close = SystemFontCatalog::open(limit)?;
    let early_face = early_close.next().ok_or("reopened catalog was empty")?;
    if early_close.remaining_budget() != 1 {
        return Err("unexpected remaining native font catalog budget".into());
    }
    drop(early_close);
    for face in [&first_catalog_face, &early_face] {
        if !face.file_path()?.to_bytes().starts_with(b"/")
            || !face.reported_style().is_some_and(|style| style.weight <= 1000)
        {
            return Err("catalog face metadata unavailable after cursor close".into());
        }
    }
    let source = "A中文日本語😀B";
    let units: Vec<u16> = source.encode_utf16().collect();
    let mut advanced = 0;
    let mut first_face = None;
    let matcher = SystemFontMatcher::new(400, false, FontFamilyVariant::Default, Some(c"zh-CN,ja,en"))?;
    {
        let text = FontText::new(&units)?;
        let independent = matcher.match_prefix(GenericFontFamily::SansSerif, text)?;
        let mut runs = matcher.match_runs(GenericFontFamily::SansSerif, text);
        while let Some(matched) = runs.next() {
            let matched = matched?;
            if matched.range.start != advanced
                || units.get(matched.range.clone()) != Some(matched.utf16)
                || char::decode_utf16(matched.utf16.iter().copied()).any(|ch| ch.is_err())
                || (advanced == 0 && (matched.range.end != independent.units_consumed as usize
                    || matched.face.file_path()? != independent.face.file_path()?
                    || matched.face.collection_index() != independent.face.collection_index()))
            {
                return Err("system font iterator did not preserve native UTF-16 intervals".into());
            }
            advanced = matched.range.end;
            let rest = runs.remaining().map(FontText::as_utf16).unwrap_or_default();
            if rest != &units[advanced..] {
                return Err("system font iterator exposed the wrong continuation".into());
            }
            if matched.face.variation_axis_count() == 0 && matched.face.variation_axis(0).is_some() {
                return Err("system font exposed an out-of-range variation axis".into());
            }
            if first_face.is_none() {
                first_face = Some(matched.face);
            }
        }
        if runs.next().is_some() || runs.size_hint() != (0, Some(0)) {
            return Err("completed system font iterator resumed unexpectedly".into());
        }
    }
    let mut scratch = [0x1234_u16; 32];
    {
        let mut runs = matcher.match_utf8_runs(GenericFontFamily::SansSerif, source, &mut scratch)?;
        let mut byte_end = 0;
        let mut unit_end = 0;
        while let Some(run) = runs.next() {
            let run = run?;
            if run.byte_range.start != byte_end || run.utf16_range.start != unit_end
                || source.get(run.byte_range.clone()) != Some(run.text)
                || !run.text.encode_utf16().eq(units[run.utf16_range.clone()].iter().copied())
            {
                return Err("native font UTF-8 range did not map to its original scalars".into());
            }
            byte_end = run.byte_range.end;
            unit_end = run.utf16_range.end;
            if runs.remaining() != &source[byte_end..] {
                return Err("native font UTF-8 iterator exposed wrong remainder".into());
            }
        }
        if byte_end != source.len() || unit_end != units.len() {
            return Err("native font UTF-8 and UTF-16 intervals did not exhaust input".into());
        }
    }
    if scratch[units.len()..].iter().any(|&unit| unit != 0x1234) {
        return Err("native font UTF-8 encoder overwrote scratch beyond active length".into());
    }
    log::info!("LutinRS verified native font run UTF-16 offsets map to exact Rust UTF-8 slices");
    drop(matcher);
    if advanced != units.len() {
        return Err("system font runs did not partition the validated UTF-16".into());
    }
    let face = first_face.ok_or("system font matcher returned no face")?;
    if !face.file_path()?.to_bytes().starts_with(b"/") {
        return Err("owned font metadata did not survive matcher destruction".into());
    }
    log::info!("LutinRS verified bounded native system font catalog, matching and UTF-16 run ownership");
    log::info!("LutinRS verified native font fallback iterator partitions mixed UTF-16 without splitting emoji");
    Ok(())
}

fn verify_local_binder(sealed_supported: bool) -> Result<(), Box<dyn std::error::Error>> {
    use core::num::NonZeroI32;
    use lutin_android_bridge::native::{AppLocalBinder, LocalBinderError};
    use std::sync::Arc;
    let captured = Arc::new(AtomicUsize::new(0));
    let identity = Arc::downgrade(&captured);
    let reject = NonZeroI32::new(-7).ok_or("nonzero code")?;
    let endpoint = AppLocalBinder::new(move |operation, value| {
        captured.fetch_add(1, Ordering::Relaxed);
        match operation {
            1 => Ok(value),
            2 => value.checked_add(5).ok_or(reject),
            _ => Err(reject),
        }
    })?;
    // Actual Binder object is created by this test, never looked up
    // through a service manager or sent to a different application.
    if endpoint.call_direct(1, i64::MIN)? != i64::MIN
        || endpoint.call_serialized(1, i64::MAX)? != i64::MAX
        || endpoint.call_serialized(2, 37)? != 42
        || !matches!(endpoint.call_serialized(9, 0), Err(LocalBinderError::Rejected(code)) if code == reject)
        || identity
            .upgrade()
            .ok_or("missing Binder state")?
            .load(Ordering::Relaxed)
            != 4
    {
        return Err("local Binder scalar protocol mismatch".into());
    }
    let weak = endpoint.downgrade()?;
    let promoted = weak.upgrade()?.ok_or("live local Binder could not be promoted")?;
    drop(endpoint);
    if promoted.call_serialized(2, 11)? != 16 || identity.upgrade().is_none() {
        return Err("promoted Binder did not independently own the original endpoint".into());
    }
    drop(promoted);
    if identity.upgrade().is_some() || weak.upgrade()?.is_some() {
        return Err("a weak owner kept the Binder or handler alive".into());
    }
    let successor = AppLocalBinder::new(|_, value| Ok(value))?;
    if weak.upgrade()?.is_some() || successor.call_serialized(1, 2)? != 2 {
        return Err("expired Binder weak handle matched a new endpoint".into());
    }
    verify_local_binder_descriptor()?;
    verify_local_binder_bytes()?;
    if sealed_supported {
        verify_local_binder_sealed_reply()?;
    }
    log::info!("LutinRS verified native local Binder weak promotion and expiry");
    log::info!("LutinRS verified direct NDK private local Binder descriptors and bounded byte replies");
    Ok(())
}

fn verify_local_binder_descriptor() -> Result<(), Box<dyn std::error::Error>> {
    use core::num::NonZeroI32;
    use lutin_android_bridge::native::{AppLocalBinder, LocalBinderError};
    use std::{
        io::{Read, Write},
        os::{
            fd::{AsFd, AsRawFd},
            unix::net::UnixStream,
        },
        time::Duration,
    };
    let (mut original, mut peer) = UnixStream::pair()?;
    original.set_read_timeout(Some(Duration::from_millis(500)))?;
    let original_raw = original.as_raw_fd();
    let reject = NonZeroI32::new(-8).ok_or("nonzero fixture status")?;
    let scalar = AppLocalBinder::new(|_, value| Ok(value))?;
    if !matches!(
        scalar.call_with_fd(3, original.as_fd()),
        Err(LocalBinderError::DescriptorHandlerNotConfigured)
    ) {
        return Err("scalar Binder unexpectedly enabled the descriptor protocol".into());
    }
    let endpoint = AppLocalBinder::new_with_fd_handler(|_, value| Ok(value), move |operation, fd| {
        if operation != 3 || fd.as_raw_fd() == original_raw {
            return Err(reject);
        }
        let mut receiver = UnixStream::from(fd);
        let mut payload = [0; 4];
        receiver.read_exact(&mut payload).map_err(|_| reject)?;
        Ok(i64::from(u32::from_le_bytes(payload)))
    })?;
    peer.write_all(&37_u32.to_le_bytes())?;
    if endpoint.call_with_fd(3, original.as_fd())? != 37 {
        return Err("native private Binder did not hand off the duplicate descriptor".into());
    }
    if !matches!(endpoint.call_with_fd(9, original.as_fd()), Err(LocalBinderError::Rejected(code)) if code == reject) {
        return Err("native private Binder did not preserve descriptor handler errors".into());
    }
    drop(endpoint);
    peer.write_all(&41_u32.to_le_bytes())?;
    let mut payload = [0; 4];
    original.read_exact(&mut payload)?;
    if u32::from_le_bytes(payload) != 41 {
        return Err("private Binder disturbed the original descriptor ownership".into());
    }
    Ok(())
}

fn verify_local_binder_sealed_reply() -> Result<(), Box<dyn std::error::Error>> {
    use core::num::NonZeroI32;
    use lutin_android_bridge::native::{AppLocalBinder, LocalBinderError, SealedAppMemory};
    let reject = NonZeroI32::new(-19).ok_or("fixture rejection code")?;
    let request = SealedAppMemory::from_bytes(c"lutinrs-binder-request", &[4, 9, 0, 0xff], 4)?;
    let endpoint = AppLocalBinder::builder(|_, value| Ok(value))
        .with_sealed_reply_handler(4, move |op, request| {
            if op == 2 {
                return SealedAppMemory::from_bytes(c"lutinrs-reply-oversize", &[0xff; 5], 5)
                    .map_err(|_| reject);
            }
            if op != 1 {
                return Err(reject);
            }
            let input = request.map().map_err(|_| reject)?;
            let bytes = input.bytes();
            SealedAppMemory::try_generate(c"lutinrs-binder-reply", bytes.len(), |out| {
                for (destination, source) in out.iter_mut().zip(bytes.iter().rev()) {
                    *destination = *source;
                }
                Ok::<usize, core::convert::Infallible>(out.len())
            }).map_err(|_| reject)
        })?
        .build()?;
    let output = endpoint.exchange_sealed_memory(1, &request)?;
    if !matches!(endpoint.exchange_sealed_memory(2, &request),
        Err(LocalBinderError::SealedPayloadTooLarge { maximum: 4 }))
        || !matches!(endpoint.exchange_sealed_memory(3, &request),
            Err(LocalBinderError::Rejected(code)) if code == reject)
        || request.map()?.bytes() != [4, 9, 0, 0xff] {
        return Err("sealed Binder reply policy or original descriptor changed".into());
    }
    drop(endpoint);
    drop(request);
    if output.map()?.bytes() != [0xff, 0, 9, 4] {
        return Err("sealed Binder reply did not outlive its endpoint and request".into());
    }
    log::info!("LutinRS verified independent sealed anonymous memory through two-way private Binder");
    Ok(())
}

fn verify_local_binder_bytes() -> Result<(), Box<dyn std::error::Error>> {
    use core::num::NonZeroI32;
    use lutin_android_bridge::native::{AppLocalBinder, LocalBinderError};
    use std::sync::Arc;

    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let reject = NonZeroI32::new(-9).ok_or("nonzero fixture status")?;
    if !matches!(
        AppLocalBinder::builder(|_, v| Ok(v)).with_bytes_handler(0, |_, _| Ok(0)),
        Err(LocalBinderError::InvalidByteLimit)
    ) {
        return Err("private Binder accepted an invalid byte-array budget".into());
    }
    let endpoint = AppLocalBinder::builder(|_, v| Ok(v))
        .with_bytes_handler(4, move |op, bytes| {
            counter.fetch_add(1, Ordering::Relaxed);
            match (op, bytes) {
                (1, [0x00, 0x7f, 0x80, 0xff]) => Ok(4),
                (2, []) => Ok(0),
                _ => Err(reject),
            }
        })?
        .with_byte_reply_handler(3, 4, move |operation, request| match operation {
            1 => Ok(request.iter().rev().copied().collect()),
            2 => Ok(vec![0x55; 5]),
            3 => Err(reject),
            _ => Ok(Vec::new()),
        })?
        .build()?;
    if endpoint.call_with_bytes(1, &[0x00, 0x7f, 0x80, 0xff])? != 4
        || endpoint.call_with_bytes(2, &[])? != 0
        || !matches!(endpoint.call_with_bytes(2, &[11; 5]), Err(LocalBinderError::BytePayloadTooLarge { maximum: 4 }))
        || !matches!(endpoint.call_with_bytes(5, &[]), Err(LocalBinderError::Rejected(code)) if code == reject)
        || calls.load(Ordering::Relaxed) != 3
        || endpoint.call_serialized(7, -5)? != -5
    {
        return Err("native bounded Binder payload was truncated, accepted over budget, or dispatched incorrectly".into());
    }
    let reply = endpoint.exchange_bytes(1, &[0xff, 0, 0x80])?;
    if !endpoint.exchange_bytes(9, &[])?.is_empty()
        || !matches!(endpoint.exchange_bytes(2, &[]), Err(LocalBinderError::ByteReplyTooLarge { maximum: 4 }))
        || !matches!(endpoint.exchange_bytes(3, &[]), Err(LocalBinderError::Rejected(code)) if code == reject)
        || !matches!(endpoint.exchange_bytes(1, &[0; 4]), Err(LocalBinderError::BytePayloadTooLarge { maximum: 3 }))
    {
        return Err("native Binder byte reply envelope or independent bounds mismatch".into());
    }
    let mut short = [core::mem::MaybeUninit::new(0x22); 2];
    if !matches!(
        endpoint.exchange_bytes_into(1, &[0xff, 0, 0x80], &mut short),
        Err(LocalBinderError::ByteReplyDestinationTooSmall { required: 3 })
    ) {
        return Err("private Binder accepted undersized caller reply storage".into());
    }
    // The allocator rejected the short buffer before offering its pointer.
    if short.iter().any(|byte| unsafe { byte.assume_init() } != 0x22) {
        return Err("private Binder wrote into a refused destination".into());
    }
    let mut storage = [core::mem::MaybeUninit::new(0x31); 5];
    if !endpoint.exchange_bytes_into(9, &[], &mut [])?.is_empty() {
        return Err("private Binder empty reply was not empty".into());
    }
    if !matches!(
        endpoint.exchange_bytes_into(3, &[], &mut storage),
        Err(LocalBinderError::Rejected(code)) if code == reject
    ) || !matches!(
        endpoint.exchange_bytes_into(2, &[], &mut storage),
        Err(LocalBinderError::ByteReplyTooLarge { maximum: 4 })
    ) {
        return Err("private Binder caller storage changed typed error handling".into());
    }
    let copied = endpoint.exchange_bytes_into(1, &[0xff, 0, 0x80], &mut storage)?;
    drop(endpoint);
    if reply != [0x80, 0, 0xff] || copied != [0x80, 0, 0xff] {
        return Err("native Binder byte reply did not outlive its own parcel and endpoint".into());
    }
    // The allocator offered only three bytes to the native reader.
    if storage[3..].iter().any(|byte| unsafe { byte.assume_init() } != 0x31) {
        return Err("private Binder caller reply touched its unused tail".into());
    }
    log::info!("LutinRS verified direct private Binder reply into caller-owned storage");
    Ok(())
}



// Tiny synthetic 3x2 RGBA PNG. No storage, network, or user pixels.
fn verify_native_image_decode(api_level: i32) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{DecodedAlphaMode, ImageDecodeError, ImageDecoder, ImageDecodeOptions};
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 3, 0, 0, 0, 2, 8, 6,
        0, 0, 0, 157, 116, 102, 26, 0, 0, 0, 26, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240,
        31, 12, 25, 254, 131, 201, 6, 118, 65, 89, 32, 197, 192, 0, 0, 136, 116, 8, 174, 129, 114,
        170, 62, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    if !matches!(
        ImageDecoder::new(PNG, ImageDecodeOptions::full(23)),
        Err(ImageDecodeError::ExceedsOutputBudget)
    ) {
        return Err("native image decode did not check output budget".into());
    }
    let mut decoder = ImageDecoder::new(PNG, ImageDecodeOptions::full(28))?;
    let layout = decoder.layout();
    if (layout.width(), layout.height(), layout.row_bytes()) != (3, 2, 12)
        || layout.required_bytes(16)? != 28
    {
        return Err("native RGBA decode geometry".into());
    }
    let mut output = [0x55; 32];
    if !matches!(
        decoder.decode_into(&mut output[..27], 16),
        Err(ImageDecodeError::DestinationTooSmall { required: 28 })
    ) {
        return Err("native image decode accepted a truncated output".into());
    }
    if output != [0x55; 32] {
        return Err("native image decode wrote after rejecting output dimensions".into());
    }
    let image = decoder.decode_into(&mut output, 16)?;
    if image.alpha_mode() != DecodedAlphaMode::Premultiplied
        || image.row(0) != Some(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255])
        || image.row(1) != Some(&[128, 0, 0, 128, 7, 17, 29, 255, 0, 0, 0, 0])
        || image.row(2).is_some()
        || output[28..] != [0x55; 4]
    {
        return Err("native PNG visible rows or premultiplied alpha mismatch".into());
    }
    output.fill(0x55);
    let mut decoder = ImageDecoder::new(PNG, ImageDecodeOptions::full(28))?.into_straight_alpha()?;
    let image = decoder.decode_into(&mut output, 16)?;
    if image.alpha_mode() != DecodedAlphaMode::Straight
        || image.row(1).and_then(|row| row.get(..8)) != Some(&[255, 0, 0, 128, 7, 17, 29, 255])
        || output[28..] != [0x55; 4]
    {
        return Err("native PNG did not preserve straight RGB and independent alpha".into());
    }
    if !matches!(ImageDecoder::new(PNG, ImageDecodeOptions::full(47))?.into_f16(), Err(ImageDecodeError::ExceedsOutputBudget)) {
        return Err("native F16 decoder accepted the smaller RGBA8-sized output budget".into());
    }
    let mut f16_decoder = ImageDecoder::new(PNG, ImageDecodeOptions::full(56))?.into_srgb()?.into_f16()?;
    const TAIL: u64 = 0xdead_beef_1234_5678;
    let mut half = [TAIL; 8];
    if !matches!(
        f16_decoder.decode_into(&mut half, 28),
        Err(ImageDecodeError::InvalidStride),
    ) || half != [TAIL; 8]
    {
        return Err("native F16 decoder wrote before rejecting its stride".into());
    }
    let f16 = f16_decoder.decode_into(&mut half, 32)?;
    {
        use lutin_android_bridge::native::PackedRgba10;
        const CANARY: u32 = 0x3a3a_5a5a;
        let mut projected = [CANARY; 8];
        if !matches!(f16.write_packed_rgba10(&mut projected[..6], 4),
        Err(ImageDecodeError::DestinationTooSmall { required: 28 }))
        || projected != [CANARY; 8]
        {
        return Err("F16 packed projection touched an undersized destination".into());
    }
        if f16.write_packed_rgba10(&mut projected, 4)? != 7
            || projected[0] != PackedRgba10::word_from_f16([0x3c00, 0, 0, 0x3c00])
            || projected[2] != PackedRgba10::word_from_f16([0, 0, 0x3c00, 0x3c00])
            || projected[3] != CANARY || projected[7] != CANARY
        {
            return Err("numeric F16 to packed RGBA10 output or padding changed".into());
        }
        log::info!("LutinRS verified Rust numeric packed RGBA10 from native F16 decode");
    }

    if f16.color_space() != lutin_android_bridge::native::DecodedColorSpace::Srgb
        || f16.alpha_mode() != DecodedAlphaMode::Premultiplied
        || f16.row_words(1).map(<[u64]>::len) != Some(3)
        || f16.row_words(2).is_some()
        || f16.pixel_bits(0, 0) != Some([0x3c00, 0, 0, 0x3c00])
        || f16.pixel_bits(2, 0) != Some([0, 0, 0x3c00, 0x3c00])
        || !f16.pixel_bits(0, 1).is_some_and(|pixel| (0x3800..=0x3810).contains(&pixel[3]))
        || half[7] != TAIL
    {
        return Err("native F16 RGBA channel bits, output bounds or mode mismatch".into());
    }
    if api_level >= 33 {
        use lutin_android_bridge::native::{DecodedColorSpace, PackedRgba10};
        let mut packed = ImageDecoder::new(PNG, ImageDecodeOptions::full(28))?.into_srgb()?.into_rgba10()?;
        const PRESERVE: u32 = 0xa5a5_5a5a;
        let mut words = [PRESERVE; 8];
        if !matches!(
            packed.decode_into(&mut words[..6], 16),
            Err(ImageDecodeError::DestinationTooSmall { required: 28 }),
        ) || words != [PRESERVE; 8] {
            return Err("native packed RGBA wrote before rejecting the destination size".into());
        }
        match packed.decode_into(&mut words, 16) {
            Ok(view) => {
                if view.color_space() != DecodedColorSpace::Srgb
                    || view.alpha_mode() != DecodedAlphaMode::Premultiplied
                    || view.pixel(0, 0) != Some(PackedRgba10 { red: 1023, green: 0, blue: 0, alpha: 3 })
                    || view.pixel(2, 0) != Some(PackedRgba10 { red: 0, green: 0, blue: 1023, alpha: 3 })
                    || view.row_words(1).map(<[u32]>::len) != Some(3)
                    || view.pixel(3, 0).is_some()
                    || words[7] != PRESERVE
                {
                    return Err("native packed 10-bit RGBA format or output bounds mismatch".into());
                }
                log::info!("LutinRS verified native packed 10-bit RGBA into caller words");
            }
            Err(ImageDecodeError::Native {
                operation: "AImageDecoder_decodeImage RGBA_1010102",
                status: -3, // ANDROID_IMAGE_DECODER_INVALID_CONVERSION
            }) => {
                if words != [PRESERVE; 8] {
                    return Err("native packed conversion refusal partially modified the output".into());
                }
                log::info!("LutinRS Android packed 10-bit conversion refused for this PNG without output");
            }
            Err(error) => return Err(error.into()),
        }
    }
    verify_hardware_rgba_decode(PNG)?;
    log::info!("LutinRS verified native RGBA decoding including F16 and direct hardware-buffer output");
    Ok(())
}

fn verify_hardware_rgba_decode(encoded: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        DecodedAlphaMode, DecodedColorSpace, HardwareBuffer, HardwareBufferUsage,
        ImageDecodeError, ImageDecoder, ImageDecodeOptions, PixelFormat,
    };
    let mut decoder = ImageDecoder::new(encoded, ImageDecodeOptions::full(8192))?.into_srgb()?;
    let mut wrong = HardwareBuffer::allocate(4, 2, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite)?;
    // SAFETY: this fixture owns both fresh allocations; no GPU or alias.
    let mut wrong_lock = unsafe { wrong.lock_write() }?;
    if !matches!(
        decoder.decode_into_hardware(&mut wrong_lock),
        Err(ImageDecodeError::IncompatibleHardwareDestination),
    ) {
        return Err("native decoder accepted a differently sized hardware buffer".into());
    }
    wrong_lock.unlock_sync()?;
    let mut buffer = HardwareBuffer::allocate(3, 2, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite)?;
    let mut locked = unsafe { buffer.lock_write() }?;
    let info = decoder.decode_into_hardware(&mut locked)?;
    locked.unlock_sync()?;
    if info.color_space != DecodedColorSpace::Srgb || info.alpha_mode != DecodedAlphaMode::Premultiplied {
        return Err("native hardware decode lost its pixel interpretation".into());
    }
    // SAFETY: successful full native decode and synchronous CPU unlock;
    // no sample will access the address range outside visible rows.
    let read = unsafe { buffer.lock_read() }?;
    if read.row(0) != Some(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255])
        || !read.row(1).is_some_and(|row| row[..4] == [128, 0, 0, 128])
        || read.row(2).is_some()
    {
        return Err("native hardware-buffer CPU-visible decoded rows changed".into());
    }
    read.unlock_sync()?;
    Ok(())
}

fn verify_native_png_encode(sealed_supported: bool) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{encode_native_png, ImageEncodeError, ImageDecoder, ImageDecodeOptions};
    use std::io::{self, Write};
    // App-owned synthetic premultiplied rows, including initialized stride padding.
    let rgba = [255, 0, 0, 255, 128, 0, 0, 128, 17, 17, 17, 17];
    let mut output = Vec::new();
    if !matches!(
        encode_native_png(&rgba, 2, 1, 12, 2, &mut output),
        Err(ImageEncodeError::OutputLimit)
    ) || output.len() > 2
    {
        return Err("native PNG output budget not enforced".into());
    }
    output.clear();
    struct BrokenSink;
    impl Write for BrokenSink {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "synthetic write failure",
            ))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    if !matches!(
        encode_native_png(&rgba, 2, 1, 12, 4096, &mut BrokenSink),
        Err(ImageEncodeError::Writer(error)) if error.kind() == io::ErrorKind::BrokenPipe
    ) {
        return Err("native PNG writer failure was lost".into());
    }
    let written = encode_native_png(&rgba, 2, 1, 12, 4096, &mut output)?;
    if written != output.len() || !output.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("native bitmap compressor did not emit a complete PNG stream".into());
    }
    let mut decoder = ImageDecoder::new(&output, ImageDecodeOptions::full(8))?;
    let mut decoded = [0; 8];
    let image = decoder.decode_into(&mut decoded, 8)?;
    if image.row(0) != Some(&rgba[..8]) || image.row(1).is_some() {
        return Err("native PNG premultiplied roundtrip mismatch".into());
    }
    verify_native_jpeg_webp_encode()?;
    verify_native_png16_encode()?;
    log::info!("LutinRS verified native PNG PNG16 JPEG WebP");
    if sealed_supported {
        encoded_shared_fixture::verify()?;
        log::info!("LutinRS verified native sealed PNG codec handoff");
    }
    Ok(())
}

fn verify_native_png16_encode() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        encode_native_linear_png16, ImageDecodeTargetSpace, ImageEncodeError, ImageDecoder, ImageDecodeOptions,
    };
    let pack = |channels: [u16; 4]| {
        let mut bytes = [0; 8];
        for (index, channel) in channels.into_iter().enumerate() {
            bytes[index * 2..index * 2 + 2].copy_from_slice(&channel.to_ne_bytes());
        }
        u64::from_ne_bytes(bytes)
    };
    let mut output = Vec::new();
    let pixels = [
        pack([0x241f, 0, 0, 0x3c00]),
        pack([0, 0, 0x3c00, 0x3c00]),
        u64::MAX, // Complete stride includes padding, which is not a pixel.
    ];
    if !matches!(encode_native_linear_png16(&pixels, 2, 1, 24, 8, &mut output),
        Err(ImageEncodeError::OutputLimit)) || !output.is_empty()
    {
        return Err("native PNG16 output limit leaked its buffered header".into());
    }
    if !matches!(encode_native_linear_png16(&[pack([0,0,0,0x7e00])], 1, 1, 8, 4096, &mut output),
        Err(ImageEncodeError::NonNormalizedF16Pixel)) || !output.is_empty()
    {
        return Err("native PNG16 accepted a NaN alpha".into());
    }
    let count = encode_native_linear_png16(&pixels, 2, 1, 24, 4096, &mut output)?;
    if count != output.len() || output.get(24) != Some(&16) {
        return Err("native half-float encoder did not emit a PNG16 stream".into());
    }
    let mut decoder = ImageDecoder::new(&output, ImageDecodeOptions::full(16))?
        .into_f16()?
        .into_target_space(ImageDecodeTargetSpace::ExtendedLinearSrgb)?;
    let mut restored = [0; 2];
    let view = decoder.decode_into(&mut restored, 16)?;
    let dark = view.pixel_bits(0, 0).ok_or("missing native PNG16 pixel")?;
    if dark[0].abs_diff(0x241f) > 6 || dark[1..] != [0,0,0x3c00]
        || view.pixel_bits(1, 0) != Some([0, 0, 0x3c00, 0x3c00])
    {
        return Err(format!("native PNG16 linear roundtrip mismatch: {dark:04x?}").into());
    }
    let mut words = [0xaaa5_555a; 3];
    if view.write_packed_rgba10(&mut words, 3)? != 2
        || !matches!(words[0] & 0x3ff, 16 | 17)
        || words[0] & !0x3ff != 3 << 30
        || words[1] != ((3 << 30) | (1023 << 20))
        || words[2] != 0xaaa5_555a
    {
        return Err("native PNG16 half-float packed projection mismatch".into());
    }
    {
        use lutin_android_bridge::native::{HardwareAllocationSupport, HardwareBuffer, HardwareBufferUsage, PixelFormat};
        let format = PixelFormat::Rgba1010102;
        let usage = HardwareBufferUsage::CpuReadWrite;
        match HardwareBuffer::allocation_support(2, 1, format, usage)? {
            HardwareAllocationSupport::Supported => {
                let mut native = HardwareBuffer::allocate(2, 1, format, usage)?;
                // SAFETY: sole fresh allocation, no GPU or producer aliases.
                let mut write = unsafe { native.lock_write() }?;
                view.write_hardware_rgba10(&mut write)?;
                write.unlock_sync()?;
                // SAFETY: wrote all visible words before synchronous unlock.
                let read = unsafe { native.lock_read() }?;
                let row = read.row(0).ok_or("native packed output row missing")?;
                let (pixels, padding) = row.as_chunks::<4>();
                if !padding.is_empty() || pixels.len() != 2
                    || pixels.iter().zip(&words[..2]).any(|(bytes, word)| u32::from_le_bytes(*bytes) != *word)
                {
                    return Err("F16 directly packed hardware bytes do not match Rust words".into());
                }
                read.unlock_sync()?;
                log::info!("LutinRS verified native F16 packed projection to own Android hardware buffer");
            }
            _ => log::info!("LutinRS F16 packed hardware destination is not exposed by this runtime"),
        }
    }
    {
        use lutin_android_bridge::native::{HardwareAllocationSupport, HardwareBuffer, HardwareBufferUsage, PixelFormat};
        let format = PixelFormat::RgbaF16;
        let shared = HardwareBufferUsage::CpuReadWriteGpuSampled;
        let gpu_sampled = HardwareBuffer::allocation_support(2, 1, format, shared)?
            == HardwareAllocationSupport::Supported;
        let usage = if gpu_sampled { shared } else { HardwareBufferUsage::CpuReadWrite };
        match HardwareBuffer::allocation_support(2, 1, format, usage)? {
            HardwareAllocationSupport::Supported => {
                let mut decoder = ImageDecoder::new(&output, ImageDecodeOptions::full(16))?
                    .into_f16()?.into_target_space(ImageDecodeTargetSpace::ExtendedLinearSrgb)?;
                let mut native = HardwareBuffer::allocate(2, 1, format, usage)?;
                // SAFETY: private new allocation; no active GPU or other access.
                let mut lock = unsafe { native.lock_write() }?;
                let metadata = decoder.decode_hardware(&mut lock)?;
                if metadata.color_space != view.color_space() || metadata.alpha_mode != view.alpha_mode() {
                    return Err("direct native F16 metadata mismatches the decoded words".into());
                }
                lock.unlock_sync()?;
                // SAFETY: native decoder completed every visible F16 word.
                let read = unsafe { native.lock_read() }?;
                let expected = view.row_words(0).ok_or("native F16 reference row missing")?;
                let actual = read.row(0).ok_or("native F16 hardware row missing")?;
                let (pixels, tail) = actual.as_chunks::<8>();
                if pixels.len() != 2 || !tail.is_empty()
                    || pixels.iter().zip(expected).any(|(pixel, word)| u64::from_ne_bytes(*pixel) != *word)
                {
                    return Err("direct Android F16 hardware decode mismatches exact bits".into());
                }
                read.unlock_sync()?;
                log::info!("LutinRS verified direct Android RGBA F16 decode into native hardware buffer");
                if gpu_sampled {
                    use lutin_android_bridge::native::{NativeVulkanInstance, VulkanError};
                    // Keep the same allocation: no upload, pixel copy, or
                    // reinterpretation between the decoder and Vulkan.
                    let binding = (|| -> Result<bool, VulkanError> {
                        let instance = NativeVulkanInstance::for_hardware_images()?;
                        let mut device = instance.hardware_image_device()?;
                        if device.f16_transfer_source_eligible(&native)? {
                            log::info!("LutinRS verified exact decoded F16 allocation is eligible for Vulkan transfer source");
                        } else {
                            log::info!("LutinRS exact decoded F16 Vulkan transfer source unavailable");
                        }
                        // SAFETY: CPU read unlock completed; this is the
                        // same private allocation and no GPU work is pending.
                        let bound = unsafe { device.bind_f16_buffer(&mut native) }?;
                        Ok(bound.dimensions() == (2, 1)
                            && bound.pixel_format() == format
                            && bound.allocation_size() != 0)
                    })();
                    match binding {
                        Ok(true) => log::info!("LutinRS verified Vulkan binds the same Android-decoded F16 buffer"),
                        Ok(false) => return Err("decoder-to-Vulkan F16 binding metadata mismatch".into()),
                        Err(VulkanError::DeviceUnsupported { .. }) => log::info!("LutinRS Android-decoded F16 Vulkan binding unavailable"),
                        Err(error) => return Err(error.into()),
                    }
                } else {
                    log::info!("LutinRS Android-decoded F16 Vulkan binding unavailable");
                }
            }
            _ => log::info!("LutinRS Android F16 CPU buffer allocation unavailable"),
        }
    }
    let mut reversed = Vec::new();
    encode_native_linear_png16(&[pixels[1], pixels[0]], 2, 1, 16, 4096, &mut reversed)?;
    let mut mismatch = Vec::new();
    encode_native_linear_png16(&pixels[..1], 1, 1, 8, 4096, &mut mismatch)?;
    verify_vulkan_f16_roundtrip([output.as_slice(), reversed.as_slice()], &mismatch)?;
    log::info!("LutinRS verified native PNG16 to numeric packed RGBA10");
    Ok(())
}

fn verify_vulkan_f16_roundtrip(pngs: [&[u8]; 2], mismatch: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        ImageDecodeTargetSpace, ImageDecoder, ImageDecodeOptions, NativeVulkanInstance,
        VulkanError, VulkanF16TransferError, VulkanFenceWait,
    };
    use std::time::Duration;
    let instance = match NativeVulkanInstance::for_hardware_images() {
        Ok(x) => x,
        Err(VulkanError::DeviceUnsupported { .. }) => {
            log::info!("LutinRS Vulkan decoder-backed F16 round trip unavailable");
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    let mut transfer = match instance.prepare_f16_transfer(2, 1) {
        Ok(x) => x,
        Err(VulkanF16TransferError::Vulkan(VulkanError::DeviceUnsupported { .. })) => {
            log::info!("LutinRS Vulkan decoder-backed F16 round trip unavailable");
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    let decoder = |encoded| ImageDecoder::new(encoded, ImageDecodeOptions::full(16))?
        .into_f16()?.into_target_space(ImageDecodeTargetSpace::ExtendedLinearSrgb);
    if !matches!(transfer.decode(&mut decoder(pngs[0])?), Err(VulkanF16TransferError::WrongPhase))
        || transfer.pixels().is_some()
        || transfer.wait(Duration::from_secs(2))? != VulkanFenceWait::Signaled {
        return Err("Vulkan failed the initial Android ownership handoff".into());
    }
    if transfer.dimensions() != (2, 1)
        || !matches!(transfer.decode(&mut decoder(mismatch)?),
            Err(VulkanF16TransferError::Decode(
                lutin_android_bridge::native::ImageDecodeError::IncompatibleHardwareDestination)))
        || transfer.pixel_row(0).is_some()
    {
        return Err("incorrect F16 geometry changed GPU ownership".into());
    }
    let mut previous = None;
    for png in pngs {
        let mut reference = [0u64; 2];
        let expected = decoder(png)?.decode_into(&mut reference, 16)?;
        let row = expected.row_words(0).ok_or("F16 CPU reference row missing")?;
        if previous.as_ref().is_some_and(|prior: &[u64; 2]| prior == row) {
            return Err("F16 reference patterns were not distinct".into());
        }
        let metadata = transfer.decode(&mut decoder(png)?)?;
        if metadata.color_space != expected.color_space() || metadata.alpha_mode != expected.alpha_mode() {
            return Err("F16 GPU input metadata mismatch".into());
        }
        transfer.submit_copy()?;
        if transfer.pixels().is_some()
            || !matches!(transfer.decode(&mut decoder(png)?), Err(VulkanF16TransferError::WrongPhase))
            || transfer.wait(Duration::from_secs(2))? != VulkanFenceWait::Signaled {
            return Err("Vulkan failed a finite F16 copy / release handoff".into());
        }
        let actual = transfer.pixels().ok_or("F16 Vulkan transfer lacks host pixels")?;
        if actual.len() != 2
            || actual.iter().zip(row).any(|(bytes, expected)| u64::from_ne_bytes(*bytes) != *expected) {
            return Err("Vulkan readback differs from Android-decoded F16 pixels".into());
        }
        if transfer.pixel_row(0) != Some(actual) || transfer.pixel_row(1).is_some()
            || !matches!(transfer.decode(&mut decoder(mismatch)?),
                Err(VulkanF16TransferError::Decode(
                    lutin_android_bridge::native::ImageDecodeError::IncompatibleHardwareDestination)))
            || transfer.pixels().is_none() {
            return Err("incorrect F16 geometry invalidated a completed copy".into());
        }
        previous = Some(reference);
    }
    use lutin_android_bridge::native::PixelRect;
    let crop = PixelRect::new(1, 0, 2, 1).ok_or("F16 test crop is empty")?;
    let outside = PixelRect::new(1, 0, 3, 1).ok_or("F16 test crop is empty")?;
    transfer.decode(&mut decoder(pngs[0])?)?;
    if !matches!(transfer.submit_copy_region(outside), Err(VulkanF16TransferError::InvalidRegion)) {
        return Err("out-of-range F16 GPU copy was admitted".into());
    }
    transfer.submit_copy_region(crop)?;
    if transfer.copied_region().is_some() || transfer.pixel_row(0).is_some()
        || transfer.wait(Duration::from_secs(2))? != VulkanFenceWait::Signaled {
        return Err("F16 region was exposed before the GPU release fence".into());
    }
    let mut reference = [0u64; 2];
    decoder(pngs[0])?.decode_into(&mut reference, 16)?;
    let only = [reference[1].to_ne_bytes()];
    if transfer.copied_region() != Some(crop) || transfer.pixels() != Some(&only)
        || transfer.pixel_row(0) != Some(&only) || transfer.pixel_row(1).is_some() {
        return Err("fenced F16 region exposed a wrong pixel or stale packing tail".into());
    }
    log::info!("LutinRS verified bounded exact F16 GPU readback without stale tail pixels");
    log::info!("LutinRS verified exact Android-decoded F16 pixels through Vulkan foreign ownership and copy");
    Ok(())
}

fn verify_native_jpeg_webp_encode() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        encode_native_image, ImageCompressionLevel, ImageEncodeError, ImageDecoder, ImageDecodeOptions,
        NativeImageEncoding,
    };
    // A platform encoder may prepend a VP8X/ICC chunk, so walk bounded RIFF
    // chunks instead of requiring the codec fourcc to be the first chunk.
    fn webp_codec(bytes: &[u8]) -> Option<&[u8]> {
        if !bytes.starts_with(b"RIFF") || bytes.get(8..12)? != b"WEBP" {
            return None;
        }
        let declared = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
        if declared.checked_add(8)? != bytes.len() {
            return None;
        }
        let mut chunks = bytes.get(12..)?;
        while !chunks.is_empty() {
            let (header, body) = chunks.split_at_checked(8)?;
            let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
            let tail = body.get(size.checked_add(size & 1)?..)?;
            match &header[..4] {
                tag @ (b"VP8 " | b"VP8L") if size > 0 => return Some(tag),
                _ => chunks = tail,
            }
        }
        None
    }

    let quality = ImageCompressionLevel::new(100).unwrap();
    let jpeg = NativeImageEncoding::Jpeg(quality);
    let mut output = Vec::new();
    let transparent = [128, 0, 0, 128, 0, 0, 0, 0];
    if !matches!(
        encode_native_image(jpeg, &transparent, 2, 1, 8, 4096, &mut output),
        Err(ImageEncodeError::JpegRequiresOpaquePixels)
    ) || !output.is_empty()
    {
        return Err("native JPEG silently accepted non-opaque pixels".into());
    }

    let pixel = [52_u8, 89, 131, 255];
    let mut row = pixel.repeat(16);
    row.extend_from_slice(&[0; 4]); // Not an alpha channel: this is stride padding.
    let padded_source = row.repeat(16);
    for encoding in [jpeg, NativeImageEncoding::WebpLossy(quality)] {
        output.clear();
        let count = encode_native_image(encoding, &padded_source, 16, 16, 68, 4096, &mut output)?;
        let signature = if encoding == jpeg {
            output.starts_with(&[0xff, 0xd8]) && output.ends_with(&[0xff, 0xd9])
        } else {
            webp_codec(&output) == Some(b"VP8 ")
        };
        if !signature || count != output.len() {
            return Err("native lossy encoder emitted the wrong format or size".into());
        }
        let mut decoder = ImageDecoder::new(&output, ImageDecodeOptions::full(1024))?;
        let mut decoded = [0; 1024];
        let image = decoder.decode_into(&mut decoded, 64)?;
        let row = image.row(15).ok_or("missing last native lossy row")?;
        if row.len() != 64
            || image.row(16).is_some()
            || row.as_chunks::<4>().0.iter().any(|sample| {
                sample[3] != 255
                    || sample[..3]
                        .iter()
                        .zip(pixel)
                        .any(|(&a, b)| a.abs_diff(b) > 5)
            })
        {
            return Err("native lossy image did not preserve the flat-color fixture".into());
        }
    }

    let lossless = NativeImageEncoding::WebpLossless {
        effort: ImageCompressionLevel::new(65).unwrap(),
    };
    output.clear();
    let count = encode_native_image(lossless, &transparent, 2, 1, 8, 4096, &mut output)?;
    if count != output.len() || webp_codec(&output) != Some(b"VP8L") {
        return Err("native lossless WebP emitted the wrong bitstream".into());
    }
    let mut decoder = ImageDecoder::new(&output, ImageDecodeOptions::full(8))?;
    let mut decoded = [0; 8];
    let image = decoder.decode_into(&mut decoded, 8)?;
    if image.row(0) != Some(&transparent) || image.row(1).is_some() {
        return Err("native lossless WebP alpha fixture changed on roundtrip".into());
    }
    Ok(())
}

fn verify_native_sampled_decode() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        encode_native_png, ImageDecodeError, ImageDecoder, ImageDecodeOptions, SampledImageDecode,
    };
    let pixel = [52, 89, 131, 255];
    let source = pixel.repeat(16 * 12);
    let mut png = Vec::new();
    encode_native_png(&source, 16, 12, 64, 4096, &mut png)?;
    let options = SampledImageDecode {
        sample_size: 2,
        max_source_pixels: 192,
        max_output_bytes: 212,
    };
    if !matches!(
        ImageDecoder::new(&png, ImageDecodeOptions::Sampled(SampledImageDecode {
            max_source_pixels: 191,
            ..options
        })),
        Err(ImageDecodeError::ExceedsSourcePixelBudget)
    ) || !matches!(
        ImageDecoder::new(&png, ImageDecodeOptions::Sampled(SampledImageDecode {
            max_output_bytes: 191,
            ..options
        })),
        Err(ImageDecodeError::ExceedsOutputBudget)
    ) {
        return Err("native sampled decode accepted an insufficient source or output cap".into());
    }
    let mut decoder = ImageDecoder::new(&png, ImageDecodeOptions::Sampled(options))?;
    let layout = decoder.layout();
    if (layout.width(), layout.height(), layout.required_bytes(36)?) != (8, 6, 212) {
        return Err("native half-size PNG returned unexpected geometry".into());
    }
    let mut output = [0x55_u8; 216];
    let view = decoder.decode_into(&mut output, 36)?;
    if (0..6).any(|row| {
        !view.row(row).is_some_and(|pixels| {
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|chunk| *chunk == pixel)
        })
    }) || output[212..] != [0x55; 4]
    {
        return Err("native half-size PNG pixels or tail canary mismatch".into());
    }
    verify_native_region_decode()?;
    log::info!("LutinRS verified native sampled and cropped RGBA decode with separate budgets");
    Ok(())
}

fn verify_native_region_decode() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        encode_native_png, ImageCrop, ImageDecodeError, ImageDecoder, ImageDecodeOptions, SampledImageDecode,
    };
    let source = (0..16u8)
        .flat_map(|i| [i * 11, i * 7, i * 13, 255])
        .collect::<Vec<_>>();
    let mut png = Vec::new();
    encode_native_png(&source, 4, 4, 16, 4096, &mut png)?;
    let options = SampledImageDecode {
        sample_size: 1,
        max_source_pixels: 16,
        max_output_bytes: 20,
    };
    let crop = ImageCrop {
        left: 1,
        top: 1,
        right: 3,
        bottom: 3,
    };
    if !matches!(
        ImageDecoder::new(&png, ImageDecodeOptions::Cropped(options, ImageCrop { right: 5, ..crop })),
        Err(ImageDecodeError::InvalidCrop),
    ) || !matches!(
        ImageDecoder::new(&png, ImageDecodeOptions::Cropped(SampledImageDecode {
            max_source_pixels: 15,
            ..options
        }, crop)),
        Err(ImageDecodeError::ExceedsSourcePixelBudget),
    ) {
        return Err("native image crop failed to validate its full source or bounds".into());
    }
    let mut decoder = ImageDecoder::new(&png, ImageDecodeOptions::Cropped(options, crop))?;
    let layout = decoder.layout();
    if (layout.width(), layout.height(), layout.required_bytes(12)?) != (2, 2, 20) {
        return Err("native image crop output layout mismatch".into());
    }
    let mut output = [0x4a; 24];
    let view = decoder.decode_into(&mut output, 12)?;
    if view.row(0) != Some(&source[20..28])
        || view.row(1) != Some(&source[36..44])
        || view.row(2).is_some()
        || output[20..] != [0x4a; 4]
    {
        return Err("native image crop pixels or tail canary mismatch".into());
    }
    let scaled = SampledImageDecode {
        sample_size: 2,
        max_output_bytes: 4,
        ..options
    };
    if !matches!(
        ImageDecoder::new(&png, ImageDecodeOptions::Cropped(scaled, crop)),
        Err(ImageDecodeError::InvalidCrop),
    ) {
        return Err("native image crop coordinates were not checked after sizing".into());
    }
    let mut decoder = ImageDecoder::new(&png, ImageDecodeOptions::Cropped(scaled, ImageCrop {
        left: 1,
        top: 1,
        right: 2,
        bottom: 2,
    }))?;
    let mut pixel = [0; 4];
    let view = decoder.decode_into(&mut pixel, 4)?;
    if !view
        .row(0)
        .is_some_and(|row| row.len() == 4 && row[3] == 255)
        || view.row(1).is_some()
    {
        return Err("native cropped thumbnail did not decode its one-pixel output".into());
    }
    Ok(())
}

fn verify_native_animation_decode() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AnimatedFrameBlend, AnimatedFrameDisposal, AnimatedImageRepeat,
        EncodedAnimationFrameRect, ImageDecoder, ImageDecodeOptions};
    use std::time::Duration;

    // Synthetic 4×3 GIF: an all-red frame, a one-pixel blue update with
    // restore-previous disposal, then a different one-pixel green update.
    const GIF: &[u8] = &[
        0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x04, 0x00, 0x03, 0x00, 0x81, 0x00, 0x00, 0xff, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x21, 0xff, 0x0b, 0x4e, 0x45,
        0x54, 0x53, 0x43, 0x41, 0x50, 0x45, 0x32, 0x2e, 0x30, 0x03, 0x01, 0x02, 0x00, 0x00, 0x21,
        0xf9, 0x04, 0x04, 0x0c, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00, 0x04, 0x00, 0x03,
        0x00, 0x00, 0x08, 0x08, 0x00, 0x01, 0x08, 0x1c, 0x48, 0x50, 0x60, 0x40, 0x00, 0x21, 0xf9,
        0x04, 0x0d, 0x16, 0x00, 0x02, 0x00, 0x2c, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00,
        0x81, 0xff, 0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x04,
        0x00, 0x03, 0x04, 0x04, 0x00, 0x21, 0xf9, 0x04, 0x05, 0x22, 0x00, 0x02, 0x00, 0x2c, 0x03,
        0x00, 0x02, 0x00, 0x01, 0x00, 0x01, 0x00, 0x81, 0xff, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x04, 0x00, 0x03, 0x04, 0x04, 0x00, 0x3b,
    ];
    let mut output = [0x7f; 60];
    {
        let decoder = ImageDecoder::new(GIF, ImageDecodeOptions::full(56))?;
        let mut animation = decoder.into_animation(&mut output, 20)?;
        if animation.repeat() != AnimatedImageRepeat::Finite(2) {
            return Err("native GIF repeat count mismatch".into());
        }
        let rectangles = [
            EncodedAnimationFrameRect { left: 0, top: 0, right: 4, bottom: 3 },
            EncodedAnimationFrameRect { left: 1, top: 1, right: 2, bottom: 2 },
            EncodedAnimationFrameRect { left: 3, top: 2, right: 4, bottom: 3 },
        ];
        for (index, (millis, rect)) in [120, 220, 340].into_iter().zip(rectangles).enumerate() {
            let update = animation.next_frame_with_source_damage()?
                .ok_or("missing native animation frame")?;
            let frame = update.frame;
            let metadata = update.metadata;
            let expected_damage = match index {
                0 => &rectangles[..1],
                1 => &rectangles[1..2],
                _ => &rectangles[1..3],
            };
            if update.source_damage.regions() != expected_damage {
                return Err("native GIF damage omitted the previous frame's restore or joined disjoint rectangles".into());
            }
            let disposal = if index == 1 { AnimatedFrameDisposal::RestorePrevious } else { AnimatedFrameDisposal::Keep };
            if metadata.source_rect != rect || [metadata.source_width, metadata.source_height] != [4, 3]
                || metadata.disposal != disposal
                || !matches!(metadata.blend, AnimatedFrameBlend::Replace | AnimatedFrameBlend::SourceOver)
                || (index == 0 && metadata.may_have_alpha_in_rect)
            {
                return Err(format!("native GIF metadata mismatch for frame {index}: {metadata:?}").into());
            }
            if frame.duration != Duration::from_millis(millis) {
                return Err("native animation frame duration mismatch".into());
            }
            for y in 0..3 {
                let row = frame.pixels.row(y).ok_or("missing native animation row")?;
                if row.len() != 16 {
                    return Err("native animation output stride mismatch".into());
                }
                for (x, px) in row.as_chunks::<4>().0.iter().enumerate() {
                    let expected = match (index, x, y) {
                        (1, 1, 1) => [0, 0, 255, 255],
                        (2, 3, 2) => [0, 255, 0, 255],
                        _ => [255, 0, 0, 255],
                    };
                    if *px != expected {
                        return Err(
                            "native animation composition or prior-frame restoration mismatch"
                                .into(),
                        );
                    }
                }
            }
        }
        if animation.next_frame()?.is_some() || animation.next_frame()?.is_some() {
            return Err("native animation did not remain ended".into());
        }
        animation.rewind()?;
        let (first, first_metadata) = animation
            .next_frame_with_metadata()?
            .ok_or("native animation rewind lost first frame")?;
        if first_metadata.source_rect != rectangles[0] {
            return Err("native animation rewind lost first frame metadata".into());
        }
        if first.duration != Duration::from_millis(120)
            || !first.pixels.row(2).is_some_and(|row| {
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|&pixel| pixel == [255, 0, 0, 255])
            })
        {
            return Err(
                "native animation rewind leaked pixels from the previous play-through".into(),
            );
        }
        let mixed = animation.next_frame_with_source_damage()?
            .ok_or("native animation changed read mode and lost a frame")?;
        if mixed.metadata.source_rect != rectangles[1] || mixed.source_damage.regions() != &rectangles[..1] {
            return Err("native animation assumed repaint continuity across different read modes".into());
        }
        animation.rewind()?;
        let reset = animation.next_frame_with_source_damage()?.ok_or("animation damage rewind lost first frame")?;
        if reset.source_damage.regions() != &rectangles[..1] {
            return Err("native animation rewind did not reset source damage".into());
        }
    }
    if output[56..] != [0x7f; 4] {
        return Err("native animation wrote past the authorized output span".into());
    }
    log::info!("LutinRS verified native GIF encoded metadata, disjoint source damage, restoration and rewind");
    Ok(())
}

fn verify_native_srgb_decode() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{DecodedColorSpace, ImageDecodeError, ImageDecodeTargetSpace, ImageDecoder, ImageDecodeOptions};
    // Synthetic one-pixel PNG: gamma 1.0 and sRGB chromaticities.
    // The explicit sRGB transform must change the three encoded linear
    // samples (13, 64, 144) according to the sRGB transfer function.
    const LINEAR_PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0xd, 0xa, 0x1a, 0xa, 0x0, 0x0, 0x0, 0xd, 0x49, 0x48, 0x44, 0x52,
        0x0, 0x0, 0x0, 0x1, 0x0, 0x0, 0x0, 0x1, 0x8, 0x6, 0x0, 0x0, 0x0, 0x1f, 0x15, 0xc4, 0x89,
        0x0, 0x0, 0x0, 0x4, 0x67, 0x41, 0x4d, 0x41, 0x0, 0x1, 0x86, 0xa0, 0x31, 0xe8, 0x96, 0x5f,
        0x0, 0x0, 0x0, 0x20, 0x63, 0x48, 0x52, 0x4d, 0x0, 0x0, 0x7a, 0x26, 0x0, 0x0, 0x80, 0x84,
        0x0, 0x0, 0xfa, 0x0, 0x0, 0x0, 0x80, 0xe8, 0x0, 0x0, 0x75, 0x30, 0x0, 0x0, 0xea, 0x60, 0x0,
        0x0, 0x3a, 0x98, 0x0, 0x0, 0x17, 0x70, 0x9c, 0xba, 0x51, 0x3c, 0x0, 0x0, 0x0, 0xd, 0x49,
        0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xe0, 0x75, 0x98, 0xf0, 0x1f, 0x0, 0x3, 0x18, 0x1,
        0xdd, 0x4, 0x57, 0xb2, 0x81, 0x0, 0x0, 0x0, 0x0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60,
        0x82,
    ];
    let mut native = ImageDecoder::new(LINEAR_PNG, ImageDecodeOptions::full(4))?;
    let mut native_bytes = [0; 4];
    if native.decode_into(&mut native_bytes, 4)?.color_space() != DecodedColorSpace::Native {
        return Err("native decode incorrectly labeled its output sRGB".into());
    }
    let mut srgb = native.into_srgb()?.into_srgb()?;
    let mut converted = [0; 4];
    let view = srgb.decode_into(&mut converted, 4)?;
    if view.color_space() != DecodedColorSpace::Srgb
        || native_bytes != [13, 64, 144, 255]
        || converted
            .iter()
            .zip([64, 137, 198, 255])
            .any(|(value, expected)| value.abs_diff(expected) > 2)
        || converted[3] != 255
    {
        return Err(
            format!("native sRGB transform: default={native_bytes:?}, sRGB={converted:?}").into(),
        );
    }
    if !matches!(
        ImageDecoder::new(LINEAR_PNG, ImageDecodeOptions::full(8))?
            .into_target_space(ImageDecodeTargetSpace::ExtendedLinearSrgb),
        Err(ImageDecodeError::TargetSpaceRequiresF16),
    ) {
        return Err("byte RGBA path accepted the extended linear output".into());
    }
    let mut floating = ImageDecoder::new(LINEAR_PNG, ImageDecodeOptions::full(8))?
        .into_f16()?
        .into_target_space(ImageDecodeTargetSpace::ExtendedLinearSrgb)?;
    let mut color = [0_u64];
    let linear = floating.decode_into(&mut color, 8)?;
    let bits = linear.pixel_bits(0, 0).ok_or("missing linear floating decode pixel")?;
    if linear.color_space() != DecodedColorSpace::ExtendedLinearSrgb
        || bits[3] != 0x3c00
        || bits[..3].iter().zip([0x2a87, 0x3404, 0x3885]).any(|(a, b)| a.abs_diff(b) > 24)
    {
        return Err(format!("native extended linear F16 decode: {bits:04x?}").into());
    }
    let mut p3 = floating.into_target_space(ImageDecodeTargetSpace::DisplayP3)?;
    let converted = p3.decode_into(&mut color, 8)?;
    let bits = converted.pixel_bits(0, 0).ok_or("missing Display P3 floating decode pixel")?;
    if converted.color_space() != DecodedColorSpace::DisplayP3
        || !(0x3400..=0x3680).contains(&bits[0])
        || !(0x3780..=0x38c0).contains(&bits[1])
        || !(0x39c0..=0x3a80).contains(&bits[2])
        || bits[3] != 0x3c00
    {
        return Err(format!("native Display P3 F16 transform: {bits:04x?}").into());
    }
    log::info!("LutinRS verified native sRGB Display P3 and extended-linear F16 data spaces");
    Ok(())
}

fn verify_native_allocation_commit(cache: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AppFileAllocationLimitExceeded, AtomicFile, AtomicFileCommitError};
    use std::{ffi::OsStr, fs, io::Write};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let tag = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = cache.join(format!("lutinrs-allocation-cap-{}-{tag}", std::process::id()));
    fs::create_dir(&path)?;
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let _cleanup = Cleanup(path.clone());
    let dir = fs::File::open(&path)?;
    let name = OsStr::new("result");
    let mut stage = AtomicFile::begin(&dir, name)?;
    stage.write_all(&[27; 4096])?;
    let Err(AtomicFileCommitError::BeforePublish(error)) = stage.commit_if_absent_with_allocated_limit(0) else {
        return Err("reported allocated cap did not reject the synced file".into());
    };
    let exceeded = error.get_ref().and_then(|e| e.downcast_ref::<AppFileAllocationLimitExceeded>())
        .ok_or("missing allocation-cap reason")?;
    if exceeded.limit_bytes != 0 || exceeded.observed_bytes == 0 || fs::read_dir(&path)?.next().is_some() {
        return Err("allocation cap retained a private stage or target".into());
    }
    let mut stage = AtomicFile::begin(&dir, name)?;
    stage.write_all(&[17; 4096])?;
    let stats = stage.commit_if_absent_with_allocated_limit(1 << 20)?;
    if stats.logical_bytes != 4096 || stats.allocated_bytes == 0 || stats.allocated_bytes > 1 << 20
        || fs::read(path.join(name))? != [17; 4096]
    {
        return Err("in-budget publication differed from the staged file".into());
    }
    let mut collision = AtomicFile::begin(&dir, name)?;
    collision.write_all(&[19; 4096])?;
    if !matches!(collision.commit_if_absent_with_allocated_limit(1 << 20),
        Err(AtomicFileCommitError::BeforePublish(error)) if error.kind() == std::io::ErrorKind::AlreadyExists)
        || fs::read(path.join(name))? != [17; 4096]
        || fs::read_dir(&path)?.count() != 1
    {
        return Err("allocation policy replaced an existing file or retained a stage".into());
    }
    log::info!("LutinRS verified synced private allocation cap refuses before atomic no-replace publication");
    Ok(())
}

fn verify_native_png_file(cache: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        encode_native_png, probe_native_image_source_header_from_file, AtomicFile,
        ImageDecodeError, ImageDecoder, ImageDecodeOptions, SampledImageDecode,
    };
    use std::{
        ffi::OsStr,
        fs,
        io::{Read, Seek, SeekFrom},
    };
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let index = NEXT.fetch_add(1, Ordering::Relaxed);
    let folder = cache.join(format!("lutinrs-native-png-{}-{index}", std::process::id()));
    fs::create_dir(&folder)?;
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("frame.png"));
            let _ = fs::remove_file(self.0.join("truncated.png"));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let _cleanup = Cleanup(folder.clone());
    let mut directory = fs::File::open(&folder)?;
    if !matches!(
        ImageDecoder::new(&mut directory, ImageDecodeOptions::full(16)),
        Err(ImageDecodeError::InvalidInput)
    ) {
        return Err("native PNG accepted a non-regular file".into());
    }
    let name = OsStr::new("frame.png");
    let file_path = folder.join(name);
    let rgba = [
        12, 37, 80, 255, 12, 37, 80, 255, 12, 37, 80, 255, 12, 37, 80, 255,
    ];
    let mut stage = AtomicFile::begin(&directory, name)?;
    encode_native_png(&rgba, 2, 2, 8, 4096, &mut stage)?;
    if file_path.try_exists()? {
        return Err("native PNG exposed its destination before commit".into());
    }
    stage.commit()?;

    let mut file = fs::File::open(&file_path)?;
    let encoded_bytes = file.metadata()?.len();
    file.seek(SeekFrom::Start(4))?;
    if !matches!(probe_native_image_source_header_from_file(&mut file, encoded_bytes - 1, 4),
        Err(ImageDecodeError::ExceedsEncodedByteBudget))
        || file.stream_position()? != 4
    {
        return Err("native PNG file header ignored encoded admission or sought before rejecting".into());
    }
    let metadata = probe_native_image_source_header_from_file(&mut file, encoded_bytes, 4)?;
    if (metadata.width, metadata.height, metadata.mime.as_ref()) != (2, 2, "image/png")
        || !matches!(probe_native_image_source_header_from_file(&mut file, encoded_bytes, 3),
            Err(ImageDecodeError::ExceedsSourcePixelBudget))
    {
        return Err("native PNG file header dimensions, MIME or source rejection".into());
    }
    let truncated_path = folder.join("truncated.png");
    fs::write(&truncated_path, b"\x89PNG\r\n\x1a")?;
    let mut truncated = fs::File::open(truncated_path)?;
    if !matches!(probe_native_image_source_header_from_file(&mut truncated, 16, 4),
        Err(ImageDecodeError::Native { operation: "AImageDecoder_createFromFd", .. }))
    {
        return Err("native PNG header accepted a truncated signature".into());
    }
    log::info!("LutinRS verified direct file PNG header dimensions and budgets without decoding pixels");
    file.seek(SeekFrom::Start(4))?;
    {
        let mut decoder = ImageDecoder::new(&mut file, ImageDecodeOptions::full(16))?;
        let mut bytes = [0; 16];
        decoder.decode_into(&mut bytes, 8)?;
        if bytes != rgba {
            return Err("native PNG file output did not match the committed image".into());
        }
    }
    {
        let mut decoder = ImageDecoder::new(&mut file, ImageDecodeOptions::Sampled(SampledImageDecode {
            sample_size: 2,
            max_source_pixels: 4,
            max_output_bytes: 4,
        }))?;
        let mut bytes = [0; 4];
        decoder.decode_into(&mut bytes, 4)?;
        if (decoder.layout().width(), decoder.layout().height()) != (1, 1) || bytes != rgba[..4] {
            return Err("native PNG file thumbnail mismatch".into());
        }
    }
    let mut header = [0; 8];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut header)?;
    if header != *b"\x89PNG\r\n\x1a\n" {
        return Err("native PNG decoder closed its borrowed file".into());
    }
    log::info!("LutinRS verified direct PNG file decode after atomic publication");
    Ok(())
}

fn verify_native_queue_color_tags() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AppRgbaQueue, ImageQueueError, PixelRect, RgbaColorTag};
    let result = std::thread::spawn(|| -> Result<(), String> {
        let pixel = [48, 88, 173, 255];
        let mut queue = AppRgbaQueue::new(3, 2, 2).map_err(|e| e.to_string())?;
        let consumer_default = queue.consumer_default_color_tag().map_err(|e| e.to_string())?;
        queue
            .set_color_tag(RgbaColorTag::LinearSrgb)
            .map_err(|e| e.to_string())?;
        if queue.producer_color_tag().map_err(|e| e.to_string())? != RgbaColorTag::LinearSrgb {
            return Err("native window did not accept the linear producer tag".into());
        }
        if queue.consumer_default_color_tag().map_err(|e| e.to_string())? != consumer_default {
            return Err("linear producer tag changed the native consumer default".into());
        }
        queue
            .post_rgba_generated(|_, _| pixel)
            .map_err(|e| e.to_string())?;
        if !matches!(
            queue.set_color_tag(RgbaColorTag::Srgb),
            Err(ImageQueueError::QueueFull)
        ) {
            return Err("queue accepted relabeling during a pending frame".into());
        }
        let frame = queue
            .try_acquire_frame()
            .map_err(|e| e.to_string())?
            .ok_or("missing linear frame")?;
        if frame.info().submitted_color_tag != Some(RgbaColorTag::LinearSrgb) {
            return Err("app queue lost its tracked linear producer tag".into());
        }
        let linear_report = frame.reported_color_tag().map_err(|e| e.to_string())?;
        let image = frame.map().map_err(|e| e.to_string())?;
        let expected = pixel.repeat(3);
        if image.row(0) != Some(expected.as_slice()) || image.row(1) != Some(expected.as_slice()) {
            return Err("changing color metadata converted pixels".into());
        }
        drop(image);

        queue
            .set_color_tag(RgbaColorTag::Srgb)
            .map_err(|e| e.to_string())?;
        if queue.producer_color_tag().map_err(|e| e.to_string())? != RgbaColorTag::Srgb {
            return Err("native window did not accept the sRGB producer tag".into());
        }
        if queue.consumer_default_color_tag().map_err(|e| e.to_string())? != consumer_default {
            return Err("sRGB producer tag changed the native consumer default".into());
        }
        log::info!("LutinRS verified native RGBA consumer default distinct from producer tags");
        let rect = PixelRect::new(0, 0, 1, 1).ok_or("bad synthetic damage bounds")?;
        if !matches!(
            queue.post_rgba_damage(rect, |_, _| unreachable!()),
            Err(ImageQueueError::MissingInitialFrame)
        ) {
            return Err("color change did not invalidate the damage baseline".into());
        }
        queue
            .post_rgba_generated(|_, _| pixel)
            .map_err(|e| e.to_string())?;
        let image = queue
            .try_acquire()
            .map_err(|e| e.to_string())?
            .ok_or("missing sRGB frame")?;
        let srgb_report = image.reported_color_tag().map_err(|e| e.to_string())?;
        if image.info().submitted_color_tag != Some(RgbaColorTag::Srgb)
            || image.row(0) != Some(expected.as_slice())
            || image.row(1) != Some(expected.as_slice())
        {
            return Err("app queue lost its sRGB producer tag or original bytes".into());
        }
        log::info!(
            "LutinRS AImage format-derived or native reports: {linear_report:?}, {srgb_report:?}"
        );
        Ok(())
    })
    .join()
    .map_err(|_| "native color tags worker panicked")?;
    result?;
    log::info!("LutinRS verified native RGBA producer tags and separate consumer reporting");
    Ok(())
}

fn verify_native_latest_queue() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AppRgbaQueue, ImageQueueError, PixelRect};
    let result = std::thread::spawn(|| -> Result<(), String> {
        let earlier = [211, 31, 62, 255];
        let latest = [17, 97, 199, 255];
        let mut queue = AppRgbaQueue::new_latest(4, 3, 2).map_err(|e| e.to_string())?;
        if !matches!(
            queue.post_rgba_damage(
                PixelRect::new(0, 0, 1, 1).ok_or("invalid synthetic damage rectangle")?,
                |_, _| unreachable!()
            ),
            Err(ImageQueueError::DamageRequiresLosslessQueue)
        ) {
            return Err("preview queue did not reject damage updates".into());
        }
        queue
            .post_rgba_generated(|_, _| earlier)
            .map_err(|e| e.to_string())?;
        queue
            .post_rgba_generated(|_, _| latest)
            .map_err(|e| e.to_string())?;
        if queue.queued() != 2
            || !matches!(
                queue.post_rgba_generated(|_, _| unreachable!()),
                Err(ImageQueueError::QueueFull)
            )
        {
            return Err("preview producer exceeded its two-submission cap".into());
        }
        let frame = queue
            .try_acquire()
            .map_err(|e| e.to_string())?
            .ok_or("missing newest native image")?;
        for y in 0..3 {
            let row = frame.row(y).ok_or("missing native preview row")?;
            if row.len() != 16 || !row.as_chunks::<4>().0.iter().all(|pixel| *pixel == latest) {
                return Err("preview consumer returned an older frame or malformed pixels".into());
            }
        }
        drop(frame);
        if queue.queued() != 0 || queue.try_discard().map_err(|e| e.to_string())? {
            return Err("preview consumer did not drain older submissions".into());
        }
        queue
            .post_rgba_generated(|_, _| earlier)
            .map_err(|e| e.to_string())?;
        if !queue.try_discard().map_err(|e| e.to_string())? || queue.queued() != 0 {
            return Err("preview queue could not reuse/drain capacity".into());
        }
        Ok(())
    })
    .join()
    .map_err(|_| "native preview worker failed")?;
    result?;
    log::info!("LutinRS verified newest native RGBA preview and bounded backlog");
    Ok(())
}

fn verify_native_rgba_queue() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        AppRgbaImage, AppRgbaQueue, FdInterest, FdToken, ImageQueueError, ImageReadiness,
        ImageReadinessEvent, NativeLooper, PixelRect, PollEvent, WindowError,
    };
    fn wait_ready(
        looper: &mut NativeLooper,
        token: FdToken,
        readiness: &mut ImageReadiness,
    ) -> Result<(), Box<dyn std::error::Error>> {
        for _ in 0..20 {
            let result = looper.poll_once(std::time::Duration::from_millis(100))?;
            if matches!(result.event, PollEvent::Ready { token: found, events }
                if found == token && events.readable() && !events.error())
                && readiness.drain()? == ImageReadinessEvent::Ready
            {
                return Ok(());
            }
        }
        Err("app RGBA queue did not deliver a native readiness event".into())
    }
    fn require_readiness_closed(
        readiness: &mut ImageReadiness,
    ) -> Result<(), Box<dyn std::error::Error>> {
        for _ in 0..8 {
            match readiness.drain()? {
                ImageReadinessEvent::Closed => return Ok(()),
                ImageReadinessEvent::Idle => break,
                ImageReadinessEvent::Ready => continue,
            }
        }
        Err("RGBA readiness channel did not close".into())
    }
    fn check_pixels(
        image: &AppRgbaImage<'_>,
        expected: &[u8],
    ) -> Result<(), Box<dyn std::error::Error>> {
        let rows = image.rows();
        if (rows.width(), rows.height()) != (7, 5) || image.row(5).is_some() {
            return Err("RGBA image geometry".into());
        }
        for y in 0..rows.height() {
            if image.row(y) != Some(&expected[y * 28..(y + 1) * 28]) {
                // Private deterministic test bytes only, never user pixels.
                let got = image.row(y).and_then(|row| row.get(..4));
                return Err(format!(
                    "RGBA synthetic row {y} first four={got:?}, expected={:?}",
                    &expected[y * 28..y * 28 + 4]
                )
                .into());
            }
        }
        Ok(())
    }
    fn receive(
        queue: &mut AppRgbaQueue,
        expected: &[u8],
    ) -> Result<(), Box<dyn std::error::Error>> {
        for _ in 0..20 {
            if let Some(image) = queue.try_acquire()? {
                return check_pixels(&image, expected);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Err("app RGBA queue returned no image".into())
    }
    std::thread::spawn(|| -> Result<(), String> {
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let mut queue = AppRgbaQueue::new(7, 5, 2)?;
            let mut looper = NativeLooper::prepare()?;
            let mut readiness = queue.attach_readiness()?;
            let mut token = looper.register(readiness.try_clone_poll_fd()?, FdInterest::Read)?;
            if readiness.drain()? != ImageReadinessEvent::Idle
                || !matches!(
                    queue.attach_readiness(),
                    Err(ImageQueueError::ReadinessAlreadyAttached)
                )
            {
                return Err("initial RGBA readiness state".into());
            }
            let request = PixelRect::new(2, 1, 4, 3).ok_or("RGBA damage fixture bounds")?;
            if !matches!(
                queue.post_rgba_damage(request, |_, _| panic!("generator ran before baseline")),
                Err(ImageQueueError::MissingInitialFrame)
            ) {
                return Err("RGBA damage allowed before baseline".into());
            }
            let first: Vec<u8> = (0..140).map(|n| n as u8).collect();
            let second: Vec<u8> = first.iter().map(|n| 255 - n).collect();
            if queue.try_acquire()?.is_some()
                || !matches!(
                    queue.post_rgba(&first[..139]),
                    Err(ImageQueueError::InvalidFrame)
                )
            {
                return Err("initial RGBA queue state".into());
            }
            queue.post_rgba(&first)?;
            if !matches!(queue.post_rgba(&second), Err(ImageQueueError::QueueFull))
                || queue.queued() != 1
            {
                return Err("RGBA native queue backpressure".into());
            }
            wait_ready(&mut looper, token, &mut readiness)?;
            receive(&mut queue, &first)?;
            let mut visits = 0;
            queue.post_rgba_generated(|x, y| {
                assert_eq!(visits, y * 7 + x);
                visits += 1;
                let n = ((y * 7 + x) * 4) as u8;
                [255 - n, 254 - n, 253 - n, 252 - n]
            })?;
            if visits != 35
                || !matches!(
                    queue.post_rgba_generated(|_, _| panic!("generator called on a full queue")),
                    Err(ImageQueueError::QueueFull)
                )
            {
                return Err("RGBA native queue single-flight guarantee".into());
            }
            wait_ready(&mut looper, token, &mut readiness)?;
            receive(&mut queue, &second)?;
            looper.remove(token)?;
            queue.stop_readiness()?;
            require_readiness_closed(&mut readiness)?;
            readiness = queue.attach_readiness()?;
            token = looper.register(readiness.try_clone_poll_fd()?, FdInterest::Read)?;
            queue.post_rgba(&first)?;
            wait_ready(&mut looper, token, &mut readiness)?;
            receive(&mut queue, &first)?;
            let invalid = PixelRect::new(2, 1, 8, 3).ok_or("valid rect outside fixture")?;
            if !matches!(
                queue.post_rgba_damage(invalid, |_, _| panic!("out-of-bounds generator called")),
                Err(ImageQueueError::Window(WindowError::InvalidDamage))
            ) {
                return Err("RGBA invalid damage bounds accepted".into());
            }
            let mut rendered = [false; 35];
            let mark = [212, 58, 102, 255];
            let actual = queue.post_rgba_damage(request, |x, y| {
                assert!(!rendered[y * 7 + x]);
                rendered[y * 7 + x] = true;
                if request.x().contains(&x) && request.y().contains(&y) {
                    mark
                } else {
                    let offset = (y * 7 + x) * 4;
                    [
                        first[offset],
                        first[offset + 1],
                        first[offset + 2],
                        first[offset + 3],
                    ]
                }
            })?;
            if !actual.covers(request)
                || !actual.fits_in(7, 5)
                || rendered.iter().enumerate().any(|(index, visited)| {
                    *visited
                        != (actual.x().contains(&(index % 7)) && actual.y().contains(&(index / 7)))
                })
            {
                return Err("RGBA native damage returned an invalid redraw area".into());
            }
            let mut expected = first.clone();
            for y in request.y() {
                for x in request.x() {
                    let offset = (y * 7 + x) * 4;
                    expected[offset..offset + 4].copy_from_slice(&mark);
                }
            }
            wait_ready(&mut looper, token, &mut readiness)?;
            receive(&mut queue, &expected)?;
            let count = rendered.into_iter().filter(|visited| *visited).count();
            log::info!("LutinRS verified native RGBA damage redraw covering {count}/35 pixels");
            if queue.try_discard()? {
                return Err("empty RGBA queue reported a discarded frame".into());
            }
            // Metadata-only acquisition can be dropped without reading a plane.
            queue.post_rgba(&second)?;
            wait_ready(&mut looper, token, &mut readiness)?;
            let frame = queue
                .try_acquire_frame()?
                .ok_or("RGBA metadata frame missing")?;
            let info = frame.info();
            if (info.width, info.height) != (7, 5) || info.timestamp_ns <= 0 {
                return Err("RGBA metadata geometry or producer timestamp".into());
            }
            drop(frame);
            // Discard a different frame without walking metadata or mapping planes.
            queue.post_rgba(&second)?;
            wait_ready(&mut looper, token, &mut readiness)?;
            if !queue.try_discard()? || queue.queued() != 0 {
                return Err("RGBA discard did not release the exact frame".into());
            }
            // A later frame still maps on demand with the same metadata and bytes.
            queue.post_rgba(&first)?;
            wait_ready(&mut looper, token, &mut readiness)?;
            let frame = queue
                .try_acquire_frame()?
                .ok_or("RGBA on-demand frame missing")?;
            let info = frame.info();
            let mapped = frame.map()?;
            if mapped.info() != info || mapped.timestamp_ns() != info.timestamp_ns {
                return Err("RGBA metadata changed while mapping".into());
            }
            check_pixels(&mapped, &first)?;
            drop(mapped);
            log::info!("LutinRS verified native RGBA metadata, discard and on-demand mapping");
            looper.remove(token)?;
            if queue.try_acquire()?.is_some() || queue.queued() != 0 {
                return Err("RGBA queue drain".into());
            }
            drop(queue);
            require_readiness_closed(&mut readiness)?;
            #[cfg(panic = "unwind")]
            {
                use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
                let mut queue = AppRgbaQueue::new(7, 5, 2)?;
                let unwind = catch_unwind(AssertUnwindSafe(|| {
                    queue.post_rgba_generated(|x, y| {
                        if (x, y) == (2, 1) {
                            // Fixture-only unwind; do not run the process panic hook.
                            resume_unwind(Box::new("synthetic partial RGBA image"));
                        }
                        [17, 42, 113, 255]
                    })
                }));
                if unwind.is_ok()
                    || queue.queued() != 0
                    || !matches!(queue.try_acquire(), Err(ImageQueueError::Poisoned))
                {
                    return Err("partially generated RGBA frame escaped".into());
                }
            }
            Ok(())
        })();
        result.map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "RGBA worker panicked")??;
    log::info!("LutinRS verified direct NDK app RGBA image queue with native readiness and generated pixels");
    Ok(())
}

type GpuImportProbe = (bool, Option<lutin_android_bridge::native::NativeSyncFence>);

fn verify_gpu_import() -> Result<Option<lutin_android_bridge::native::NativeSyncFence>, Box<dyn std::error::Error>> {
    // Own buffer filled on CPU and read via an EGLImage texture FBO.
    // This is not a screen readback, camera frame or external buffer.
    let (supported, completed_fence) = std::thread::spawn(|| -> Result<GpuImportProbe, String> {
        use lutin_android_bridge::native::{
            EglDisplay, EglImageError, EglSurfaceKind, HardwareBuffer, HardwareBufferUsage,
            PixelFormat,
        };
        #[link(name = "GLESv2")]
        unsafe extern "C" {
            fn glGenFramebuffers(n: i32, names: *mut u32);
            fn glBindFramebuffer(target: u32, name: u32);
            fn glFramebufferTexture2D(
                target: u32,
                attachment: u32,
                texture_target: u32,
                texture: u32,
                level: i32,
            );
            fn glCheckFramebufferStatus(target: u32) -> u32;
            fn glReadPixels(
                x: i32,
                y: i32,
                w: i32,
                h: i32,
                format: u32,
                kind: u32,
                data: *mut core::ffi::c_void,
            );
            fn glDeleteFramebuffers(n: i32, names: *const u32);
            fn glGetError() -> u32;
            fn glIsTexture(name: u32) -> u8;
            fn glEnable(capability: u32);
            fn glDisable(capability: u32);
            fn glScissor(x: i32, y: i32, width: i32, height: i32);
            fn glClearColor(r: f32, g: f32, b: f32, a: f32);
            fn glClear(mask: u32);
        }
        let result = (|| -> Result<GpuImportProbe, Box<dyn std::error::Error>> {
            let display = EglDisplay::initialize_default()?;
            let config = display.rgba8_config(EglSurfaceKind::Pbuffer)?;
            let mut surface = config.pbuffer(16, 8)?;
            let mut context = config.context()?;
            let mut current = context.bind(&mut surface)?;
            if !current.supports_hardware_texture()? {
                return Ok((false, None));
            }
            let mut buffer = HardwareBuffer::allocate(
                8,
                8,
                PixelFormat::Rgba8888,
                HardwareBufferUsage::GpuRenderTarget,
            )?;
            // SAFETY: fresh private allocation, no competing producers.
            let mut write = unsafe { buffer.lock_write() }?;
            let frame = [0u8, 255, 0, 255].repeat(8 * 8);
            write.write_packed(&frame)?;
            write.unlock_sync()?;
            // SAFETY: synchronous CPU unlock; no external producer/consumer.
            let mut texture = match unsafe { current.import_hardware_texture(&mut buffer) } {
                Ok(texture) => texture,
                Err(EglImageError::DeviceUnsupported { .. }) => return Ok((false, None)),
                Err(error) => return Err(error.into()),
            };
            let sample_rgba = |texture_name: u32, x: i32, y: i32| -> Result<[u8; 4], Box<dyn std::error::Error>> {
                let mut framebuffer = 0;
                let mut pixel = [0_u8; 4];
                // SAFETY: the current ES2 context owns this texture and FBO;
                // glReadPixels writes four bytes to our local array.
                let status = unsafe {
                    glGenFramebuffers(1, &mut framebuffer);
                    glBindFramebuffer(0x8d40, framebuffer);
                    glFramebufferTexture2D(0x8d40, 0x8ce0, 0x0de1, texture_name, 0);
                    let status = glCheckFramebufferStatus(0x8d40);
                    if status == 0x8cd5 {
                        glReadPixels(x, y, 1, 1, 0x1908, 0x1401, pixel.as_mut_ptr().cast());
                    }
                    glBindFramebuffer(0x8d40, 0);
                    glDeleteFramebuffers(1, &framebuffer);
                    status
                };
                if unsafe { glGetError() } != 0 || status != 0x8cd5 {
                    return Err("app-owned EGLImage texture readback failed".into());
                }
                Ok(pixel)
            };
            if sample_rgba(texture.texture_name(), 3, 3)? != [0, 255, 0, 255] {
                return Err("app-owned EGLImage texture readback mismatch".into());
            }
            let completed_fence = match texture.completion_sync_fence() {
                Ok(early) => {
                    match texture.enqueue_sync_wait(&early) {
                        Ok(()) => log::info!("LutinRS verified own GPU server fence wait"),
                        Err(EglImageError::DeviceUnsupported { .. }) => {
                            log::info!("LutinRS GPU server fence wait extensions unavailable");
                        }
                        Err(error) => return Err(error.into()),
                    }
                    // This command is after the queued dependency. No wait
                    // is added to the feature's calling (CPU) thread.
                    let fence = texture.completion_sync_fence()?;

                    // A fresh worker moves the original merged descriptor
                    // into its direct native Looper, with no second owner.
                    let combined = early.merge(c"lutinrs-frame-ready", &fence)?;
                    let completed = std::thread::spawn(move || -> Result<lutin_android_bridge::native::NativeSyncFence, String> {
                        use lutin_android_bridge::native::{FdInterest, NativeLooper, PollEvent, SyncFenceStatus};
                        let result = (|| -> Result<lutin_android_bridge::native::NativeSyncFence, Box<dyn std::error::Error>> {
                            use std::os::fd::{AsFd, AsRawFd, OwnedFd};
                            let mut looper = NativeLooper::prepare()?;
                            let original = combined.into_fd();
                            let number = original.as_raw_fd();
                            let token = looper.register(original, FdInterest::Read)?;
                            for _ in 0..20 {
                                let event =
                                    looper.poll_once(std::time::Duration::from_millis(100))?;
                                if let PollEvent::Ready {
                                    token: found,
                                    events,
                                } = event.event
                                {
                                    if found == token && events.readable() && !events.error() {
                                        let borrowed = looper.descriptor(token).ok_or("native fence registration missing")?;
                                        if borrowed.as_raw_fd() != number
                                            || lutin_android_bridge::native::NativeSyncFence::status_of(borrowed)? != SyncFenceStatus::Signaled
                                        {
                                            return Err("borrowed native fence status lost descriptor ownership or completion".into());
                                        }
                                        let original = looper.remove(token)?.ok_or("native fence owner not returned by Looper")?;
                                        let (combined, status) = lutin_android_bridge::native::NativeSyncFence::adopt(original)?;
                                        if combined.as_fd().as_raw_fd() != number || status != SyncFenceStatus::Signaled
                                            || early.wait_for_signal(std::time::Duration::from_millis(80))? != SyncFenceStatus::Signaled
                                            || fence.status()? != SyncFenceStatus::Signaled
                                        {
                                            return Err("merged GPU sync-file did not preserve both dependencies".into());
                                        }
                                        log::info!("LutinRS verified original GPU fence status borrowed from its Looper registration");
                                        use lutin_android_bridge::native::{NativeEventCounter, NativeSyncFence, SyncFenceAnyWait, SyncFenceGroupWait};
                                        let mut cancel = NativeEventCounter::new()?;
                                        let one = std::num::NonZeroU64::MIN;
                                        cancel.sender()?.notify(one)?;
                                        let inputs = [&early, &fence];
                                        if NativeSyncFence::wait_any_cancellable(&inputs, std::time::Duration::ZERO, &cancel)?
                                            != SyncFenceAnyWait::Cancelled
                                        {
                                            return Err("first native fence readiness did not honor cancellation".into());
                                        }
                                        if NativeSyncFence::wait_all_cancellable(&inputs, std::time::Duration::ZERO, &cancel)?
                                            != SyncFenceGroupWait::Cancelled || cancel.try_take()? != Some(one)
                                        {
                                            return Err("native sync group did not preserve cancellation priority".into());
                                        }
                                        if NativeSyncFence::wait_all_cancellable(&inputs, std::time::Duration::from_millis(100), &cancel)?
                                            != SyncFenceGroupWait::AllSignaled
                                        {
                                            return Err("native sync group did not observe both original fences".into());
                                        }
                                        if NativeSyncFence::wait_any_cancellable(&inputs, std::time::Duration::ZERO, &cancel)?
                                            != (SyncFenceAnyWait::Observed { index: 0, status: SyncFenceStatus::Signaled })
                                            || NativeSyncFence::wait_any_cancellable(&[], std::time::Duration::ZERO, &cancel)
                                                .err().map(|error| error.kind()) != Some(std::io::ErrorKind::InvalidInput)
                                        {
                                            return Err("first native fence readiness did not honor the bounded group".into());
                                        }
                                        log::info!("LutinRS verified waiting for one original EGL fence with cancellation priority");
                                        let external = early.try_clone()?.into_fd();
                                        let number = external.as_raw_fd();
                                        let (adopted, status) = NativeSyncFence::adopt(external)?;
                                        if adopted.as_fd().as_raw_fd() != number || status != SyncFenceStatus::Signaled {
                                            return Err("valid sync file adoption replaced the supplied descriptor or lost status".into());
                                        }
                                        let ordinary: OwnedFd = std::fs::File::open("/dev/null")?.into();
                                        if NativeSyncFence::status_of(ordinary.as_fd()).is_ok() {
                                            return Err("borrowed fence query accepted an ordinary device file".into());
                                        }
                                        let number = ordinary.as_raw_fd();
                                        let rejected = match NativeSyncFence::adopt(ordinary) {
                                            Ok(_) => return Err("sync-file adoption accepted an ordinary device file".into()),
                                            Err(error) => error,
                                        };
                                        let (original, _) = rejected.into_parts();
                                        use std::os::unix::fs::FileTypeExt;
                                        if original.as_raw_fd() != number
                                            || !std::fs::File::from(original).metadata()?.file_type().is_char_device()
                                        {
                                            return Err("sync-file rejection lost the original app descriptor".into());
                                        }
                                        log::info!("LutinRS verified sync-file adoption preserves the same app descriptor on success and rejection");
                                        for dependency in [&early, &fence, &combined] {
                                            let header = dependency.kernel_summary()?;
                                            if header.status != SyncFenceStatus::Signaled || header.fence_count == 0 {
                                                return Err("native sync-file header did not report terminal status and fence count".into());
                                            }
                                        }
                                        log::info!("LutinRS verified header-only sync-file status on original and merged EGL fences");
                                        log::info!("LutinRS verified native grouped GPU fences survive cancellation without merging");
                                        log::info!("LutinRS verified native sync-fence polling and terminal status");
                                        return Ok(combined);
                                    }
                                }
                            }
                            Err("native GPU fence did not signal".into())
                        })();
                        result.map_err(|e| e.to_string())
                    })
                    .join()
                    .map_err(|_| "native fence worker panicked")??;
                    log::info!("LutinRS verified own GPU completion fence fd and sync status");
                    log::info!("LutinRS verified merged native GPU sync files and original ownership");
                    Some(completed)
                }
                Err(EglImageError::DeviceUnsupported { .. }) => {
                    texture.finish_gpu()?;
                    log::info!("LutinRS native GPU fence extension unavailable");
                    None
                }
                Err(error) => return Err(error.into()),
            };
            drop(texture);
            if let Some(fence) = completed_fence.as_ref() {
                let replacement_pixel = [0x19_u8, 0x63, 0xc5, 0xff];
                // SAFETY: this is the exact buffer used by the texture
                // above. The merged fence covers its prior GPU reads,
                // the texture has been retired and no other owner exists.
                let mut rewrite = unsafe { buffer.try_lock_write_after(fence) }?
                    .ok_or("completed same-buffer GPU fence was unexpectedly pending")?;
                rewrite.write_packed(&replacement_pixel.repeat(8 * 8))?;
                rewrite.unlock_sync()?;
                // SAFETY: synchronous CPU unlock, no other producer.
                let mut rewritten = unsafe { current.import_hardware_texture(&mut buffer) }?;
                if sample_rgba(rewritten.texture_name(), 3, 3)? != replacement_pixel {
                    return Err("fence-gated CPU overwrite not visible to reimported EGL texture".into());
                }
                let scoped_fence = rewritten.completion_sync_fence()?;
                if scoped_fence.wait_for_signal(std::time::Duration::from_millis(500))?
                    != lutin_android_bridge::native::SyncFenceStatus::Signaled
                {
                    return Err("same-buffer GPU read fence did not signal".into());
                }
                drop(rewritten);
                log::info!("LutinRS verified hardware-buffer write after successful native fence status");

                use lutin_android_bridge::native::{HardwareBufferError, PixelRect};
                let invalid = PixelRect::new(7, 7, 9, 9).ok_or("invalid-region test geometry")?;
                if !matches!(
                    unsafe { buffer.try_lock_write_region_after(invalid, &scoped_fence) },
                    Err(HardwareBufferError::InvalidRegion)
                ) {
                    return Err("out-of-range fence-gated region was admitted".into());
                }
                let rect = PixelRect::new(2, 2, 5, 5).ok_or("valid test region geometry")?;
                let region_pixel = [0xe1_u8, 0x2a, 0x6e, 0xff];
                // SAFETY: the same allocation's GPU read fence has signaled,
                // its texture is retired, and no other producer accesses it.
                let mut patch = unsafe { buffer.try_lock_write_region_after(rect, &scoped_fence) }?
                    .ok_or("completed GPU fence was pending for a region write")?;
                for y in 0..3 {
                    let row = patch.row_mut(y).ok_or("missing region row")?;
                    if row.len() != 12 {
                        return Err("wrong region row size".into());
                    }
                    for (byte, value) in row.iter_mut().zip(region_pixel.into_iter().cycle()) {
                        byte.write(value);
                    }
                }
                patch.unlock_sync()?;
                // SAFETY: synchronous CPU unlock and no competing producer.
                let patched = unsafe { current.import_hardware_texture(&mut buffer) }?;
                if sample_rgba(patched.texture_name(), 3, 3)? != region_pixel
                    || sample_rgba(patched.texture_name(), 1, 1)? != replacement_pixel
                {
                    return Err("fence-gated region write affected the wrong pixels".into());
                }
                drop(patched);
                log::info!("LutinRS verified fence-gated hardware-buffer region and preserved outside pixels");

                let write_usage = HardwareBufferUsage::CpuReadWriteGpuRenderTarget;
                match HardwareBuffer::allocation_support(8, 8, PixelFormat::Rgba8888, write_usage)? {
                    lutin_android_bridge::native::HardwareAllocationSupport::Unsupported => {
                        log::info!("LutinRS CPU-read EGL render-target combination unavailable");
                    }
                    _ => {
                        let mut target = HardwareBuffer::allocate(8, 8, PixelFormat::Rgba8888, write_usage)?;
                        // SAFETY: fresh private allocation, only this context renders to it.
                        let mut target_texture = unsafe { current.import_hardware_texture(&mut target) }?;
                        let mut fbo = 0;
                        let status = unsafe {
                            glGenFramebuffers(1, &mut fbo);
                            glBindFramebuffer(0x8d40, fbo);
                            glFramebufferTexture2D(0x8d40, 0x8ce0, 0x0de1, target_texture.texture_name(), 0);
                            let status = glCheckFramebufferStatus(0x8d40);
                            if status == 0x8cd5 {
                                glEnable(0x0c11);
                                glScissor(2, 2, 4, 4);
                                glClearColor(0.0, 0.0, 1.0, 1.0);
                                glClear(0x4000);
                                glDisable(0x0c11);
                            }
                            glBindFramebuffer(0x8d40, 0);
                            glDeleteFramebuffers(1, &fbo);
                            status
                        };
                        if status != 0x8cd5 || unsafe { glGetError() } != 0 {
                            return Err("app CPU-readable EGL regional render target failed".into());
                        }
                        let written = target_texture.completion_sync_fence()?;
                        if written.wait_for_signal(std::time::Duration::from_millis(500))?
                            != lutin_android_bridge::native::SyncFenceStatus::Signaled
                        {
                            return Err("app ROI GPU producer fence did not signal".into());
                        }
                        drop(target_texture);
                        let produced = PixelRect::new(2, 2, 6, 6).ok_or("GPU region geometry")?;
                        // SAFETY: the same allocation's real fence covers the clear;
                        // CPU reads are limited to those rendered bytes, not outside.
                        let read = unsafe { target.try_lock_read_region_after(produced, &written) }?
                            .ok_or("same-buffer ROI producer fence was still pending")?;
                        for y in 0..4 {
                            let row = read.row(y).ok_or("GPU-written ROI row unavailable")?;
                            let (pixels, tail) = row.as_chunks::<4>();
                            if pixels.len() != 4 || !tail.is_empty()
                                || pixels.iter().any(|pixel| *pixel != [0, 0, 255, 255])
                            {
                                return Err("GPU-written ROI did not reach the exact CPU region".into());
                            }
                        }
                        if read.row(4).is_some() {
                            return Err("scoped CPU read exposed data outside GPU-written region".into());
                        }
                        read.unlock_sync()?;
                        log::info!("LutinRS verified same-buffer GPU-produced region read after its native fence");
                    }
                }


            }
            let mut unused = HardwareBuffer::allocate(
                8,
                8,
                PixelFormat::Rgba8888,
                HardwareBufferUsage::GpuRenderTarget,
            )?;
            // SAFETY: private buffer; none of these three texture imports
            // is used by any GPU commands beyond binding and deletion.
            let abandoned = unsafe { current.import_hardware_texture(&mut unused) }?;
            let abandoned_name = abandoned.texture_name();
            std::mem::forget(abandoned);
            if !matches!(
                unsafe { current.import_hardware_texture(&mut unused) },
                Err(EglImageError::OutstandingTexture)
            ) || unsafe { glIsTexture(abandoned_name) } != 1
                || !current.reclaim_unclaimed_texture()?
                || current.reclaim_unclaimed_texture()?
                || unsafe { glIsTexture(abandoned_name) } != 0
            {
                return Err("app EGL context did not retain and reclaim its texture".into());
            }
            let abandoned = unsafe { current.import_hardware_texture(&mut unused) }?;
            let abandoned_name = abandoned.texture_name();
            std::mem::forget(abandoned);
            current.unbind()?;
            let current = context.bind(&mut surface)?;
            if unsafe { glIsTexture(abandoned_name) } != 0 || unsafe { glGetError() } != 0 {
                return Err("app EGL unbind did not retire its outstanding texture".into());
            }
            current.unbind()?;
            log::info!("LutinRS verified EGL context reclaims forgotten app texture");
            Ok((true, completed_fence))
        })();
        result.map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "GPU import fixture worker panicked")??;
    if supported {
        log::info!("LutinRS verified own hardware buffer EGLImage import");
    } else {
        log::info!("LutinRS native EGLImage extensions unavailable");
    }
    Ok(completed_fence)
}

fn verify_native_frame_ticket(
    api_level: i32,
    vm: lutin_android_bridge::raw::Vm<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    std::thread::spawn(move || -> Result<(), String> {
        use lutin_android_bridge::native::{
            FrameError, NativeDelayedFrameTicket, NativeFrameTicket, NativeLooper,
        };
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let mut looper = NativeLooper::prepare()?;
            // Abandon one request: the OS must deliver it before allowing
            // reuse, rather than accumulating unsent callback pointers.
            let mut ticket = NativeFrameTicket::request()?;
            if !matches!(NativeFrameTicket::request(), Err(FrameError::Busy)) {
                return Err("duplicate frame request admitted".into());
            }
            if ticket.try_take()?.is_some() {
                return Err("unexpected synchronous frame callback".into());
            }
            drop(ticket);
            let mut next = None;
            for _ in 0..20 {
                let _ = looper.poll_once(std::time::Duration::from_millis(100))?;
                match NativeFrameTicket::request() {
                    Ok(ticket) => {
                        next = Some(ticket);
                        break;
                    }
                    Err(FrameError::Busy) => {}
                    Err(error) => return Err(error.into()),
                }
            }
            let mut ticket = next.ok_or("cancelled frame did not drain")?;
            let mut timestamp = None;
            for _ in 0..20 {
                let _ = looper.poll_once(std::time::Duration::from_millis(100))?;
                if let Some(value) = ticket.try_take()? {
                    timestamp = Some(value);
                    break;
                }
            }
            if !timestamp.is_some_and(|x| x > 0) {
                return Err("missing native frame timestamp".into());
            }
            if !matches!(ticket.try_take(), Err(FrameError::Stale)) {
                return Err("duplicate frame delivery".into());
            }
            if api_level >= 29 {
                use std::time::{Duration, Instant};
                let discarded = NativeDelayedFrameTicket::request(30)?;
                drop(discarded);
                if !matches!(NativeDelayedFrameTicket::request(0), Err(FrameError::Busy)) {
                    return Err("abandoning a delayed notification freed its native slot early".into());
                }
                // The delayed cancellation must not claim the immediate lane.
                let mut immediate = NativeFrameTicket::request()?;
                let mut got_immediate = false;
                for _ in 0..20 {
                    looper.poll_once(Duration::from_millis(100))?;
                    if immediate.try_take()?.is_some() {
                        got_immediate = true;
                        break;
                    }
                }
                if !got_immediate {
                    return Err("pending delayed notification suppressed immediate delivery".into());
                }
                let mut delayed = None;
                for _ in 0..20 {
                    let started = Instant::now();
                    match NativeDelayedFrameTicket::request(125) {
                        Ok(ticket) => {
                            delayed = Some((started, ticket));
                            break;
                        }
                        Err(FrameError::Busy) => {
                            looper.poll_once(Duration::from_millis(100))?;
                        }
                        Err(other) => return Err(other.into()),
                    }
                }
                let (started, mut delayed) = delayed.ok_or("abandoned delayed notification did not drain")?;
                if !matches!(NativeDelayedFrameTicket::request(0), Err(FrameError::Busy))
                    || delayed.try_take()?.is_some()
                {
                    return Err("invalid delayed frame mailbox before dispatch".into());
                }
                let mut fired = false;
                for _ in 0..20 {
                    looper.poll_once(Duration::from_millis(100))?;
                    if let Some(timestamp) = delayed.try_take()? {
                        if timestamp == 0 || started.elapsed() < Duration::from_millis(125) {
                            return Err("delayed frame dispatched before its requested delay".into());
                        }
                        fired = true;
                        break;
                    }
                }
                if !fired || !matches!(delayed.try_take(), Err(FrameError::Stale)) {
                    return Err("delayed native frame was absent or duplicated".into());
                }
                log::info!("LutinRS verified delayed native frame and independent immediate lane");
            }
            if api_level >= 33 {
                let mut timeline = NativeFrameTicket::request_preferred_timeline()?;
                let mut value = None;
                for _ in 0..20 {
                    let _ = looper.poll_once(std::time::Duration::from_millis(100))?;
                    if let Some(timing) = timeline.try_take_timing()? {
                        value = Some(timing);
                        break;
                    }
                }
                let timing = value.ok_or("missing preferred native timeline")?;
                let preferred = timing
                    .preferred
                    .ok_or("missing preferred timeline fields")?;
                if timing.frame_time_ns == 0
                    || preferred.vsync_id < 0
                    || preferred.deadline_ns > preferred.expected_presentation_ns
                    || !matches!(timeline.try_take_timing(), Err(FrameError::Stale))
                {
                    return Err("invalid native preferred frame timeline".into());
                }
                log::info!("LutinRS verified native preferred frame deadline timeline");
            }
            Ok(())
        })();
        result.map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "frame worker panicked")??;
    if api_level >= 30 {
        verify_native_refresh_subscription(vm)?;
    }
    log::info!("LutinRS verified native Choreographer frame ticket");
    Ok(())
}

fn verify_native_refresh_subscription(
    vm: lutin_android_bridge::raw::Vm<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{FrameError, NativeLooper, NativeRefreshSubscription};
    std::thread::scope(|scope| {
        scope
            .spawn(move || -> Result<(), String> {
                vm.with_attached_env(|env| {
                    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                        let mut looper = NativeLooper::prepare()?;
                        // Android supplies the initial value; the fixture does not
                        // request any display mode change to generate this event.
                        for _ in 0..2 {
                            let mut refresh = NativeRefreshSubscription::subscribe(env)?;
                            if !matches!(
                                NativeRefreshSubscription::subscribe(env),
                                Err(FrameError::Busy)
                            ) {
                                return Err("duplicate native refresh subscription".into());
                            }
                            let mut period = None;
                            for _ in 0..20 {
                                let _ = looper.poll_once(std::time::Duration::from_millis(100))?;
                                if let Some(change) = refresh.try_take_change()? {
                                    period = Some(change);
                                    break;
                                }
                            }
                            let period = period
                                .ok_or("native refresh subscription did not deliver a period")?;
                            if period.as_nanos() == 0
                                || refresh.latest()? != Some(period)
                                || refresh.try_take_change()?.is_some()
                            {
                                return Err("native refresh subscription mailbox semantics".into());
                            }
                            drop(refresh);
                        }
                        log::info!(
            "LutinRS verified native Choreographer refresh cadence and resubscription"
        );

                        Ok(())
                    })();
                    result.map_err(|error| error.to_string())
                })
                .map_err(|error| error.to_string())?
            })
            .join()
            .map_err(|_| "refresh worker panicked")?
    })?;
    Ok(())
}

fn verify_aac_container(
    cache: &std::path::Path,
    format: &lutin_android_bridge::native::CodecFormat,
    packets: &[(Vec<u8>, u64)],
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        AacAudioConfig, AacMediaExtractor, AacMp4Muxer, MediaContainerError, MediaSyncSeek, NativeAudioCodec,
    };
    static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);
    let sequence = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path = cache.join(format!("lutinrs-aac-{}-{sequence}.mp4", std::process::id()));
    // This file is created exclusively in the fixture's own cache. Never
    // overwrite an existing file or read personal media.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(path);
    let mut muxer = AacMp4Muxer::new(file, format)?;
    for (bytes, time) in packets {
        muxer.write_sample(bytes, *time as i64, true)?;
    }
    let file = muxer.finish()?;
    let length = file.metadata()?.len();
    if length == 0 {
        return Err("empty app-owned MP4 fixture".into());
    }
    if !matches!(
        AacMp4Muxer::new(file.try_clone()?, format),
        Err(MediaContainerError::InvalidFile)
    ) {
        return Err("nonempty target was not rejected".into());
    }
    if !matches!(
        AacMediaExtractor::new(file.try_clone()?, length, 1),
        Err(MediaContainerError::InvalidFile)
    ) {
        return Err("out-of-bounds extractor region was not rejected".into());
    }
    let mut extractor = AacMediaExtractor::new(file.try_clone()?, 0, length)?;
    if extractor.track_count() != 1 {
        return Err("MP4 track count".into());
    }
    use std::time::Duration;
    if !matches!(extractor.rewind(), Err(MediaContainerError::NoTrackSelected))
        || !matches!(
            extractor.seek_sync(Duration::from_millis(1), MediaSyncSeek::Closest),
            Err(MediaContainerError::NoTrackSelected)
        )
    {
        return Err("native AAC extractor sought before selecting a track".into());
    }
    let extracted_format = extractor.select_aac_track(0)?;
    if extracted_format.int(c"sample-rate") != Some(48_000)
        || extracted_format.int(c"channel-count") != Some(1)
    {
        return Err("MP4 AAC track metadata".into());
    }
    if !matches!(extractor.read_sample(&mut []), Err(MediaContainerError::BufferTooSmall { required }) if required == packets[0].0.len())
    {
        return Err("extractor capacity handshake".into());
    }
    let mut buffer = vec![0u8; 65536];
    let mut last_time = None;
    let mut expected_samples = Vec::with_capacity(packets.len());
    for (expected, _) in packets {
        let sample = extractor
            .read_sample(&mut buffer)?
            .ok_or("missing extracted AAC sample")?;
        if &buffer[..sample.len] != expected.as_slice()
            || last_time.is_some_and(|last| last > sample.presentation_time_us)
        {
            return Err("MP4 sample bytes or order mismatch".into());
        }
        last_time = Some(sample.presentation_time_us);
        expected_samples.push(sample);
    }
    if extractor.read_sample(&mut buffer)?.is_some() {
        return Err("extra extracted sample".into());
    }
    drop(extractor);
    let mut extractor = AacMediaExtractor::new(file, 0, length)?;
    let extracted_format = extractor.select_aac_track(0)?;
    let csd = extracted_format
        .buffer(c"csd-0", 1024)?
        .ok_or("MP4 AAC configuration missing")?;
    let config = AacAudioConfig {
        sample_rate: 48_000,
        channels: 1,
        bitrate: 64_000,
    };
    {
        let mut encoder = NativeAudioCodec::aac_encoder(config)?;
        if !matches!(
            extractor.queue_sample(&mut encoder, std::time::Duration::ZERO),
            Err(MediaContainerError::DecoderRequired)
        ) {
            return Err("extractor did not reject an encoder".into());
        }
        encoder.close()?;
    }
    let mut decoder = NativeAudioCodec::aac_decoder(config, &csd)?;
    let decoded_samples = drain_aac_extractor(&mut extractor, &mut decoder)?;
    if decoded_samples != expected_samples {
        return Err("direct MP4 feed changed sample order or metadata".into());
    }
    if extractor.rewind()? != expected_samples.first().copied() {
        return Err("native AAC rewind did not report the actual first sample".into());
    }
    decoder.restart_drained_aac()?;
    let replay = drain_aac_extractor(&mut extractor, &mut decoder)?;
    if replay != expected_samples {
        return Err("native AAC rewind changed or consumed the first or later sample".into());
    }
    if extractor.rewind()? != expected_samples.first().copied()
        || extractor.peek_sample()? != expected_samples.first().copied()
        || extractor.skip_sample()? != expected_samples.first().copied()
        || extractor.peek_sample()? != expected_samples.get(1).copied()
    {
        return Err("AAC preview and skip did not preserve native sample order".into());
    }
    let &[left, right, ..] = expected_samples.as_slice() else {
        return Err("AAC seek fixture needs two distinct sync access units".into());
    };
    let interval = right.presentation_time_us - left.presentation_time_us;
    if interval < 3 || !left.is_sync || !right.is_sync {
        return Err("AAC fixture sample timestamps or flags cannot distinguish seek modes".into());
    }
    let between = Duration::from_micros((left.presentation_time_us + interval / 3) as u64);
    let previous = extractor.seek_sync(between, MediaSyncSeek::Previous)?;
    let next = extractor.seek_sync(between, MediaSyncSeek::Next)?;
    if previous != Some(left) || next != Some(right)
        || extractor.seek_sync(between, MediaSyncSeek::Closest)? != Some(left)
    {
        return Err(format!("native AAC seek modes selected unexpected units: prev={previous:?}, next={next:?}").into());
    }
    let target = Duration::from_micros(right.presentation_time_us as u64);
    if extractor.seek_sync(target, MediaSyncSeek::Closest)? != Some(right)
        || !matches!(
            extractor.seek_sync(Duration::MAX, MediaSyncSeek::Closest),
            Err(MediaContainerError::InvalidTimestamp)
        )
        || extractor.peek_sample()? != Some(right)
    {
        return Err("native AAC seek did not retain its positioned unit after overflow rejection".into());
    }
    decoder.restart_drained_aac()?;
    if drain_aac_extractor(&mut extractor, &mut decoder)? != expected_samples[1..] {
        return Err("AAC decoder replay after midstream seek did not match the expected suffix".into());
    }
    decoder.close()?;
    log::info!("LutinRS verified native AAC sync seek modes and exact suffix replay");
    log::info!("LutinRS verified native AAC rewind, preview and skip, and direct replay without reopening extractor or codec");
    log::info!("LutinRS verified direct AAC extractor-to-codec transfer");
    log::info!("LutinRS verified direct NDK own-file AAC MP4 container");
    verify_atomic_aac_container(cache, format, packets)?;
    avc_fixture::verify_atomic_paired_mux(cache, format, packets)?;
    Ok(())
}

fn verify_atomic_aac_container(
    cache: &std::path::Path,
    format: &lutin_android_bridge::native::CodecFormat,
    packets: &[(Vec<u8>, u64)],
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AacMediaExtractor, AtomicAacMp4Muxer};
    use std::{
        ffi::OsStr,
        fs,
        io::{Read, Write},
    };
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("lutinrs-atomic-aac-{}-{n}.mp4", std::process::id());
    let path = cache.join(&name);
    let mut seed = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)?;
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let _cleanup = Cleanup(path.clone());
    let sentinel = b"previous disposable export";
    seed.write_all(sentinel)?;
    drop(seed);
    let dir = fs::File::open(cache)?;
    let mut reader = fs::File::open(&path)?;
    let mut aborted = AtomicAacMp4Muxer::new(&dir, OsStr::new(&name), format)?;
    aborted.write_sample(&packets[0].0, packets[0].1 as i64, true)?;
    drop(aborted);
    if fs::read(&path)? != sentinel {
        return Err("uncommitted AAC mux modified its old destination".into());
    }

    let mut export = AtomicAacMp4Muxer::new(&dir, OsStr::new(&name), format)?;
    for (packet, pts) in packets {
        export.write_sample(packet, *pts as i64, true)?;
    }
    if fs::read(&path)? != sentinel {
        return Err("active AAC mux exposed partial output at the destination".into());
    }
    export.finish()?;
    let mut old_bytes = Vec::new();
    reader.read_to_end(&mut old_bytes)?;
    if old_bytes != sentinel {
        return Err("atomic AAC replacement changed previous reader".into());
    }
    let source = fs::File::open(&path)?;
    let size = source.metadata()?.len();
    let mut extractor = AacMediaExtractor::new(source, 0, size)?;
    extractor.select_aac_track(0)?;
    let mut scratch = vec![0; 65_536];
    for (expected, _) in packets {
        let sample = extractor
            .read_sample(&mut scratch)?
            .ok_or("atomic AAC sample missing")?;
        if &scratch[..sample.len] != expected.as_slice() {
            return Err("atomic AAC extracted different packet contents".into());
        }
    }
    if extractor.read_sample(&mut scratch)?.is_some() {
        return Err("unexpected extra atomic AAC sample".into());
    }
    log::info!("LutinRS verified atomic native AAC container publication and abort");
    Ok(())
}

fn drain_aac_extractor(
    extractor: &mut lutin_android_bridge::native::AacMediaExtractor,
    decoder: &mut lutin_android_bridge::native::NativeAudioCodec,
) -> Result<Vec<lutin_android_bridge::native::ExtractedSample>, Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AacDecodeInput, CodecOutput, InputResult};
    let wait = std::time::Duration::from_millis(20);
    let mut submitted = Vec::new();
    let mut submitted_eos = false;
    let mut output_eos = false;
    let mut decoded_bytes = 0usize;
    for _ in 0..150 {
        if !submitted_eos {
            match extractor.queue_sample(decoder, wait)? {
                AacDecodeInput::Queued(sample) if submitted.len() < 32 => submitted.push(sample),
                AacDecodeInput::Queued(_) => return Err("too many AAC fixture samples".into()),
                AacDecodeInput::WouldBlock => {}
                AacDecodeInput::EndOfStream => {
                    let eos_time = submitted
                        .last()
                        .ok_or("empty MP4 fixture")?
                        .presentation_time_us as u64
                        + 1;
                    submitted_eos =
                        decoder.queue(&[], eos_time, true, wait)? == InputResult::Queued;
                }
            }
        }
        if let CodecOutput::Packet(packet) = decoder.output(wait)? {
            if !packet.info().is_config() {
                decoded_bytes = decoded_bytes
                    .checked_add(packet.bytes().len())
                    .ok_or("direct MP4 decoded byte overflow")?;
            }
            output_eos = packet.info().is_eos();
            packet.release()?;
            if output_eos {
                break;
            }
        }
    }
    if !output_eos || !submitted_eos || !(2048..=65536).contains(&decoded_bytes) {
        return Err("direct MP4 to AAC decoder did not drain".into());
    }
    Ok(submitted)
}

fn verify_bundled_png(
    manager: &lutin_android_bridge::raw::android::AppAssets<'_, '_>,
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{ImageDecoder, ImageDecodeOptions, SampledImageDecode};
    use std::io::{Read, Seek, SeekFrom};
    for (asset_name, stored) in [
        ("lutinrs-rgba-stored.png", true),
        ("lutinrs-rgba-deflated.png", false),
    ] {
        let mut asset = manager.open(asset_name)?;
        if asset.try_region()?.is_some() != stored {
            return Err("PNG fixture APK storage mode mismatch".into());
        }
        let mut signature = [0; 8];
        asset.read_exact(&mut signature)?;
        if &signature != b"\x89PNG\r\n\x1a\n" {
            return Err("packaged PNG signature mismatch".into());
        }
        // The decoder must open from byte zero even though we just read a
        // prefix. It retains the native asset, not an allocated Rust copy.
        let mut decoder = ImageDecoder::new(&mut asset, ImageDecodeOptions::full(28))?;
        let mut output = [0x55; 32];
        let rows = decoder.decode_into(&mut output, 16)?;
        if rows.row(0) != Some(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255])
            || rows.row(1) != Some(&[128, 0, 0, 128, 7, 17, 29, 255, 0, 0, 0, 0])
            || rows.row(2).is_some()
            || output[28..] != [0x55; 4]
        {
            return Err("native packaged PNG produced an unexpected image".into());
        }
        drop(decoder);
        let mut decoder = ImageDecoder::new(&mut asset, ImageDecodeOptions::Sampled(SampledImageDecode {
            sample_size: 1,
            max_source_pixels: 6,
            max_output_bytes: 28,
        }))?;
        let mut sampled_output = [0x55; 32];
        decoder.decode_into(&mut sampled_output, 16)?;
        if sampled_output != output {
            return Err("APK sample-size-one did not preserve the full image".into());
        }
        drop(decoder);
        asset.seek(SeekFrom::Start(0))?;
        let mut roundtrip = [0; 8];
        asset.read_exact(&mut roundtrip)?;
        if roundtrip != signature {
            return Err("image decoder took ownership of its borrowed APK asset".into());
        }
    }
    log::info!("LutinRS verified native PNG decode from stored and deflated APK assets");
    Ok(())
}

fn verify_bundled_aac(
    sealed_supported: bool,
    manager: &lutin_android_bridge::raw::android::AppAssets<'_, '_>,
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AacAudioConfig, AacMediaExtractor, NativeAudioCodec};
    use std::io::{Seek, SeekFrom};
    if manager
        .open("lutinrs-silent-deflated.mp4")?
        .try_region()?
        .is_some()
    {
        return Err("compressed APK AAC unexpectedly offered a descriptor".into());
    }
    let mut region = {
        let asset = manager.open("lutinrs-silent-stored.mp4")?;
        asset
            .try_region()?
            .ok_or("undelimited stored APK AAC asset")?
    };
    let mut header = [0; 12];
    if region.read_at(0, &mut header)? != header.len() || &header[4..8] != b"ftyp" {
        return Err("stored APK AAC did not expose its bounded MP4 header".into());
    }
    region.seek(SeekFrom::End(0))?;
    let mut extractor = AacMediaExtractor::from_asset_region(region)?;
    if extractor.track_count() != 1 {
        return Err("APK AAC track count".into());
    }
    let track = extractor.select_aac_track(0)?;
    if track.int(c"sample-rate") != Some(48_000) || track.int(c"channel-count") != Some(1) {
        return Err("APK AAC track format".into());
    }
    let csd = track
        .buffer(c"csd-0", 1024)?
        .ok_or("APK AAC configuration missing")?;
    let decoder = NativeAudioCodec::aac_decoder(
        AacAudioConfig {
            sample_rate: 48_000,
            channels: 1,
            bitrate: 48_000,
        },
        &csd,
    )?;
    let mut decoder = decoder;
    let samples = drain_aac_extractor(&mut extractor, &mut decoder)?;
    decoder.close()?;
    if samples.len() != 5
        || samples
            .windows(2)
            .any(|pair| pair[0].presentation_time_us >= pair[1].presentation_time_us)
    {
        return Err("APK AAC samples did not retain order and count".into());
    }
    log::info!("LutinRS verified direct AAC decode from stored APK asset extent");
    if !sealed_supported {
        return Ok(());
    }
    let mut compressed = manager.open_with_mode("lutinrs-silent-deflated.mp4", lutin_android_bridge::raw::android::AssetMode::Random)?;
    let length = compressed.len()?;
    compressed.seek(SeekFrom::Start(3))?;
    if compressed.seal_range(c"lutinrs-bad-media", length, 1, 128 * 1024).is_ok()
        || compressed.stream_position()? != 3
    {
        return Err("APK sealing admitted an out-of-range extent or changed cursor".into());
    }
    let prefix = compressed.seal_range(c"lutinrs-media-header", 4, 4, 4)?;
    if prefix.map()?.bytes() != b"ftyp" || compressed.stream_position()? != 3 {
        return Err("direct APK seal did not preserve the requested subrange and cursor".into());
    }
    let sealed = compressed.seal_range(c"lutinrs-media", 0, length, 128 * 1024)?;
    if compressed.stream_position()? != 3 {
        return Err("direct APK sealing did not restore the asset cursor".into());
    }
    log::info!("LutinRS verified direct compressed APK stream into sealed memory");
    let length = sealed.len() as u64;
    if !matches!(
        AacMediaExtractor::from_sealed_memory(&sealed, length, 1),
        Err(lutin_android_bridge::native::MediaContainerError::InvalidFile)
    ) {
        return Err("out-of-range sealed source passed descriptor-open check".into());
    }
    let relayed = relay_sealed_aac_asset(sealed)?;
    let mut memory = AacMediaExtractor::from_sealed_memory(&relayed, 0, length)?;
    drop(relayed);
    if memory.track_count() != 1 {
        return Err("memory AAC track count".into());
    }
    let format = memory.select_aac_track(0)?;
    if format.int(c"sample-rate") != Some(48_000) || format.int(c"channel-count") != Some(1) {
        return Err("memory AAC track format".into());
    }
    let stored = manager.open("lutinrs-silent-stored.mp4")?
        .try_region()?.ok_or("stored AAC comparison descriptor")?;
    let mut file = AacMediaExtractor::from_asset_region(stored)?;
    file.select_aac_track(0)?;
    let mut by_file = [0u8; 4096];
    let mut by_memory = [0u8; 4096];
    for _ in 0..5 {
        let expected = file.read_sample(&mut by_file)?.ok_or("stored comparison sample")?;
        let actual = memory.read_sample(&mut by_memory)?.ok_or("memory comparison sample")?;
        if actual != expected || by_memory[..actual.len] != by_file[..expected.len] {
            return Err("native memory AAC sample differs from descriptor source".into());
        }
    }
    if file.read_sample(&mut by_file)?.is_some() || memory.read_sample(&mut by_memory)?.is_some() {
        return Err("native AAC source did not end on the exact same sample".into());
    }
    log::info!("LutinRS verified native media reads from an app-sealed anonymous extent");
    log::info!("LutinRS verified same APK sealed descriptor through private Binder into native AAC extraction");
    Ok(())
}

fn relay_sealed_aac_asset(
    source: lutin_android_bridge::native::SealedAppMemory,
) -> Result<lutin_android_bridge::native::SealedAppMemory, Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AppLocalBinder, SealedAppMemory};
    use core::num::NonZeroI32;
    use std::{fs::File, os::unix::fs::MetadataExt, sync::Arc};

    // The app-local endpoint returns the very descriptor it received.
    // It never maps media bytes or transfers them inline in a parcel.
    let caller = std::thread::current().id();
    let done = Arc::new(AtomicUsize::new(0));
    let called = done.clone();
    let reject = NonZeroI32::new(-23).ok_or("nonzero fixture rejection")?;
    let endpoint = AppLocalBinder::builder(|_, value| Ok(value))
        .with_sealed_reply_handler(128 * 1024, move |_, memory| {
            if std::thread::current().id() != caller {
                return Err(reject);
            }
            called.fetch_add(1, Ordering::Relaxed);
            Ok(memory)
        })?
        .build()?;
    let identity = |memory: &SealedAppMemory| {
        let file = File::from(memory.as_fd().try_clone_to_owned()?);
        let meta = file.metadata()?;
        Ok::<_, std::io::Error>((meta.dev(), meta.ino(), meta.len()))
    };
    let original = identity(&source)?;
    let reply = endpoint.exchange_sealed_memory(0, &source)?;
    if done.load(Ordering::Relaxed) != 1 {
        return Err("private Binder handler did not complete on its caller before return".into());
    }
    if identity(&reply)? != original || reply.len() != source.len() {
        return Err("same-process Binder relay substituted the sealed APK allocation".into());
    }
    drop(endpoint);
    drop(source);
    log::info!("LutinRS verified private Binder handler completes on the calling thread");
    Ok(reply)
}

fn verify_native_codec(
    cache: Option<std::path::PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    // NDK AAC encoding/decoding of a fixed, synthetic PCM fixture only.
    // No microphone, media device, playback, network or personal media.
    std::thread::spawn(move || -> Result<(), String> {
        use lutin_android_bridge::native::{
            AacAudioConfig, CodecOutput, InputResult, MediaCodecError, NativeAudioCodec,
        };
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let config = AacAudioConfig {
                sample_rate: 48_000,
                channels: 1,
                bitrate: 64_000,
            };
            let wait = std::time::Duration::from_millis(20);
            let mut encoder = NativeAudioCodec::aac_encoder(config)?;
            const PCM_BYTES: usize = 2048;
            let mut produced_bytes = 0;
            let overflow = encoder.queue_generated(PCM_BYTES, u64::MAX, false, wait, |_| {
                produced_bytes += 1;
                0
            });
            if !matches!(overflow, Err(MediaCodecError::InvalidTimestamp)) || produced_bytes != 0 {
                return Err("invalid AAC input timestamp invoked generator".into());
            }
            let mut submitted = 0u64;
            let mut sent_eos = false;
            let mut got_eos = false;
            let mut csd = None;
            let mut output_format = None;
            let mut packets = Vec::new();
            for _ in 0..150 {
                if submitted < 4 {
                    let before = produced_bytes;
                    let result = encoder.queue_generated(
                        PCM_BYTES,
                        submitted * 1024 * 1_000_000 / 48_000,
                        false,
                        wait,
                        |offset| {
                            produced_bytes += 1;
                            let sample: i16 = if (offset / 2) % 108 < 54 {
                                12_000
                            } else {
                                -12_000
                            };
                            sample.to_ne_bytes()[offset % 2]
                        },
                    )?;
                    if result == InputResult::Queued {
                        if produced_bytes - before != PCM_BYTES {
                            return Err("AAC native generator wrote the wrong length".into());
                        }
                        submitted += 1;
                    } else if produced_bytes != before {
                        return Err("AAC input would-block invoked generator".into());
                    }
                } else if !sent_eos
                    && encoder.queue(&[], 4 * 1024 * 1_000_000 / 48_000, true, wait)?
                        == InputResult::Queued
                {
                    sent_eos = true;
                }
                match encoder.output(wait)? {
                    CodecOutput::FormatChanged(format) => {
                        if let Some(bytes) = format.buffer(c"csd-0", 1024)? {
                            csd = Some(bytes);
                        }
                        output_format = Some(format);
                    }
                    CodecOutput::Packet(packet) => {
                        let info = packet.info();
                        if info.is_config() && !packet.bytes().is_empty() {
                            csd = Some(packet.bytes().to_vec());
                        } else if !packet.bytes().is_empty() {
                            if packet.bytes().len() > 65536 || packets.len() >= 32 {
                                return Err("unexpected AAC packet size".into());
                            }
                            packets.push((
                                packet.bytes().to_vec(),
                                info.presentation_time_us.max(0) as u64,
                            ));
                        }
                        got_eos = info.is_eos();
                        packet.release()?;
                        if got_eos {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            encoder.close()?;
            if !sent_eos || !got_eos || packets.is_empty() {
                return Err("AAC encoder did not drain".into());
            }
            if let Some(cache) = cache.as_deref() {
                verify_aac_container(
                    cache,
                    output_format.as_ref().ok_or("AAC output format missing")?,
                    &packets,
                )?;
            }
            let csd = csd.ok_or("AAC configuration missing")?;
            let mut decoder = NativeAudioCodec::aac_decoder(config, &csd)?;
            if !matches!(decoder.restart_drained_aac(), Err(MediaCodecError::FlushNotReady)) {
                return Err("AAC decoder accepted restart before its first drain".into());
            }
            let mut index = 0;
            let mut submitted_eos = false;
            let mut decoded_eos = false;
            let mut decoded_bytes = 0usize;
            let (mut pcm, mut reader) = lutin_android_bridge::audio::pcm_ring::<i16>(64, 1)?;
            let (mut retired_destination, retired_reader) = lutin_android_bridge::audio::pcm_ring::<i16>(64, 1)?;
            drop(retired_reader);
            let mut saw_retired_destination = false;
            let mut output = [0_i16; 64];
            let mut saw_backpressure = false;
            let mut saw_nonzero_pcm = false;
            for _ in 0..150 {
                if let Some((bytes, timestamp)) = packets.get(index) {
                    if decoder.queue(bytes, *timestamp, false, wait)? == InputResult::Queued {
                        index += 1;
                    }
                } else if !submitted_eos
                    && decoder.queue(&[], 200_000, true, wait)? == InputResult::Queued
                {
                    submitted_eos = true;
                }
                if let CodecOutput::Packet(packet) = decoder.output(wait)? {
                    if !packet.info().is_config() {
                        let bytes = packet.bytes();
                        if !bytes.is_empty() {
                            if !bytes.len().is_multiple_of(2) || bytes.len() > 65_536 {
                                return Err("unexpected decoded PCM frame length".into());
                            }
                            if !matches!(
                                packet.feed_pcm16(&mut pcm, 44_100, 0),
                                Err(MediaCodecError::PcmFormatMismatch)
                            ) {
                                return Err(
                                    "codec accepted the incorrect output sample rate".into()
                                );
                            }
                            let mut offset = 0;
                            while offset < bytes.len() / 2 {
                                if offset > 0 && !saw_retired_destination {
                                    if packet.feed_pcm16(&mut retired_destination, 48_000, offset)
                                        != Err(MediaCodecError::PcmDestinationClosed)
                                    {
                                        return Err("native decoder did not distinguish a retired PCM destination".into());
                                    }
                                    saw_retired_destination = true;
                                }
                                let pushed = packet.feed_pcm16(&mut pcm, 48_000, offset)?;
                                if pushed == 0 || pushed > output.len() {
                                    return Err(
                                        "native PCM feed stalled or exceeded ring capacity".into(),
                                    );
                                }
                                if offset + pushed < bytes.len() / 2 {
                                    if packet.feed_pcm16(&mut pcm, 48_000, offset + pushed)? != 0 {
                                        return Err(
                                            "full PCM ring accepted additional frames".into()
                                        );
                                    }
                                    saw_backpressure = true;
                                }
                                if reader.render(&mut output[..pushed])? != pushed {
                                    return Err("native PCM feed lost frames".into());
                                }
                                for (sample, pair) in output[..pushed].iter().zip(
                                    bytes[2 * offset..2 * (offset + pushed)].as_chunks::<2>().0,
                                ) {
                                    saw_nonzero_pcm |= *sample != 0;
                                    if *sample != i16::from_ne_bytes(*pair) {
                                        return Err(
                                            "native PCM feed did not preserve codec bytes".into()
                                        );
                                    }
                                }
                                offset += pushed;
                            }
                        }
                        decoded_bytes = decoded_bytes
                            .checked_add(packet.bytes().len())
                            .ok_or("decoded count overflow")?;
                    }
                    decoded_eos = packet.info().is_eos();
                    packet.release()?;
                    if decoded_eos {
                        break;
                    }
                }
            }
            if !decoded_eos
                || !submitted_eos
                || !saw_backpressure
                || !saw_nonzero_pcm
                || !saw_retired_destination
                || !(PCM_BYTES..=65536).contains(&decoded_bytes)
            {
                return Err("AAC decoder did not drain synthetic PCM".into());
            }
            decoder.restart_drained_aac()?;
            if !matches!(decoder.restart_drained_aac(), Err(MediaCodecError::FlushNotReady)) {
                return Err("AAC decoder accepted a second restart without a new drain".into());
            }
            const REPLAY_BASE_US: u64 = 1_000_000;
            let mut replay_index = 0;
            let mut replay_input_eos = false;
            let mut replay_output_eos = false;
            let mut replay_bytes = 0usize;
            let mut replay_has_signal = false;
            for _ in 0..150 {
                if let Some((bytes, time_us)) = packets.get(replay_index) {
                    if decoder.queue(bytes, REPLAY_BASE_US + *time_us, false, wait)?
                        == InputResult::Queued
                    {
                        replay_index += 1;
                    }
                } else if !replay_input_eos
                    && decoder.queue(&[], REPLAY_BASE_US + 200_000, true, wait)?
                        == InputResult::Queued
                {
                    replay_input_eos = true;
                }
                if let CodecOutput::Packet(packet) = decoder.output(wait)? {
                    let info = packet.info();
                    let bytes = packet.bytes();
                    if !info.is_config() && !bytes.is_empty() {
                        if info.presentation_time_us < REPLAY_BASE_US as i64 {
                            return Err("AAC restart leaked first-segment output".into());
                        }
                        replay_bytes = replay_bytes
                            .checked_add(bytes.len())
                            .ok_or("AAC replay byte count overflow")?;
                        replay_has_signal |= bytes.iter().any(|&byte| byte != 0);
                        let n = packet.feed_pcm16(&mut pcm, 48_000, 0)?;
                        if n == 0 || reader.render(&mut output[..n])? != n {
                            return Err("AAC restart lost its PCM format or ring delivery".into());
                        }
                    }
                    replay_output_eos = info.is_eos();
                    packet.release()?;
                    if replay_output_eos {
                        break;
                    }
                }
            }
            decoder.close()?;
            if !replay_input_eos || !replay_output_eos || !replay_has_signal
                || replay_bytes != decoded_bytes
            {
                return Err("AAC restart did not independently drain its second segment".into());
            }
            Ok(())
        })();
        result.map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "AAC fixture worker panicked")??;
    log::info!("LutinRS verified direct NDK synthetic AAC roundtrip");
    log::info!("LutinRS verified direct native AAC PCM ring feed and backpressure");
    log::info!("LutinRS verified AAC packet resumes exact PCM cursor after a retired destination refusal");
    log::info!("LutinRS verified drained native AAC decoder replays same-format input without stale PCM");
    Ok(())
}

fn verify_native_egl() -> Result<(), Box<dyn std::error::Error>> {
    // Own off-screen buffer: no display capture and no other app surface.
    std::thread::spawn(|| -> Result<(), String> {
        use lutin_android_bridge::native::{
            EglDisplay, EglError, EglFrameTimeReport, EglRedrawPlan, EglSurfaceKind, EglSwapDamage, PixelRect,
        };
        use std::time::Duration;
        #[link(name = "GLESv2")]
        unsafe extern "C" {
            fn glClearColor(r: f32, g: f32, b: f32, a: f32);
            fn glClear(mask: u32);
            fn glEnable(cap: u32);
            fn glDisable(cap: u32);
            fn glScissor(x: i32, y: i32, width: i32, height: i32);
            fn glReadPixels(
                x: i32,
                y: i32,
                w: i32,
                h: i32,
                format: u32,
                kind: u32,
                data: *mut core::ffi::c_void,
            );
            fn glGetError() -> u32;
        }
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let display = EglDisplay::initialize_default()?;
            let config = display.rgba8_config(EglSurfaceKind::Pbuffer)?;
            let mut surface = config.pbuffer(16, 8)?;
            if surface.size()? != (16, 8) || config.pbuffer(0, 8).is_ok() {
                return Err("EGL pbuffer dimensions".into());
            }
            let mut context = config.context()?;
            let mut other_context = config.context()?;
            let mut other_surface = config.pbuffer(2, 2)?;
            let mut current = context.bind(&mut surface)?;
            if !matches!(current.request_window_swap_interval(1), Err(EglError::WindowSurfaceRequired)) {
                return Err("EGL accepted a window swap interval on a pbuffer".into());
            }
            if other_context.bind(&mut other_surface).is_ok() {
                return Err("EGL replaced existing context".into());
            }
            let mut pixel = [0u8; 4];
            // SAFETY: current ES2 pbuffer; RGBA unsigned byte, precisely 4 bytes.
            unsafe {
                glClearColor(1.0, 0.0, 0.0, 1.0);
                glClear(0x4000);
                glReadPixels(5, 3, 1, 1, 0x1908, 0x1401, pixel.as_mut_ptr().cast());
                if glGetError() != 0 || pixel != [255, 0, 0, 255] {
                    return Err("EGL RGBA clear/readback mismatch".into());
                }
            }
            current.unbind()?;
            other_context.bind(&mut other_surface)?.unbind()?;
            context.bind(&mut surface)?.unbind()?;

            let (reader, mut window) = avc_fixture::offscreen_rgba()?;
            let config = display.rgba8_config(EglSurfaceKind::Window)?;
            let mut surface = config.window(&mut window)?;
            if surface.size()? != (16, 8) {
                return Err("EGL damage window dimensions".into());
            }
            let mut context = config.context()?;
            let mut current = context.bind(&mut surface)?;
            let bounds = current.window_swap_interval_bounds()?;
            let interval = 1_u32.clamp(bounds.minimum(), bounds.maximum());
            let out_of_range = bounds.maximum() + 1;
            if current.request_window_swap_interval(out_of_range)
                != Err(EglError::SwapIntervalOutOfRange { interval: out_of_range, bounds })
            {
                return Err("EGL did not reject an out-of-range interval before submission".into());
            }
            current.request_window_swap_interval(interval)?;
            log::info!("LutinRS verified bounds and an EGL interval request on its own draw window");
            let damage = PixelRect::new(2, 1, 6, 3).ok_or("fixture damage bounds")?;
            let invalid = PixelRect::new(2, 1, 17, 3).ok_or("fixture invalid damage bounds")?;
            if current.plan_redraw(&[damage])? != EglRedrawPlan::Full {
                return Err("EGL first redraw did not require full content".into());
            }
            if !matches!(current.swap_with_damage(&[invalid]), Err(EglError::InvalidDamage)) {
                return Err("EGL accepted damage outside the private surface".into());
            }
            let wait_for_buffer = || -> Result<(), Box<dyn std::error::Error>> {
                let deadline = std::time::Instant::now() + Duration::from_secs(1);
                loop {
                    if let Some(image) = reader.try_acquire()? {
                        drop(image);
                        return Ok(());
                    }
                    if std::time::Instant::now() >= deadline {
                        return Err("EGL damage fixture did not deliver a private buffer".into());
                    }
                    std::thread::sleep(Duration::from_millis(3));
                }
            };
            // Draw each back buffer in full. Only the second frame's small
            // blue patch differs from the preceding surface image.
            unsafe {
                glDisable(0x0C11);
                glClearColor(1.0, 0.0, 0.0, 1.0);
                glClear(0x4000);
            }
            if current.swap_with_damage(&[damage])? != EglSwapDamage::Full {
                return Err("EGL first damaged swap did not establish a full baseline".into());
            }
            wait_for_buffer()?;
            match current.compositor_timing() {
                Ok(Some(estimate)) if estimate.composition_interval.is_some() => {
                    log::info!("LutinRS obtained an optional compositor interval for its app window");
                }
                Ok(_) | Err(EglError::Native { code: 0x300d, .. }) => {
                    log::info!("LutinRS offscreen app window supplied no compositor interval");
                }
                Err(error) => return Err(error.into()),
            }
            let timestamps_enabled = current.enable_frame_timestamps()?;
            let mut recorded_frame = None;
            let mut used_driver_redraw_hint = false;
            let mut observed_age_query = false;
            let mut swap_result = EglSwapDamage::Full;
            for frame in 0..4 {
                let observed_age = current.back_buffer_age()?;
                observed_age_query |= observed_age.is_some();
                let redraw = current.begin_partial_redraw(&[damage])?;
                if frame == 0 {
                    match (observed_age, redraw.plan) {
                        (Some(1), EglRedrawPlan::Partial(region))
                            if region.rectangles().eq([damage]) => {}
                        (age, EglRedrawPlan::Full) if age != Some(1) => {}
                        _ => return Err("EGL buffer age selected an inconsistent initial repair plan".into()),
                    }
                }
                if let EglRedrawPlan::Partial(region) = redraw.plan {
                    if !region.rectangles().eq([damage]) {
                        return Err("EGL repair plan did not preserve the app's single patch".into());
                    }
                }
                if redraw.driver_hint_applied {
                    used_driver_redraw_hint = true;
                    if !matches!(current.begin_partial_redraw(&[damage]), Err(EglError::RedrawHintAlreadyDeclared)) {
                        return Err("EGL accepted a second pre-render hint in one frame".into());
                    }
                }
                let (rgb, expected) = if frame % 2 == 0 {
                    ([0.0, 0.0, 1.0], [0, 0, 255, 255])
                } else {
                    ([0.0, 1.0, 0.0], [0, 255, 0, 255])
                };
                let mut changed = [0u8; 4];
                let mut unchanged = [0u8; 4];
                unsafe {
                    if redraw.plan == EglRedrawPlan::Full {
                        glClearColor(1.0, 0.0, 0.0, 1.0);
                        glClear(0x4000);
                    }
                    glEnable(0x0C11);
                    glScissor(2, 5, 4, 2);
                    glClearColor(rgb[0], rgb[1], rgb[2], 1.0);
                    glClear(0x4000);
                    glDisable(0x0C11);
                    glReadPixels(3, 6, 1, 1, 0x1908, 0x1401, changed.as_mut_ptr().cast());
                    glReadPixels(3, 2, 1, 1, 0x1908, 0x1401, unchanged.as_mut_ptr().cast());
                    if glGetError() != 0 || changed != expected || unchanged != [255, 0, 0, 255] {
                        return Err("EGL repair did not preserve the unchanged app pixels".into());
                    }
                }
                if timestamps_enabled && frame == 3 {
                    let (submitted, ticket) = current.swap_with_timestamps(&[damage])?;
                    swap_result = submitted;
                    recorded_frame = Some(ticket);
                } else {
                    swap_result = current.swap_with_damage(&[damage])?;
                }
                wait_for_buffer()?;
            }
            if observed_age_query {
                log::info!("LutinRS verified native EGL buffer-age redraw plan before rendering");
            } else {
                log::info!("LutinRS verified full redraw when EGL buffer age is unavailable");
            }
            if used_driver_redraw_hint {
                log::info!("LutinRS verified native KHR pre-render damage hint and repair");
            } else {
                log::info!("LutinRS completed EGL redraw without a native pre-render damage hint");
            }
            if let Some(ticket) = recorded_frame {
                match current.frame_times(ticket)? {
                    EglFrameTimeReport::Stages(_) => log::info!("LutinRS queried native EGL event stages for its exact app frame"),
                    EglFrameTimeReport::HistoryExpired => log::info!("LutinRS handled expired native EGL frame history"),
                }
                current.disable_frame_timestamps()?;
                if !matches!(current.frame_times(ticket), Err(EglError::WrongTimestampSession)) {
                    return Err("EGL accepted a retired app frame ticket".into());
                }
            } else {
                log::info!("LutinRS observed native EGL frame timestamps unavailable for this app window");
            }
            current.unbind()?;
            match swap_result {
                EglSwapDamage::DamageHint => log::info!("LutinRS submitted native EGL window damage via a driver extension"),
                EglSwapDamage::Full => log::info!("LutinRS verified full-swap fallback for native EGL window damage"),
            }
            Ok(())
        })();
        result.map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "EGL worker panicked")??;
    log::info!("LutinRS verified native EGL own pbuffer rendering");
    Ok(())
}

fn verify_native_shared_memory() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{SharedMemory, SharedMemoryError};
    let mut memory = SharedMemory::create(c"lutinrs-smoke", 4096)?;
    // SAFETY: fresh app-owned region never exported or shared externally.
    let mut mapping = unsafe { memory.map_mut() }?;
    mapping.write_at(128, b"Rust shared memory")?;
    if unsafe { mapping.bytes(128, 18) }? != b"Rust shared memory" {
        return Err("shared memory byte mismatch".into());
    }
    mapping.close()?;
    memory.restrict_read_only()?;
    if !matches!(
        unsafe { memory.map_mut() },
        Err(SharedMemoryError::ReadOnly)
    ) {
        return Err("write protection not enforced".into());
    }
    // SAFETY: same app-owned region initialized above, no other writers.
    let mapping = unsafe { memory.map_read() }?;
    if unsafe { mapping.bytes(128, 18) }? != b"Rust shared memory" {
        return Err("shared mapping persistence mismatch".into());
    }
    mapping.close()?;
    verify_shared_snapshot()?;
    log::info!("LutinRS verified direct NDK SharedMemory mapping");
    Ok(())
}
fn verify_shared_snapshot() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{SharedMemoryError, SharedSnapshot, SharedSnapshotError};
    let snapshot = SharedSnapshot::try_generate(c"lutinrs-read-only-snapshot", 24, |writer| {
        writer.append(b"alpha:")?;
        if writer.append(&[0; 24]) != Err(SharedMemoryError::InvalidRange)
            || writer.remaining() != 18
        {
            return Err(SharedMemoryError::InvalidRange);
        }
        writer.append(b"beta")
    })?;
    if snapshot.len() != 10 || snapshot.is_empty() {
        return Err("snapshot did not preserve its initialized length".into());
    }
    let first = snapshot.read()?;
    let worker = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                snapshot
                    .read()
                    .is_ok_and(|view| view.bytes() == b"alpha:beta")
            })
            .join()
    });
    if first.bytes() != b"alpha:beta" || !worker.is_ok_and(|verified| verified) {
        return Err("snapshot byte mismatch across independent reader mappings".into());
    }
    let failed = SharedSnapshot::try_generate(c"lutinrs-abort-snapshot", 24, |writer| {
        writer.append(b"not published")?;
        Err(SharedMemoryError::InvalidRange)
    });
    if !matches!(
        failed,
        Err(SharedSnapshotError::Generate(
            SharedMemoryError::InvalidRange
        ))
    ) {
        return Err("generator failure did not abort snapshot publication".into());
    }
    log::info!("LutinRS verified sealed native shared snapshot on two reader threads");
    verify_snapshot_direct_read()?;
    Ok(())
}

fn verify_snapshot_direct_read() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::SharedSnapshot;
    use std::{io::{self, Write}, os::unix::net::UnixStream, time::Duration};
    struct ReadFn<F>(F);
    impl<F: FnMut(&mut [u8]) -> io::Result<usize>> io::Read for ReadFn<F> {
        fn read(&mut self, destination: &mut [u8]) -> io::Result<usize> { (self.0)(destination) }
    }
    let (mut sender, mut source) = UnixStream::pair()?;
    sender.write_all(b"mapped")?;
    sender.shutdown(std::net::Shutdown::Write)?;
    source.set_read_timeout(Some(Duration::from_millis(400)))?;
    let snapshot = SharedSnapshot::try_generate(c"lutinrs-snapshot-direct-read", 24, |writer| -> io::Result<()> {
        writer.append(b"tag:").map_err(io::Error::other)?;
        let mut unused = ReadFn(|_: &mut [u8]| panic!("non-reading path consumed the source"));
        if writer.append_read(&mut unused, 0)? != 0
            || writer.append_read(&mut unused, 21).err().map(|e| e.kind()) != Some(io::ErrorKind::InvalidInput)
        {
            return Err(io::Error::other("snapshot did not reject invalid source spans"));
        }
        let mut failing = ReadFn(|bytes: &mut [u8]| {
            bytes.fill(0xff);
            Err(io::Error::from(io::ErrorKind::Interrupted))
        });
        if writer.append_read(&mut failing, 12).err().map(|e| e.kind()) != Some(io::ErrorKind::Interrupted)
            || writer.remaining() != 20
        {
            return Err(io::Error::other("a failed read advanced the published snapshot prefix"));
        }
        let mut malformed = ReadFn(|bytes: &mut [u8]| {
            if bytes.iter().any(|&b| b != 0) {
                return Err(io::Error::other("retried read saw bytes from a failed attempt"));
            }
            bytes.fill(0xfb);
            Ok(bytes.len() + 1)
        });
        if writer.append_read(&mut malformed, 12).err().map(|e| e.kind()) != Some(io::ErrorKind::InvalidData)
            || writer.remaining() != 20
        {
            return Err(io::Error::other("snapshot trusted an invalid source byte count"));
        }
        // A closed writer guarantees an eventual EOF. Stream reads can
        // split the payload even though the fixture already queued it.
        let mut total = 0;
        while total < b"mapped".len() {
            let count = writer.append_read(&mut source, 12 - total)?;
            if count == 0 || count > b"mapped".len() - total {
                return Err(io::Error::other("incorrect mapped socket payload length"));
            }
            total += count;
        }
        if writer.append_read(&mut source, 4)? != 0 || writer.remaining() != 14 {
            return Err(io::Error::other("EOF advanced the initialized snapshot prefix"));
        }
        writer.append(b".").map_err(io::Error::other)
    })?;
    if snapshot.len() != 11 || snapshot.read()?.bytes() != b"tag:mapped." {
        return Err("direct shared snapshot read published the wrong bytes".into());
    }
    log::info!("LutinRS verified direct shared snapshot read excludes failed and excess bytes");
    use std::os::fd::AsFd;
    let (mut peer, native_source) = UnixStream::pair()?;
    native_source.set_nonblocking(true)?;
    let snapshot = SharedSnapshot::try_generate(c"lutinrs-snapshot-fd-read", 65_536, |writer| -> io::Result<()> {
        let mut short = ReadFn(|bytes: &mut [u8]| {
            if bytes.len() != 16 * 1024 || bytes.iter().any(|&byte| byte != 0) {
                return Err(io::Error::other("generic snapshot read did not bound initialization"));
            }
            bytes[0] = b'X';
            Ok(1)
        });
        if writer.append_read(&mut short, 65_536)? != 1
            || writer.append_fd_read(native_source.as_fd(), 8).err().map(|e| e.kind()) != Some(io::ErrorKind::WouldBlock)
            || writer.remaining() != 65_535
        {
            return Err(io::Error::other("unready FD altered the committed prefix"));
        }
        peer.write_all(b"-fd")?;
        peer.shutdown(std::net::Shutdown::Write)?;
        let mut total = 0;
        while total < 3 {
            let count = writer.append_fd_read(native_source.as_fd(), 8)?;
            if count == 0 || count > 3 - total {
                return Err(io::Error::other("unexpected native snapshot FD read length"));
            }
            total += count;
        }
        if writer.append_fd_read(native_source.as_fd(), 8)? != 0 {
            return Err(io::Error::other("FD snapshot did not reach clean EOF"));
        }
        Ok(())
    })?;
    if snapshot.read()?.bytes() != b"X-fd" {
        return Err("native snapshot FD path published bytes outside the actual read".into());
    }
    log::info!("LutinRS verified bounded generic snapshot initialization and direct descriptor bytes");
    Ok(())
}

fn verify_sealed_app_memory() -> Result<(), Box<dyn std::error::Error>> {
    use core::num::NonZeroI32;
    use lutin_android_bridge::native::{AppLocalBinder, SealedAppMemory};
    use std::{fs::File, os::unix::fs::FileExt};

    const BYTES: &[u8] = &[0x07, 0x80, 0xff];
    let immutable = SealedAppMemory::from_bytes(c"lutinrs-sealed-copy", BYTES, BYTES.len())
        .map_err(|error| format!("native non-executable memfd create/write/seal: {error}"))?;
    let first = immutable.map().map_err(|error| format!("native sealed read-only map: {error}"))?;
    if immutable.len() != BYTES.len() || first.bytes() != BYTES {
        return Err("initial native sealed mapping contents changed".into());
    }
    let source = SealedAppMemory::try_generate(c"lutinrs-sealed-direct", 32, |staging| {
        if staging != [0; 32] {
            return Err(std::io::Error::other("new memfd staging was not zero-initialized"));
        }
        staging[..BYTES.len()].copy_from_slice(BYTES);
        staging[31] = 0x87;
        Ok(BYTES.len())
    }).map_err(|error| format!("native non-executable staging memfd: {error}"))?;
    let view = source.map().map_err(|error| format!("native generated sealed read-only map: {error}"))?;
    if source.len() != BYTES.len() || view.bytes() != BYTES {
        return Err("native generated sealed mapping retained bytes outside its declared prefix".into());
    }
    let duplicate = File::from(source.as_fd().try_clone_to_owned()
        .map_err(|error| format!("native sealed descriptor clone: {error}"))?);
    if duplicate.write_at(&[0], 0).err().and_then(|e| e.raw_os_error()) != Some(1)
        || duplicate.set_len(1).err().and_then(|e| e.raw_os_error()) != Some(1)
        || duplicate.set_len(4).err().and_then(|e| e.raw_os_error()) != Some(1)
    {
        return Err("native immutable seals did not deny write, shrink and grow".into());
    }
    if SealedAppMemory::from_owned_descriptor(duplicate.into(), 2).is_ok() {
        return Err("sealed descriptor ignored the receiver size budget".into());
    }
    let reject = NonZeroI32::new(-13).ok_or("nonzero fixture status")?;
    let endpoint = AppLocalBinder::new_with_fd_handler(|_, value| Ok(value), move |_, fd| {
        let received = SealedAppMemory::from_owned_descriptor(fd, BYTES.len()).map_err(|_| reject)?;
        let view = received.map().map_err(|_| reject)?;
        if view.bytes() == BYTES { Ok(received.len() as i64) } else { Err(reject) }
    })?;
    let observed = endpoint.call_with_fd(1, source.as_fd())
        .map_err(|error| format!("native sealed private Binder descriptor: {error}"))?;
    if observed != BYTES.len() as i64 {
        return Err("sealed descriptor did not preserve bytes across the private Binder".into());
    }
    let windowed = SealedAppMemory::try_generate(c"lutinrs-sealed-window", 32768, |staging| {
        staging[16383..16387].copy_from_slice(b"edge");
        Ok::<_, std::io::Error>(16387)
    })?;
    if windowed.map_range(16383, 4)?.bytes() != b"edge"
        || windowed.map_range(16385, 2)?.bytes() != b"ge"
        || !windowed.map_range(16387, 0)?.bytes().is_empty()
        || windowed.map_range(16387, 1).is_ok()
    {
        return Err("bounded nonzero-offset native sealed mapping mismatch".into());
    }
    let mut advised = windowed.map_range(16383, 4)?;
    let sibling = windowed.map_range(16385, 2)?;
    if advised.bytes() != b"edge" || sibling.bytes() != b"ge" {
        return Err("invalid initial sealed advice fixture range".into());
    }
    advised.advise_pages_not_needed()?;
    windowed.map_range(16387, 0)?.advise_pages_not_needed()?;
    if advised.bytes() != b"edge" || sibling.bytes() != b"ge" {
        return Err("madvise modified sealed private mapping or sibling bytes".into());
    }
    log::info!("LutinRS verified sealed memfd private Binder handoff and native range mapping; MADV_DONTNEED preserved contents");
    advised.advise_pages_not_needed()?;
    windowed.map_range(windowed.len(), 0)?.prefault_readable()?;
    match advised.prefault_readable() {
        Ok(()) => {
            if advised.bytes() != b"edge" || sibling.bytes() != b"ge" {
                return Err("native sealed prefault changed view bounds or contents".into());
            }
            log::info!("LutinRS verified native read-prefault of an unaligned sealed window");
        }
        Err(error) if error.raw_os_error() == Some(22) => {
            log::info!("LutinRS read-prefault unavailable or rejected on this kernel");
        }
        Err(error) => return Err(error.into()),
    }
    Ok(())
}

fn verify_hardware_buffer_channel(expect_identity: bool) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        app_hardware_buffer_channel, HardwareBuffer, HardwareBufferError, HardwareBufferUsage,
        PixelFormat,
    };
    use std::time::Duration;
    let (mut tx, mut rx) = app_hardware_buffer_channel()?;
    if rx.wait_for_packet(Duration::ZERO)? {
        return Err("empty hardware channel was unexpectedly poll-ready".into());
    }
    if rx.try_receive()?.is_some() {
        return Err("empty private hardware-buffer channel was readable".into());
    }
    let mut source = HardwareBuffer::allocate(
        7, 3, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWriteGpuSampled,
    )?;
    let identity = source.allocation_id()?;
    if expect_identity && identity.is_none() {
        return Err("expected native hardware-buffer allocation identity".into());
    }
    let pixels = [0xa9; 7 * 4];
    // SAFETY: a newly allocated, app-owned buffer, no GPU use or other alias.
    let mut view = unsafe { source.lock_write()? };
    for row in 0..3 {
        view.write_row(row, &pixels)?;
    }
    view.unlock_sync()?;
    tx.send(&source)?;
    let layout = source.layout();
    drop(source);
    let worker = std::thread::spawn(move || -> Result<(), String> {
        if !rx.wait_for_packet(Duration::from_secs(1)).map_err(|error| error.to_string())? {
            return Err("queued hardware packet did not make the worker socket readable".into());
        }
        let mut received = rx
            .try_receive()
            .map_err(|error| error.to_string())?
            .ok_or("native hardware handle not received")?;
        if received.layout() != layout
            || received.allocation_id().map_err(|error| error.to_string())? != identity
        {
            return Err("native hardware handle did not identify the app allocation".into());
        }
        // SAFETY: sender owner dropped before thread start; no other
        // allocation handle, outstanding GPU work, or CPU lock exists.
        let read = unsafe { received.lock_read() }.map_err(|error| error.to_string())?;
        if read.row(0) != Some(pixels.as_slice()) || read.row(2) != Some(pixels.as_slice()) {
            return Err("native hardware data changed on handle exchange".into());
        }
        read.unlock_sync().map_err(|error| error.to_string())
    });
    worker.join().map_err(|_| "hardware-buffer receiver worker panicked")??;
    log::info!("LutinRS verified bounded native poll readiness for a private hardware buffer");
    let second = HardwareBuffer::allocate(
        1, 1, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWriteGpuSampled,
    )?;
    if !matches!(tx.send(&second), Err(HardwareBufferError::Native { code: -32, .. })) {
        return Err("closed local hardware-buffer receiver was not rejected".into());
    }
    log::info!("LutinRS verified app-private NDK hardware-buffer handle transfer after source release on a Rust worker");
    Ok(())
}

fn verify_hardware_buffer() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{HardwareBuffer, HardwareBufferUsage, PixelFormat};
    let buffer = HardwareBuffer::allocate(
        16,
        8,
        PixelFormat::Rgba8888,
        HardwareBufferUsage::GpuSampled,
    )?;
    // SAFETY: this private test allocation has not been imported by a GPU
    // or other producer. Verify independent acquired ownership first.
    let mut retained = unsafe { buffer.retain() };
    drop(buffer);
    // SAFETY: no prior hardware access or concurrent owner.
    let mut write = unsafe { retained.lock_write() }?;
    let layout = write.layout();
    if layout.width() != 16 || layout.height() != 8 {
        return Err("hardware buffer geometry mismatch".into());
    }
    let row = vec![0x5au8; layout.row_bytes()];
    for y in 0..layout.height() {
        write.write_row(y, &row)?;
    }
    write.unlock_sync()?;
    // SAFETY: no accesses outside this function and rows were initialized.
    if !matches!(unsafe { retained.lock_read() },
        Err(lutin_android_bridge::native::HardwareBufferError::ReadUsageNotDeclared)) {
        return Err("CPU read accepted on a write-only hardware buffer".into());
    }
    // SAFETY: sole CPU owner, no producer or GPU alias.
    let forgotten = unsafe { retained.lock_write() }?;
    core::mem::forget(forgotten);
    // SAFETY: there is still no alias and this path must reject the stale
    // native lock before calling Android.
    if !matches!(unsafe { retained.lock_write() },
        Err(lutin_android_bridge::native::HardwareBufferError::LockOutstanding)) {
        return Err("forgotten packed-buffer lock allowed a nested native lock".into());
    }
    drop(retained);
    log::info!("LutinRS verified packed hardware-buffer forgotten-guard recovery");
    log::info!("LutinRS verified direct NDK hardware buffer");
    Ok(())
}

fn verify_owned_hardware_read(
    completed: Option<&lutin_android_bridge::native::NativeSyncFence>,
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        HardwareBuffer, HardwareBufferUsage, HardwareRead, PixelFormat,
    };
    use lutin_android_bridge::native::HardwareAllocationSupport;
    let support = HardwareBuffer::allocation_support(
        13, 5, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite,
    )?;
    match support {
        HardwareAllocationSupport::Supported => log::info!("LutinRS verified native exact hardware-buffer allocation support"),
        HardwareAllocationSupport::ApiUnavailable => log::info!("LutinRS native hardware-buffer allocation support API unavailable"),
        HardwareAllocationSupport::Unsupported => return Err("fixture CPU read/write allocation not supported".into()),
    }
    if HardwareBuffer::allocation_support(0, 5, PixelFormat::Rgba8888, HardwareBufferUsage::CpuReadWrite).is_ok() {
        return Err("native buffer support accepted a zero-width request".into());
    }
    let mut buffer = HardwareBuffer::allocate(
        13,
        5,
        PixelFormat::Rgba8888,
        HardwareBufferUsage::CpuReadWrite,
    )?;
    let expected: Vec<u8> = (0..13 * 5 * 4)
        .map(|index| (index * 17 + 23) as u8)
        .collect();
    // SAFETY: fresh app-owned buffer; no other access.
    let mut write = unsafe { buffer.lock_write() }?;
    write.write_packed(&expected)?;
    write.unlock_sync()?;
    let validate = |read: HardwareRead<'_>| -> Result<(), Box<dyn std::error::Error>> {
        for (i, row) in expected.as_chunks::<52>().0.iter().enumerate() {
            if read.row(i) != Some(row.as_slice()) {
                return Err("native read changed visible bytes or exposed row padding".into());
            }
        }
        if read.row(5).is_some() {
            return Err("native read accepted row outside image".into());
        }
        read.unlock_sync()?;
        Ok(())
    };
    // SAFETY: synchronous own write initialized every visible byte; the
    // fixture never shares this allocation with a producer or GPU.
    validate(unsafe { buffer.lock_read() }?)?;
    log::info!("LutinRS verified native read lock returns only initialized hardware-buffer rows");
    // SAFETY: same sole initialized allocation. Do not infer unknown mapper geometry.
    match unsafe { buffer.lock_read_verified_layout() } {
        Ok(Some(read)) => {
            validate(read)?;
            log::info!("LutinRS verified independent native hardware-buffer byte layout");
        }
        Ok(None)
        | Err(lutin_android_bridge::native::HardwareBufferError::Native {
            operation: "AHardwareBuffer_lockAndGetInfo",
            code: -38, // NDK INVALID_OPERATION for a mapper without layout reporting.
        }) => log::info!("LutinRS native hardware-buffer byte layout unavailable"),
        Err(error) => return Err(error.into()),
    }
    if let Some(fence) = completed {
        // SAFETY: no external writer ever touched this buffer; previous
        // work is already complete. The real signaled fence exercises only
        // readiness dispatch, not whether a particular GPU wrote this buffer.
        let read = unsafe { buffer.try_lock_read_after(fence) }?
            .ok_or("already completed fixture fence was unexpectedly pending")?;
        validate(read)?;
        log::info!("LutinRS verified hardware-buffer read after successful native fence status");


    }
    Ok(())
}

fn verify_native_window(app: &AndroidApp) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{NativeWindow, PixelFormat};
    let source = app.native_window().ok_or("no app native window")?;
    // SAFETY: NativeActivity supplies this app's producer window, and this
    // disposable demo has no other renderer. Keep its reference live.
    let mut window = unsafe { NativeWindow::retain_raw(source.ptr().cast()) };
    let (width, height, _) = window.dimensions()?;
    if width <= 0 || height <= 0 {
        return Err("invalid native window dimensions".into());
    }
    window.set_buffers_geometry(0, 0, Some(PixelFormat::Rgba8888))?;
    let mut locked = window.lock()?;
    let layout = locked.layout();
    if layout.format() != PixelFormat::Rgba8888 {
        return Err("unexpected test native window format".into());
    }
    // Only write synthetic opaque black into the app's own producer buffer.
    // No reads, screenshots, other windows, UI elements or user images.
    let mut row = vec![0u8; layout.row_bytes()];
    for pixel in row.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    for y in 0..layout.height() {
        locked.write_row(y, &row)?;
    }
    locked.post()?;
    log::info!("LutinRS verified direct NDK native window producer");
    Ok(())
}
fn verify_native_directory_watch(
    cache: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let cache = cache.to_path_buf();
    std::thread::spawn(move || -> Result<(), String> {
        use lutin_android_bridge::native::{
            AtomicFile, DirectoryChange, DirectoryChangeFlags, FdInterest, NativeDirectoryWatch,
            NativeLooper, PollEvent, StageSource, Staged,
        };
        use std::{
            ffi::OsStr,
            fs,
            io::{Read, Seek, SeekFrom, Write},
            path::PathBuf,
            time::Duration,
        };

        fn target_published(
            watch: &mut NativeDirectoryWatch,
            scratch: &mut [u8],
            target: &OsStr,
        ) -> Result<bool, Box<dyn std::error::Error>> {
            let mut published = false;
            for event in watch.read_batch(scratch)? {
                match event? {
                    DirectoryChange::Entry { name, flags, .. }
                        if name == target && flags.raw() & DirectoryChangeFlags::MOVED_TO != 0 =>
                    {
                        published = true;
                    }
                    DirectoryChange::Entry { .. } => {}
                    // A real consumer reopens/rescans on overflow rather
                    // than inferring that no publish happened.
                    DirectoryChange::RescanRequired | DirectoryChange::DirectoryChanged => {
                        return Err("fixture directory watch no longer authoritative".into());
                    }
                }
            }
            Ok(published)
        }

        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            const BEFORE: &str = "before";
            const AFTER: &str = "after";
            const LEASE_DIR: &str = "app-lease-test";
            const LEASE_ANCHOR: &str = "anchor";
            const MASKED: &str = "entry-mask";
            const MASKED_MOVED: &str = "entry-mask-moved";
            const MASKED_FILE: &str = "pending";
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = cache.join(format!("lutinrs-watch-{}-{sequence}", std::process::id()));
            fs::create_dir(&path)?;
            struct Cleanup(PathBuf);
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    let _ = fs::remove_file(self.0.join(BEFORE));
                    let _ = fs::remove_file(self.0.join(AFTER));
                    let lease_dir = self.0.join(LEASE_DIR);
                    let _ = fs::remove_file(lease_dir.join(LEASE_ANCHOR));
                    let _ = fs::remove_dir(lease_dir);
                    for name in [MASKED, MASKED_MOVED] {
                        let dir = self.0.join(name);
                        let _ = fs::remove_file(dir.join(MASKED_FILE));
                        let _ = fs::remove_dir(dir);
                    }
                    let _ = fs::remove_dir(&self.0);
                }
            }
            let _cleanup = Cleanup(path.clone());
            let root = fs::File::open(&path)?;
            let mut watch = NativeDirectoryWatch::new(&root)?;
            let mut looper = NativeLooper::prepare()?;
            let token = looper.register(watch.try_clone_poll_fd()?, FdInterest::Read)?;
            let mut scratch = [0; 4096];
            if watch.read_batch(&mut scratch)?.next().is_some() {
                return Err("new app directory watch not empty".into());
            }
            // Watch metadata and a subsequent child event in the same
            // kernel batch. A synthetic mode change is scoped to this app's
            // disposable cache directory.
            {
                use std::os::unix::fs::PermissionsExt;
                let mut metadata_watch = NativeDirectoryWatch::new(&root)?;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
                {
                    let mut probe = fs::File::create(path.join(BEFORE))?;
                    probe.write_all(b"directory-metadata-test")?;
                }
                let target = metadata_watch.read_target_batch(OsStr::new(BEFORE), &mut scratch)?;
                if !target.directory_changed || !target.flags.is_some_and(|flags|
                    flags.raw() & DirectoryChangeFlags::CLOSED_AFTER_WRITE != 0)
                {
                    return Err("unnamed directory metadata hid a later app file close".into());
                }
                fs::remove_file(path.join(BEFORE))?;
                // Drain fixture-only setup events from the existing watch
                // before the independent rename/cancellation assertions.
                for event in watch.read_batch(&mut scratch)? { event?; }
                log::info!("LutinRS verified unnamed directory attribute preserves subsequent file close");
            }
            let mut source = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path.join(BEFORE))?;
            source.write_all(b"synthetic file event")?;
            drop(source);
            fs::rename(path.join(BEFORE), path.join(AFTER))?;

            let mut closed = false;
            let (mut from, mut to) = (None, None);
            for _ in 0..10 {
                let event = looper.poll_once(Duration::from_millis(100))?;
                if !matches!(event.event, PollEvent::Ready { token: found, events }
                    if found == token && events.readable() && !events.error())
                {
                    continue;
                }
                for change in watch.read_batch(&mut scratch)? {
                    let DirectoryChange::Entry {
                        name,
                        flags,
                        move_cookie,
                    } = change?
                    else {
                        return Err("unexpected app directory watch invalidation".into());
                    };
                    if name == BEFORE && flags.raw() & DirectoryChangeFlags::CLOSED_AFTER_WRITE != 0
                    {
                        closed = true;
                    }
                    if name == BEFORE && flags.raw() & DirectoryChangeFlags::MOVED_FROM != 0 {
                        from = Some(move_cookie);
                    }
                    if name == AFTER && flags.raw() & DirectoryChangeFlags::MOVED_TO != 0 {
                        to = Some(move_cookie);
                    }
                }
                if closed && from.is_some_and(|cookie| cookie != 0 && Some(cookie) == to) {
                    let target = path.join(AFTER);
                    let mut old_reader = fs::File::open(&target)?;
                    use lutin_android_bridge::native::{refresh_published_app_file, AppFileVolume, PublishedAppFileUpdate};
                    if !matches!(
                        refresh_published_app_file(&root, OsStr::new(AFTER), &old_reader)?,
                        PublishedAppFileUpdate::Unchanged
                    ) || !matches!(
                        refresh_published_app_file(&root, OsStr::new("not-created"), &old_reader)?,
                        PublishedAppFileUpdate::Missing
                    ) {
                        return Err("app publication refresh confused unchanged and missing entries".into());
                    }
                    let root_volume = AppFileVolume::for_file(&root)?;
                    let live_volume = AppFileVolume::for_file(&old_reader)?;
                    if live_volume.fragment_bytes != root_volume.fragment_bytes
                        || live_volume.total_bytes != root_volume.total_bytes
                        || live_volume.total_bytes == 0
                    {
                        return Err("app directory and live inode volume geometry disagreed".into());
                    }
                    log::info!("LutinRS verified native app file and directory descriptor volume accounting");
                    {
                        let mut staging = AtomicFile::begin(&root, OsStr::new(AFTER))?;
                        staging.write_all(b"discard this stage")?;
                    }
                    if target_published(&mut watch, &mut scratch, OsStr::new(AFTER))?
                        || fs::read(&target)? != b"synthetic file event"
                        || fs::read_dir(&path)?.count() != 1
                    {
                        return Err("app file abort changed the destination or left a stage".into());
                    }
                    let mut stage = AtomicFile::begin(&root, OsStr::new(AFTER))?;
                    stage.write_all(b"atomic ")?;
                    if stage.reserve_range(i64::MAX as u64, 1).err().map(|e| e.kind())
                        != Some(std::io::ErrorKind::InvalidInput)
                    {
                        return Err("native app-stage reservation accepted an overflowing range".into());
                    }
                    stage.reserve_range(0, 8192)?;
                    use lutin_android_bridge::native::StagedPipeProgress;
                    let (mut pipe_in, mut pipe_out) = std::io::pipe()?;
                    if stage.try_stage_pipe(&mut pipe_in, 12)? != StagedPipeProgress::WouldBlock {
                        return Err("empty app pipe was treated as closed".into());
                    }
                    use std::os::fd::AsFd;
                    let pipe_token = looper.register(pipe_in.as_fd().try_clone_to_owned()?, FdInterest::Read)?;
                    let await_pipe = |looper: &mut NativeLooper, hangup| -> Result<(), Box<dyn std::error::Error>> {
                        for _ in 0..10 {
                            let event = looper.poll_once(Duration::from_millis(100))?;
                            if matches!(event.event, PollEvent::Ready { token: ready, events }
                                if ready == pipe_token && !events.error() && !events.invalid()
                                    && if hangup { events.hangup() } else { events.readable() && !events.hangup() })
                            {
                                return Ok(());
                            }
                        }
                        Err("app pipe Looper readiness or hangup missing".into())
                    };
                    pipe_out.write_all(b"replacement")?;
                    await_pipe(&mut looper, false)?;
                    let first = stage.try_stage_pipe(&mut pipe_in, 4)?;
                    drop(pipe_out);
                    await_pipe(&mut looper, true)?;
                    let last = stage.try_stage_pipe(&mut pipe_in, 12)?;
                    let eof = stage.try_stage_pipe(&mut pipe_in, 12)?;
                    if looper.remove(pipe_token)?.is_none() {
                        return Err("app pipe poll alias was not registered".into());
                    }
                    if !matches!(first, StagedPipeProgress::Bytes(n) if n.get() == 4)
                        || !matches!(last, StagedPipeProgress::Bytes(n) if n.get() == 7)
                        || eof != StagedPipeProgress::EndOfStream
                    {
                        return Err("app pipe staging progress or EOF did not match".into());
                    }
                    if fs::read(&target)? != b"synthetic file event" {
                        return Err("app opened destination changed before publication".into());
                    }
                    stage.commit()?;
                    use lutin_android_bridge::native::{DirectoryTargetWait, NativeEventCounter};
                    let mut cancel = NativeEventCounter::new()?;
                    let one = std::num::NonZeroU64::MIN;
                    cancel.sender()?.notify(one)?;
                    if watch.wait_target_cancellable(OsStr::new(AFTER), &mut scratch, Duration::ZERO, &cancel)?
                        != DirectoryTargetWait::Cancelled || cancel.try_take()? != Some(one)
                    {
                        return Err("directory wait consumed or ignored an observed cancellation".into());
                    }
                    let publish = watch.wait_target_cancellable(
                        OsStr::new(AFTER), &mut scratch, Duration::from_millis(500), &cancel,
                    )?;
                    if !matches!(publish, DirectoryTargetWait::Refresh(batch)
                        if !batch.rescan_required && !batch.directory_changed
                        && batch.flags.is_some_and(|flags| flags.raw() & DirectoryChangeFlags::MOVED_TO != 0))
                    {
                        return Err("atomic app-file target move-in did not survive cancelled wait".into());
                    }
                    log::info!("LutinRS verified cancelled native directory wait preserves atomic target refresh");
                    let PublishedAppFileUpdate::Replaced(mut latest_reader) =
                        refresh_published_app_file(&root, OsStr::new(AFTER), &old_reader)?
                    else {
                        return Err("app publication refresh did not open the new generation".into());
                    };
                    let mut old_bytes = Vec::new();
                    let mut latest_bytes = Vec::new();
                    old_reader.read_to_end(&mut old_bytes)?;
                    latest_reader.read_to_end(&mut latest_bytes)?;
                    if old_bytes != b"synthetic file event"
                        || latest_bytes != b"atomic replacement"
                        || fs::read_dir(&path)?.count() != 1
                    {
                        return Err("app atomic replacement was not complete".into());
                    }
                    log::info!("LutinRS verified app publication refresh identifies unchanged missing and replaced inodes");
                    looper.remove(token)?;
                    let mut source = fs::File::open(&target)?;
                    source.seek(SeekFrom::Start(2))?;
                    let beyond_eof = StageSource::Range { file: &source, offset: 7, len: 20 };
                    if AtomicFile::begin_with(&root, AFTER, beyond_eof, None)
                        .err()
                        .map(|err| err.kind())
                        != Some(std::io::ErrorKind::UnexpectedEof)
                    {
                        return Err("native range beyond EOF was not rejected".into());
                    }
                    let reserved = StageSource::ReservedRange { file: &source, offset: 7, len: 11 };
                    let mut range = AtomicFile::begin_with(&root, AFTER, reserved, None)?
                        .into_file()
                        .ok_or("uncancelled reserved range stage was discarded")?;
                    range.write_all(b"!")?;
                    if source.stream_position()? != 2 || fs::read(&target)? != b"atomic replacement"
                    {
                        return Err(
                            "native range copy changed the source cursor or published early".into(),
                        );
                    }
                    range.commit()?;
                    if fs::read(&target)? != b"replacement!" || fs::read_dir(&path)?.count() != 1 {
                        return Err("native range copy bytes or cleanup did not match".into());
                    }
                    use lutin_android_bridge::native::try_app_file_lease;
                    use std::os::unix::fs::MetadataExt;
                    let lease_dir = path.join(LEASE_DIR);
                    fs::create_dir(&lease_dir)?;
                    let leases = fs::File::open(&lease_dir)?;
                    let name = OsStr::new(LEASE_ANCHOR);
                    let held = try_app_file_lease(&leases, name)?.ok_or("first app file lease contended")?;
                    let inode = fs::metadata(lease_dir.join(name))?.ino();
                    if try_app_file_lease(&leases, name)?.is_some() {
                        return Err("separate app file description did not contend".into());
                    }
                    drop(held);
                    let _again = try_app_file_lease(&leases, name)?.ok_or("app file lease did not release")?;
                    if fs::metadata(lease_dir.join(name))?.ino() != inode {
                        return Err("app file lease released the anchor name".into());
                    }
                    log::info!("LutinRS verified private file lease contention and stable anchor");
                    use lutin_android_bridge::native::FileGenerationTransfer;
                    let generated = OsStr::new("generation.pub");
                    let size = source.metadata()?.len();
                    let whole = StageSource::AppGeneration { file: &source, max_bytes: size, reflink: false };
                    let Staged::Ready { file: mut full, transfer } = AtomicFile::begin_with(&root, generated, whole, None)? else {
                        return Err("uncancelled app generation stage was discarded".into());
                    };
                    if transfer != FileGenerationTransfer::Copied || source.stream_position()? != 2
                        || path.join(generated).exists()
                    {
                        return Err("native generation staged incorrect length, cursor or publication state".into());
                    }
                    full.write_all(b"!")?;
                    full.commit()?;
                    if fs::read(path.join(generated))? != b"atomic replacement!" {
                        return Err("native generation clone-or-copy changed payload or append position".into());
                    }
                    fs::remove_file(path.join(generated))?;
                    log::info!("LutinRS verified direct native app-file range publication and bounded generation staging: {transfer:?}");
                    let size = lutin_android_bridge::native::NativePageSize::current()?.bytes();
                    if !(4096..=65536).contains(&size) {
                        return Err("native page size outside clone fixture budget".into());
                    }
                    let clone_source = path.join("clone-source");
                    let clone_target = OsStr::new("clone-output");
                    let mut expected = vec![0x6d_u8; size];
                    fs::write(&clone_source, &expected)?;
                    fs::write(path.join(clone_target), b"previous")?;
                    let mut clone_input = fs::File::open(&clone_source)?;
                    clone_input.seek(SeekFrom::Start(7))?;
                    let entries = fs::read_dir(&path)?.count();
                    let clone = StageSource::AppGeneration { file: &clone_input, max_bytes: size as u64, reflink: true };
                    match AtomicFile::begin_with(&root, clone_target, clone, None) {
                        Ok(Staged::Cancelled) => return Err("uncancelled reflink stage was discarded".into()),
                        Ok(Staged::Ready { file: mut clone_stage, transfer: method }) => {
                            if !matches!(method, FileGenerationTransfer::Reflinked | FileGenerationTransfer::Copied)
                                || fs::read(path.join(clone_target))? != b"previous"
                                || clone_input.stream_position()? != 7
                            {
                                return Err("portable clone unexpectedly published or advanced the source".into());
                            }
                            clone_stage.write_all(b"!")?;
                            clone_stage.commit()?;
                            if fs::read(&clone_source)? != expected {
                                return Err("clone destination append changed source bytes".into());
                            }
                            expected.push(b'!');
                            if fs::read(path.join(clone_target))? != expected {
                                return Err("clone destination payload or append offset changed".into());
                            }
                            log::info!("LutinRS verified Android app-file reflink staging and isolated append: {method:?}");
                        }
                        Err(error) if matches!(error.raw_os_error(), Some(1 | 13)) => {
                            if fs::read(path.join(clone_target))? != b"previous"
                                || clone_input.stream_position()? != 7
                                || fs::read(&clone_source)? != expected
                            {
                                return Err("clone policy refusal modified source or publication".into());
                            }
                            log::info!("LutinRS verified Android app-file reflink policy refusal without publication");
                        }
                        Err(error) => return Err(error.into()),
                    }
                    if fs::read_dir(&path)?.count() != entries {
                        return Err("Android clone attempt left a staged directory entry".into());
                    }
                    fs::remove_file(path.join(clone_target))?;
                    fs::remove_file(clone_source)?;
                    log::info!("LutinRS verified reserved native source range before exact publication");
                    log::info!("LutinRS verified atomic app-file replacement and abort");
                    log::info!("LutinRS verified app-stage reservation preserves cursor and published bytes");
                    log::info!("LutinRS verified native app pipe staging distinguishes partial progress and EOF");
                    log::info!("LutinRS verified Looper app pipe hangup still drains staged bytes");
                    log::info!(
                        "LutinRS verified app-file reload after atomic publish notification"
                    );
                    use lutin_android_bridge::native::{DirectoryTargetFilter, DirectoryTargetsWait};
                    let mut pair_watch = NativeDirectoryWatch::new(&root)?;
                    let destination = OsStr::new(BEFORE);
                    let origin = OsStr::new(AFTER);
                    fs::rename(path.join(origin), path.join(destination))?;
                    if pair_watch.read_targets_batch(&[origin, origin], &mut scratch)
                        .err().map(|error| error.kind()) != Some(std::io::ErrorKind::InvalidInput)
                    {
                        return Err("directory batch accepted duplicate targets".into());
                    }
                    let targets = [destination, origin, OsStr::new("not-present")];
                    cancel.sender()?.notify(one)?;
                    if pair_watch.wait_targets_cancellable(&targets, &mut scratch, Duration::ZERO, &cancel)?
                        != DirectoryTargetsWait::Cancelled || cancel.try_take()? != Some(one)
                    {
                        return Err("directory multi-target wait drained a cancelled batch".into());
                    }
                    let DirectoryTargetsWait::Refresh([moved_in, moved_out, unused]) =
                        pair_watch.wait_targets_cancellable(&targets, &mut scratch, Duration::ZERO, &cancel)?
                    else {
                        return Err("directory multi-target rename batch was lost".into());
                    };
                    if moved_in.observed_events != 1
                        || !moved_in.flags.is_some_and(|flags| flags.raw() == DirectoryChangeFlags::MOVED_TO)
                        || moved_out.observed_events != 1
                        || !moved_out.flags.is_some_and(|flags| flags.raw() == DirectoryChangeFlags::MOVED_FROM)
                        || unused.needs_refresh() || moved_in.rescan_required || moved_out.directory_changed
                    {
                        return Err("directory rename notifications were misattributed".into());
                    }
                    log::info!("LutinRS verified single-watch multi-target rename after cancellation");
                    let mut unfinished = fs::File::create(path.join(origin))?;
                    unfinished.write_all(b"app-owned writer fixture")?;
                    let closed = [DirectoryTargetFilter {
                        name: origin, events: DirectoryChangeFlags::CLOSED_AFTER_WRITE,
                    }];
                    if pair_watch.wait_filtered_targets_cancellable(&closed, &mut scratch, Duration::ZERO, &cancel)?
                        != DirectoryTargetsWait::TimedOut
                    {
                        return Err("create signalled a completed write while the writer was open".into());
                    }
                    drop(unfinished);
                    let DirectoryTargetsWait::Refresh([finished]) =
                        pair_watch.wait_filtered_targets_cancellable(&closed, &mut scratch, Duration::ZERO, &cancel)?
                    else {
                        return Err("closed app-owned writer did not wake its filtered watch".into());
                    };
                    if finished.observed_events != 1
                        || !finished.flags.is_some_and(|flags| flags.raw() == DirectoryChangeFlags::CLOSED_AFTER_WRITE)
                    {
                        return Err("filtered write receipt contained an unexpected event".into());
                    }
                    let masked_path = path.join(MASKED);
                    fs::create_dir(&masked_path)?;
                    let masked_root = fs::File::open(&masked_path)?;
                    let mut masked = NativeDirectoryWatch::with_entry_interests(
                        &masked_root, DirectoryChangeFlags::CLOSED_AFTER_WRITE,
                    )?;
                    let mut pending = fs::File::create(masked_path.join(MASKED_FILE))?;
                    pending.write_all(b"masked")?;
                    if masked.read_batch(&mut scratch)?.next().is_some() {
                        return Err("kernel queued unrequested create before writer close".into());
                    }
                    drop(pending);
                    let closed = masked.read_target_batch(OsStr::new(MASKED_FILE), &mut scratch)?;
                    if closed.observed_events != 1
                        || !closed.flags.is_some_and(|flags| flags.raw() == DirectoryChangeFlags::CLOSED_AFTER_WRITE)
                    {
                        return Err("kernel mask lost or widened the subscribed close".into());
                    }
                    fs::rename(&masked_path, path.join(MASKED_MOVED))?;
                    let moved = masked.read_target_batch(OsStr::new(MASKED_FILE), &mut scratch)?;
                    if !moved.directory_changed || moved.observed_events != 0 {
                        return Err("kernel mask hid the watched directory's move barrier".into());
                    }
                    // One log record keeps these two adjacent receipts
                    // together after both independent assertions above.
                    log::info!(concat!(
                        "LutinRS verified kernel directory filter keeps close and directory move; ",
                        "LutinRS verified filtered directory watch waits for writer close",
                    ));
                    log::info!("LutinRS verified native app directory watch and rename cookie");
                    return Ok(());
                }
            }
            Err("native Looper directory events or move cookie missing".into())
        })();
        result.map_err(|e| e.to_string())
    })
    .join()
    .map_err(|_| "native directory watch worker panicked")??;
    Ok(())
}

fn verify_native_work_timing() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::measure_native_work;
    use std::{hint::black_box, time::Duration};
    // Exercise only a synthetic test workload and sleep on the native worker.
    // Keep the measured worker active long enough for a coarse virtual
    // thread-CPU clock to distinguish this from the empty control interval.
    const ITERATIONS: u64 = 1_048_576;
    let (result, busy) = measure_native_work(|| {
        let mut accumulator = 0_u64;
        for i in 0..ITERATIONS {
            accumulator = accumulator.wrapping_add(black_box(i));
        }
        accumulator
    });
    let busy = busy?;
    let sleep = Duration::from_millis(20);
    let (_, idle) = measure_native_work(|| std::thread::sleep(sleep));
    let idle = idle?;
    if result != ITERATIONS * (ITERATIONS - 1) / 2
        || busy.thread_cpu.is_zero()
        || busy.thread_cpu > busy.elapsed + Duration::from_millis(2)
        || idle.elapsed < sleep
        || idle.elapsed.saturating_sub(idle.thread_cpu) < sleep / 2
    {
        return Err(format!(
            "native elapsed versus calling-thread CPU clock mismatch: result={result}, busy={busy:?}, idle={idle:?}"
        ).into());
    }
    use lutin_android_bridge::native::{ProcessCpuSample, ProcessResourceUsage};
    let usage_before = ProcessResourceUsage::snapshot()?;
    let process_before = ProcessCpuSample::now(Duration::from_millis(250))?;
    // Keep the joined worker above coarse emulator CPU-accounting intervals.
    // This is a fixed, bounded workload, not a benchmark or a retry.
    const WORKER_ITERATIONS: u64 = 4 * ITERATIONS;
    let worker = std::thread::spawn(|| {
        measure_native_work(|| {
            let mut sum = 0_u64;
            for i in 0..WORKER_ITERATIONS {
                sum = sum.wrapping_add(black_box(i));
            }
            black_box(sum)
        })
    });
    let (worker_result, worker_timing) = worker.join().map_err(|_| "process CPU fixture worker panicked")?;
    let worker_timing = worker_timing?;
    let process = ProcessCpuSample::now(Duration::from_millis(250))?.since(process_before)?;
    if worker_result != WORKER_ITERATIONS * (WORKER_ITERATIONS - 1) / 2
        || worker_timing.thread_cpu.is_zero()
        || process.process_cpu < worker_timing.thread_cpu
        || process.elapsed_max < worker_timing.elapsed
        || !process.core_equivalents().is_some_and(|(low, high)| low > 0.0 && high >= low)
    {
        return Err(format!(
            "process CPU clock did not include the native worker or bound its elapsed time: result={worker_result}, worker={worker_timing:?}, process={process:?}"
        ).into());
    }
    let usage_after = ProcessResourceUsage::snapshot()?;
    let delta = usage_after.since(usage_before)?;
    if delta.user_cpu.saturating_add(delta.kernel_cpu).is_zero()
        || usage_after.peak_resident_bytes < usage_before.peak_resident_bytes
    {
        return Err("native process resource accounting lost CPU or peak residency".into());
    }
    use lutin_android_bridge::native::{NativePageSize, ProcessMemorySnapshot};
    let residency = ProcessMemorySnapshot::snapshot()?;
    let page = NativePageSize::current()?.bytes() as u64;
    if residency.resident_bytes == 0 || residency.resident_bytes % page != 0
        || residency.proportional_resident_bytes == 0
        || residency.proportional_resident_bytes > residency.resident_bytes
        || residency.private_clean_bytes.saturating_add(residency.private_dirty_bytes) > residency.resident_bytes
    {
        return Err("native process memory rollup returned inconsistent live counts".into());
    }
    log::info!("LutinRS verified own-process RSS and proportional residency from native rollup");
    verify_native_descriptor_count()?;
    log::info!("LutinRS verified native thread CPU and bracketed process resource accounting");
    use lutin_android_bridge::native::{NativeClockCorrelation, TimerClock};
    let before = TimerClock::Monotonic.now()?;
    let boot = TimerClock::BootTime.now()?;
    let after = TimerClock::Monotonic.now()?;
    let correlation = NativeClockCorrelation::sample(std::time::Duration::from_millis(250))?;
    let projected = correlation.boot_to_monotonic(boot)
        .ok_or("native boot timestamp did not fit monotonic clock")?;
    if projected.earliest > after || before > projected.latest {
        return Err("actual elapsed clocks did not overlap the sampled offset interval".into());
    }
    use lutin_android_bridge::native::{CameraTimestampProjectionError, CameraTimestampSource};
    let converted = correlation
        .camera_to_monotonic(Some(CameraTimestampSource::BootTime), boot)
        .map_err(|error| format!("boot-time camera projection: {error:?}"))?;
    let reverse = correlation.monotonic_to_boot(before)
        .ok_or("native monotonic timestamp did not fit boot clock")?;
    if converted != projected || reverse.earliest > boot
        || !matches!(
            correlation.camera_to_monotonic(Some(CameraTimestampSource::CameraLocal), boot),
            Err(CameraTimestampProjectionError::UnsupportedSource(CameraTimestampSource::CameraLocal))
        )
    {
        return Err("native clock projection accepted an incompatible source or interval".into());
    }
    log::info!("LutinRS verified bounded correlation of native boot and monotonic clocks");

    Ok(())
}

fn verify_native_descriptor_count() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        ProcessFdBudgetExceeded, ProcessFdLimit, ProcessFdLimits, ProcessFdPressure,
        ProcessFdSnapshot,
    };
    use std::{fs::File, io::ErrorKind};
    const BUDGET: usize = 65_536;
    let expected = std::fs::read_to_string("/proc/self/limits")?;
    let reported = expected.lines().find_map(|line| line.strip_prefix("Max open files"))
        .ok_or("own-process nofile limits missing")?;
    let mut reported = reported.split_whitespace();
    let parse = |value: &str| -> Result<ProcessFdLimit, Box<dyn std::error::Error>> {
        Ok(if value == "unlimited" { ProcessFdLimit::Unlimited }
        else { ProcessFdLimit::Finite(value.parse()?) })
    };
    let limits = ProcessFdLimits::snapshot()?;
    let counted = ProcessFdPressure::snapshot(BUDGET)?;
    if limits.soft != parse(reported.next().ok_or("missing soft nofile limit")?)?
        || limits.hard != parse(reported.next().ok_or("missing hard nofile limit")?)?
        || counted.limits != limits
        || match (limits.soft, counted.open_below_soft_limit) {
            (ProcessFdLimit::Unlimited, None) => false,
            (ProcessFdLimit::Finite(soft), Some(below)) => below > counted.open_descriptors || below as u64 > soft,
            _ => true,
        }
    {
        return Err("native descriptor limit or count disagreed with this app's procfs view".into());
    }
    log::info!("LutinRS verified own descriptor limits and bounded census against procfs");
    const OWNED: usize = 16;
    let budget_error = ProcessFdSnapshot::snapshot(1)
        .err()
        .ok_or("descriptor census accepted an insufficient budget")?;
    if budget_error.kind() != ErrorKind::InvalidData
        || budget_error.get_ref().and_then(|e| e.downcast_ref::<ProcessFdBudgetExceeded>())
            != Some(&ProcessFdBudgetExceeded { max_descriptors: 1 })
    {
        return Err("descriptor census did not identify its exhausted budget".into());
    }
    // Framework threads can open or close descriptors concurrently. Retry
    // a bounded number of brackets; only an exact, stable bracket passes.
    for _ in 0..4 {
        let before = ProcessFdSnapshot::snapshot(BUDGET)?.open_descriptors;
        let held = (0..OWNED)
            .map(|_| File::open("/dev/null"))
            .collect::<std::io::Result<Vec<_>>>()?;
        let during = ProcessFdSnapshot::snapshot(BUDGET)?.open_descriptors;
        drop(held);
        let after = ProcessFdSnapshot::snapshot(BUDGET)?.open_descriptors;
        if before == after && before.checked_add(OWNED) == Some(during) {
            log::info!("LutinRS verified bounded own-process descriptor count and cleanup");
            return Ok(());
        }
    }
    Err("could not bracket the app-owned descriptor count without concurrent churn".into())
}

fn verify_app_fd_channel() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{
        app_fd_channel, AppFdSendWait, AppFdWait, FdInterest, NativeEventCounter, NativeLooper, PollEvent,
        ReceivedAppFd,
    };
    use std::{
        io::{Read, Write},
        os::fd::AsFd,
        os::unix::net::UnixStream,
        time::Duration,
    };
    std::thread::spawn(|| -> Result<(), String> {
        let (sender, mut receiver) = app_fd_channel().map_err(|e| e.to_string())?;
        if !matches!(receiver.receive_with_timeout(Duration::ZERO).map_err(|e| e.to_string())?, ReceivedAppFd::WouldBlock) {
            return Err("private fd channel unexpectedly had a record".into());
        }
        let mut looper = NativeLooper::prepare().map_err(|e| e.to_string())?;
        let registered = receiver.try_clone_poll_fd().map_err(|e| e.to_string())?;
        let token = looper.register(registered, FdInterest::Read).map_err(|e| e.to_string())?;
        let (offered, mut peer) = UnixStream::pair().map_err(|e| e.to_string())?;
        let mut send_cancel = NativeEventCounter::new().map_err(|e| e.to_string())?;
        let permit = std::num::NonZeroU64::MIN;
        send_cancel.sender().and_then(|handle| handle.notify(permit)).map_err(|e| e.to_string())?;
        if sender.send_cancellable(offered.as_fd(), Duration::ZERO, &send_cancel).map_err(|e| e.to_string())?
            != AppFdSendWait::Cancelled
            || !matches!(receiver.receive().map_err(|e| e.to_string())?, ReceivedAppFd::WouldBlock)
            || send_cancel.try_take().map_err(|e| e.to_string())? != Some(permit)
        {
            return Err("cancelled descriptor send queued data or drained signal".into());
        }
        let worker = std::thread::spawn(move || {
            if sender.send_cancellable(offered.as_fd(), Duration::from_millis(400), &send_cancel)?
                != AppFdSendWait::Sent
            {
                return Err(std::io::Error::other("ready app fd sender failed to publish exact record"));
            }
            Ok::<_, std::io::Error>(sender)
        });
        let sender = worker.join().map_err(|_| "private fd sender panicked")?.map_err(|e| e.to_string())?;
        let mut ready = false;
        for _ in 0..5 {
            if matches!(looper.poll_once(Duration::from_millis(100)).map_err(|e| e.to_string())?.event,
                PollEvent::Ready { token: actual, events } if actual == token && events.readable()) {
                ready = true;
                break;
            }
        }
        if !ready { return Err("descriptor delivery did not wake the app's NDK Looper".into()); }
        let ReceivedAppFd::Descriptor(fd) = receiver.receive().map_err(|e| e.to_string())? else {
            return Err("private fd channel lost the transferred descriptor".into());
        };
        peer.write_all(b"fd").map_err(|e| e.to_string())?;
        let mut fd = UnixStream::from(fd);
        fd.set_read_timeout(Some(Duration::from_millis(400))).map_err(|e| e.to_string())?;
        let mut bytes = [0; 2];
        fd.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        if bytes != *b"fd" { return Err("transferred private descriptor contents mismatch".into()); }
        looper.remove(token).map_err(|e| e.to_string())?;
        drop(sender);
        if !matches!(receiver.receive().map_err(|e| e.to_string())?, ReceivedAppFd::Closed) {
            return Err("private fd channel closure was not observed".into());
        }
        let (sender, mut receiver) = app_fd_channel().map_err(|e| e.to_string())?;
        if !matches!(
            receiver.receive_with_timeout(Duration::from_millis(20)).map_err(|e| e.to_string())?,
            ReceivedAppFd::WouldBlock
        ) {
            return Err("bounded descriptor receive did not time out while its peer was live".into());
        }
        let mut cancel = NativeEventCounter::new().map_err(|e| e.to_string())?;
        if !matches!(receiver.receive_cancellable(Duration::ZERO, &cancel).map_err(|e| e.to_string())?, AppFdWait::TimedOut) {
            return Err("empty single-descriptor receive did not time out".into());
        }
        let (offer, mut peer) = UnixStream::pair().map_err(|e| e.to_string())?;
        sender.send(offer.as_fd()).map_err(|e| e.to_string())?;
        drop(offer);
        drop(sender);
        let ReceivedAppFd::Descriptor(imported) =
            receiver.receive_with_timeout(Duration::from_millis(400)).map_err(|e| e.to_string())?
        else {
            return Err("bounded descriptor receive lost its queued record at peer close".into());
        };
        peer.write_all(b"eof").map_err(|e| e.to_string())?;
        let mut imported = UnixStream::from(imported);
        imported.set_read_timeout(Some(Duration::from_millis(400))).map_err(|e| e.to_string())?;
        let mut label = [0; 3];
        imported.read_exact(&mut label).map_err(|e| e.to_string())?;
        if label != *b"eof" || !matches!(
            receiver.receive_with_timeout(Duration::ZERO).map_err(|e| e.to_string())?,
            ReceivedAppFd::Closed
        ) {
            return Err("bounded descriptor receive did not return data before EOF".into());
        }
        let (sender, mut receiver) = app_fd_channel().map_err(|e| e.to_string())?;
        let (offer, mut peer) = UnixStream::pair().map_err(|e| e.to_string())?;
        sender.send(offer.as_fd()).map_err(|e| e.to_string())?;
        drop((offer, sender));
        let signal = std::num::NonZeroU64::MIN;
        cancel.sender().and_then(|signal_fd| signal_fd.notify(signal)).map_err(|e| e.to_string())?;
        for _ in 0..2 {
            if !matches!(receiver.receive_cancellable(Duration::ZERO, &cancel).map_err(|e| e.to_string())?, AppFdWait::Cancelled) {
                return Err("single-descriptor cancellation did not take priority".into());
            }
        }
        if cancel.try_take().map_err(|e| e.to_string())? != Some(signal) {
            return Err("single-descriptor receive consumed its cancellation signal".into());
        }
        let AppFdWait::Descriptor(input) = receiver.receive_cancellable(Duration::ZERO, &cancel).map_err(|e| e.to_string())? else {
            return Err("cancelled single-descriptor receive lost its queued file".into());
        };
        peer.write_all(b"one").map_err(|e| e.to_string())?;
        let mut input = UnixStream::from(input);
        input.set_read_timeout(Some(Duration::from_millis(400))).map_err(|e| e.to_string())?;
        let mut bytes = [0; 3];
        input.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        if bytes != *b"one"
            || !matches!(receiver.receive_cancellable(Duration::ZERO, &cancel).map_err(|e| e.to_string())?, AppFdWait::Closed)
        {
            return Err("single-descriptor receive did not deliver data, then EOF".into());
        }
        Ok(())
    }).join().map_err(|_| "private fd receiver panicked")??;
    log::info!("LutinRS verified app-local descriptor transfer and native Looper readiness");
    log::info!("LutinRS verified bounded app descriptor receive drains data before peer closure");
    log::info!("LutinRS verified single descriptor cancellation preserves queued data before close");
    log::info!("LutinRS verified cancellable descriptor send preserves signal and exact record");
    Ok(())
}

fn verify_native_looper() -> Result<(), Box<dyn std::error::Error>> {
    // Dedicated Rust native thread: never poll NativeActivity/main Looper.
    let result = std::thread::spawn(|| -> Result<(), String> {
        use lutin_android_bridge::native::{
            EventNotify, FdInterest, NativeEventCounter, NativeLooper, NativeTimer, PollEvent,
            TimerClock, TimerDeadline,
        };
        use std::{
            io::{Read, Write},
            os::fd::{AsRawFd, OwnedFd},
            os::unix::net::UnixStream,
            time::Duration,
        };
        let mut owner = NativeLooper::prepare().map_err(|e| e.to_string())?;
        let nonblocking = owner.poll_once(Duration::ZERO).map_err(|e| e.to_string())?;
        if nonblocking.event != PollEvent::Timeout || nonblocking.wake_observed {
            return Err("fresh idle Looper did not report an immediate timeout".into());
        }
        let start = std::time::Instant::now();
        for _ in 0..8 {
            let idle = owner.poll_once(Duration::from_micros(500)).map_err(|e| e.to_string())?;
            if idle.event != PollEvent::Timeout || idle.wake_observed {
                return Err("idle submillisecond Looper wait did not time out cleanly".into());
            }
        }
        if start.elapsed() < Duration::from_millis(4) {
            return Err("positive submillisecond Looper waits returned immediately".into());
        }
        let overflow = Duration::from_millis(i32::MAX as u64) + Duration::from_nanos(1);
        if owner.poll_once(overflow) != Err(lutin_android_bridge::native::LoopError::TimeoutOverflow) {
            return Err("rounded Looper timeout overflow was not rejected".into());
        }
        log::info!("LutinRS verified idle native Looper submillisecond blocking and overflow");
        let (read, mut write) = UnixStream::pair().map_err(|e| e.to_string())?;
        read.set_nonblocking(true).map_err(|e| e.to_string())?;
        write.write_all(b"x").map_err(|e| e.to_string())?;
        let read_token = owner
            .register(OwnedFd::from(read), FdInterest::Read)
            .map_err(|e| e.to_string())?;
        let original_fd = owner.descriptor(read_token).ok_or("missing registered fd")?.as_raw_fd();
        let write_token = owner.rearm(read_token, FdInterest::Write)
            .map_err(|e| e.to_string())?
            .ok_or("could not switch the app socket to writable")?;
        if owner.descriptor(read_token).is_some()
            || owner.descriptor(write_token).map(|fd| fd.as_raw_fd()) != Some(original_fd)
            || owner.rearm(read_token, FdInterest::Read).map_err(|e| e.to_string())?.is_some()
        {
            return Err("stale Looper registration was not retired".into());
        }
        let mut writable = false;
        for _ in 0..5 {
            let event = owner.poll_once(Duration::from_millis(100)).map_err(|e| e.to_string())?;
            if matches!(event.event, PollEvent::Ready { token, events }
                if token == write_token && events.writable() && !events.readable())
            {
                writable = true;
                break;
            }
        }
        if !writable {
            return Err("native rearm did not replace read interest with write interest".into());
        }
        let token = owner.rearm(write_token, FdInterest::Read)
            .map_err(|e| e.to_string())?
            .ok_or("could not rearm the app socket for reading")?;
        if owner.descriptor(write_token).is_some() || token == read_token || token == write_token
            || owner.descriptor(token).map(|fd| fd.as_raw_fd()) != Some(original_fd) {
            return Err("native rearm reused a retired descriptor token".into());
        }
        let mut ready = false;
        for _ in 0..5 {
            let event = owner
                .poll_once(Duration::from_millis(100))
                .map_err(|e| e.to_string())?;
            if let PollEvent::Ready {
                token: actual,
                events,
            } = event.event
            {
                if actual == token && events.readable() {
                    ready = true;
                    break;
                }
            }
        }
        if !ready {
            return Err("native looper socketpair readiness missing".into());
        }
        let fd = owner
            .remove(token)
            .map_err(|e| e.to_string())?
            .ok_or("missing registered descriptor")?;
        let mut read = UnixStream::from(fd);
        let mut byte = [0u8; 1];
        read.read_exact(&mut byte).map_err(|e| e.to_string())?;
        if byte != *b"x" || owner.descriptor(token).is_some() {
            return Err("stale descriptor token or wrong byte".into());
        }

        log::info!("LutinRS verified native Looper interest rearm with fresh owned token");
        log::info!("LutinRS verified native Looper interest replacement preserves the original descriptor and pending byte");

        // Two ordinary Rust worker senders share one app counter. The
        // owning Looper watches a duplicate but the counter consumes it.
        let mut counter = NativeEventCounter::new().map_err(|e| e.to_string())?;
        let sender = counter.sender().map_err(|e| e.to_string())?;
        let also = sender.try_clone().map_err(|e| e.to_string())?;
        let counter_token = owner
            .register(
                counter.try_clone_poll_fd().map_err(|e| e.to_string())?,
                FdInterest::Read,
            )
            .map_err(|e| e.to_string())?;
        let first =
            std::thread::spawn(move || sender.notify(std::num::NonZeroU64::new(3).unwrap()));
        let second = std::thread::spawn(move || also.notify(std::num::NonZeroU64::new(4).unwrap()));
        if first
            .join()
            .map_err(|_| "first eventfd producer panicked")?
            .map_err(|e| e.to_string())?
            != EventNotify::Added
            || second
                .join()
                .map_err(|_| "second eventfd producer panicked")?
                .map_err(|e| e.to_string())?
                != EventNotify::Added
        {
            return Err("native eventfd did not add the worker counts".into());
        }
        let mut counted = false;
        for _ in 0..5 {
            let event = owner
                .poll_once(Duration::from_millis(100))
                .map_err(|e| e.to_string())?;
            if matches!(event.event, PollEvent::Ready { token, events }
                if token == counter_token && events.readable() && !events.error())
            {
                counted = true;
                break;
            }
        }
        if !counted
            || counter
                .try_take()
                .map_err(|e| e.to_string())?
                .map(|n| n.get())
                != Some(7)
            || counter.try_take().map_err(|e| e.to_string())?.is_some()
        {
            return Err("native eventfd did not coalesce and drain exactly once".into());
        }
        owner.remove(counter_token).map_err(|e| e.to_string())?;
        use lutin_android_bridge::native::NativeCounterWait;
        let mut cancel_counter = NativeEventCounter::new().map_err(|e| e.to_string())?;
        let batch = std::num::NonZeroU64::new(13).unwrap();
        let cancel_value = std::num::NonZeroU64::new(3).unwrap();
        if counter.sender().and_then(|sender| sender.notify(batch)).map_err(|e| e.to_string())?
            != EventNotify::Added
            || cancel_counter.sender().and_then(|sender| sender.notify(cancel_value))
                .map_err(|e| e.to_string())? != EventNotify::Added
        {
            return Err("could not queue app worker batch and its cancellation".into());
        }
        for _ in 0..2 {
            if counter.wait_take_cancellable(Duration::ZERO, &cancel_counter).map_err(|e| e.to_string())?
                != NativeCounterWait::Cancelled
            {
                return Err("cancelled worker wait consumed pending signals".into());
            }
        }
        if cancel_counter.try_take().map_err(|e| e.to_string())? != Some(cancel_value)
            || counter.wait_take_cancellable(Duration::ZERO, &cancel_counter).map_err(|e| e.to_string())?
                != NativeCounterWait::Count(batch)
            || counter.wait_take_cancellable(Duration::ZERO, &cancel_counter).map_err(|e| e.to_string())?
                != NativeCounterWait::TimedOut
        {
            return Err("worker wait lost the exact batch or returned spurious work".into());
        }
        use lutin_android_bridge::native::NativeCounterGroupWait;
        let mut other_counter = NativeEventCounter::new().map_err(|e| e.to_string())?;
        let other_work = std::num::NonZeroU64::new(23).unwrap();
        for (target, value) in [(&counter, batch), (&other_counter, other_work), (&cancel_counter, cancel_value)] {
            if target.sender().and_then(|sender| sender.notify(value)).map_err(|e| e.to_string())?
                != EventNotify::Added
            {
                return Err("native group did not accept its work or cancellation".into());
            }
        }
        if NativeEventCounter::wait_any_cancellable(
            &[&counter, &other_counter], Duration::ZERO, &cancel_counter,
        ).map_err(|e| e.to_string())? != NativeCounterGroupWait::Cancelled
            || cancel_counter.try_take().map_err(|e| e.to_string())? != Some(cancel_value)
        {
            return Err("native group failed to preserve its cancellation signal".into());
        }
        for _ in 0..2 {
            if !matches!(NativeEventCounter::wait_any_cancellable(
                &[&counter, &other_counter], Duration::ZERO, &cancel_counter,
            ).map_err(|e| e.to_string())?, NativeCounterGroupWait::Ready(bits) if bits.get() == 0b11)
            {
                return Err("native group did not return both unconsumed counters".into());
            }
        }
        if counter.try_take().map_err(|e| e.to_string())? != Some(batch)
            || !matches!(NativeEventCounter::wait_any_cancellable(
                &[&counter, &other_counter], Duration::ZERO, &cancel_counter,
            ).map_err(|e| e.to_string())?, NativeCounterGroupWait::Ready(bits) if bits.get() == 0b10)
            || other_counter.try_take().map_err(|e| e.to_string())? != Some(other_work)
        {
            return Err("native group drained a counter before the caller asked".into());
        }
        log::info!("LutinRS verified native Looper eventfd worker counts and cancellable batch drain and multi-counter readiness");

        let mut permits = lutin_android_bridge::native::NativeEventSemaphore::new(1)
            .map_err(|e| e.to_string())?;
        let permit_token = owner
            .register(permits.try_clone_poll_fd().map_err(|e| e.to_string())?, FdInterest::Read)
            .map_err(|e| e.to_string())?;
        let release = permits.sender().map_err(|e| e.to_string())?;
        if std::thread::spawn(move || release.notify(std::num::NonZeroU64::new(2).unwrap()))
            .join()
            .map_err(|_| "native permit producer panicked")?
            .map_err(|e| e.to_string())?
            != EventNotify::Added
        {
            return Err("native permit producer did not add its two permits".into());
        }
        for _ in 0..3 {
            let mut available = false;
            for _ in 0..5 {
                let event = owner.poll_once(Duration::from_millis(100)).map_err(|e| e.to_string())?;
                if matches!(event.event, PollEvent::Ready { token, events }
                    if token == permit_token && events.readable() && !events.error())
                {
                    available = true;
                    break;
                }
            }
            if !available || !permits.try_acquire().map_err(|e| e.to_string())? {
                return Err("one native permit read cleared remaining Looper readiness".into());
            }
        }
        let empty = owner.poll_once(Duration::ZERO).map_err(|e| e.to_string())?;
        if matches!(empty.event, PollEvent::Ready { token, .. } if token == permit_token)
            || permits.try_acquire().map_err(|e| e.to_string())?
        {
            return Err("native exhausted permit counter remained readable".into());
        }
        owner.remove(permit_token).map_err(|e| e.to_string())?;
        log::info!("LutinRS verified native Looper keeps remaining semaphore permits pollable");
        use lutin_android_bridge::native::NativePermitWait;
        let mut permit_cancel = NativeEventCounter::new().map_err(|e| e.to_string())?;
        let two = std::num::NonZeroU64::new(2).unwrap();
        let one = std::num::NonZeroU64::MIN;
        if permits.sender().and_then(|sender| sender.notify(two)).map_err(|e| e.to_string())?
            != EventNotify::Added
            || permit_cancel.sender().and_then(|sender| sender.notify(one)).map_err(|e| e.to_string())?
                != EventNotify::Added
        {
            return Err("native cancellable permit fixture could not queue both signals".into());
        }
        for _ in 0..2 {
            if permits.wait_acquire_cancellable(Duration::ZERO, &permit_cancel).map_err(|e| e.to_string())?
                != NativePermitWait::Cancelled
            {
                return Err("native permit wait consumed a simultaneously pending cancellation".into());
            }
        }
        if permit_cancel.try_take().map_err(|e| e.to_string())? != Some(one) {
            return Err("native permit wait consumed cancellation instead of preserving it".into());
        }
        for _ in 0..2 {
            if permits.wait_acquire_cancellable(Duration::ZERO, &permit_cancel).map_err(|e| e.to_string())?
                != NativePermitWait::Acquired
            {
                return Err("native permit wait lost work on cancellation".into());
            }
        }
        if permits.wait_acquire_cancellable(Duration::ZERO, &permit_cancel).map_err(|e| e.to_string())?
            != NativePermitWait::TimedOut
        {
            return Err("native permit wait did not report an empty zero-timeout wait".into());
        }
        log::info!("LutinRS verified native permit cancellation preserves both fd signals and pending work");
        use lutin_android_bridge::native::{
            current_worker_cpu_mask, observe_worker_cpu_endpoints, with_narrowed_worker_affinity,
            WorkerCpuEndpoints, WorkerCpuMask, WorkerResourceUsage,
        };
        let original = current_worker_cpu_mask().map_err(|e| e.to_string())?;
        let first_cpu = original.cpus().next().ok_or("native worker has no allowed CPU")?;
        let target = WorkerCpuMask::from_cpus(&[first_cpu]).map_err(|e| e.to_string())?;
        let before_cpu_scope = WorkerResourceUsage::snapshot().map_err(|e| e.to_string())?;
        let scoped = with_narrowed_worker_affinity(&target, || {
            observe_worker_cpu_endpoints(|| {
                Ok::<_, std::io::Error>((current_worker_cpu_mask()?, WorkerResourceUsage::snapshot()?))
            })
        }).map_err(|e| format!("{e}; restore after apply: {:?}", e.restoration))?;
        scoped.restoration.map_err(|e| e.to_string())?;
        let (measured, endpoints) = scoped.result;
        let (effective, in_cpu_scope) = measured.map_err(|e| e.to_string())?;
        if endpoints.map_err(|e| e.to_string())? != (WorkerCpuEndpoints { before: first_cpu, after: first_cpu }) {
            return Err("native worker placement escaped its single-CPU observation scope".into());
        }
        in_cpu_scope.since(&before_cpu_scope).map_err(|e| e.to_string())?;
        if effective != target
            || current_worker_cpu_mask().map_err(|e| e.to_string())? != original
        {
            return Err("native worker CPU allowance did not narrow and restore exactly".into());
        }
        log::info!("LutinRS verified scoped native worker CPU allowance readback and restoration");
        log::info!("LutinRS verified resource delta for the same native worker");
        log::info!("LutinRS verified native worker CPU observations inside restored single-CPU scope");

        // An app-local one-shot timer must wake the native Looper, and
        // its owner (not a duplicate poll fd) consumes the kernel count.
        let mut timer = NativeTimer::new(TimerClock::Monotonic).map_err(|e| e.to_string())?;
        let timer_token = owner
            .register(
                timer.try_clone_poll_fd().map_err(|e| e.to_string())?,
                FdInterest::Read,
            )
            .map_err(|e| e.to_string())?;
        if timer
            .read_expirations()
            .map_err(|e| e.to_string())?
            .is_some()
        {
            return Err("unarmed native timer was readable".into());
        }
        timer
            .arm_after(Duration::from_millis(2), None)
            .map_err(|e| e.to_string())?;
        let mut timer_ready = false;
        for _ in 0..10 {
            let event = owner
                .poll_once(Duration::from_millis(100))
                .map_err(|e| e.to_string())?;
            if matches!(event.event, PollEvent::Ready { token, events }
                if token == timer_token && events.readable() && !events.error())
            {
                timer_ready = true;
                break;
            }
        }
        if !timer_ready
            || timer
                .read_expirations()
                .map_err(|e| e.to_string())?
                .map(|count| count.get())
                != Some(1)
            || timer
                .read_expirations()
                .map_err(|e| e.to_string())?
                .is_some()
            || timer
                .schedule()
                .map_err(|e| e.to_string())?
                .remaining
                .is_some()
        {
            return Err("native timer expiration did not drain exactly once".into());
        }
        let wrong = TimerDeadline::after(TimerClock::BootTime, Duration::from_secs(1))
            .map_err(|e| e.to_string())?;
        if timer.arm_at(wrong, None).is_ok() {
            return Err("absolute timer accepted a different clock domain".into());
        }
        let past = TimerDeadline::at(timer.clock(), Duration::from_nanos(1))
            .map_err(|e| e.to_string())?;
        let period = Duration::from_secs(5);
        timer.arm_at(past, Some(period)).map_err(|e| e.to_string())?;
        let mut old_ready = false;
        for _ in 0..10 {
            let event = owner
                .poll_once(Duration::from_millis(100))
                .map_err(|e| e.to_string())?;
            if matches!(event.event, PollEvent::Ready { token, events }
                if token == timer_token && events.readable() && !events.error())
            {
                old_ready = true;
                break;
            }
        }
        let later = TimerDeadline::after(timer.clock(), Duration::from_secs(60))
            .map_err(|e| e.to_string())?;
        let previous = timer.replace_at(later, None).map_err(|e| e.to_string())?;
        if !old_ready || previous.interval != Some(period)
            || !previous.remaining.is_some_and(|remaining| remaining <= period)
            || timer.read_expirations().map_err(|e| e.to_string())?.is_some()
        {
            return Err("timerfd schedule swap did not clear old unread periodic ticks".into());
        }
        let disarmed = timer.disarm_with_previous().map_err(|e| e.to_string())?;
        if disarmed.interval.is_some() || disarmed.remaining.is_none()
            || timer.schedule().map_err(|e| e.to_string())?.remaining.is_some()
        {
            return Err("timerfd disarm did not return and clear the replacement".into());
        }
        let deadline = TimerDeadline::after(timer.clock(), Duration::from_millis(2))
            .map_err(|e| e.to_string())?;
        let empty = timer.replace_at(deadline, None).map_err(|e| e.to_string())?;
        if empty.remaining.is_some() || empty.interval.is_some() {
            return Err("timerfd replacement of disarmed timer reported a schedule".into());
        }
        let mut absolute_ready = false;
        for _ in 0..10 {
            let event = owner
                .poll_once(Duration::from_millis(100))
                .map_err(|e| e.to_string())?;
            if matches!(event.event, PollEvent::Ready { token, events }
                if token == timer_token && events.readable() && !events.error())
            {
                absolute_ready = true;
                break;
            }
        }
        if !absolute_ready
            || timer
                .read_expirations()
                .map_err(|e| e.to_string())?
                .map(|count| count.get())
                != Some(1)
        {
            return Err("absolute native timer expiration missing".into());
        }
        {
            use lutin_android_bridge::native::NativeTimerWait;
            let mut cancel = NativeEventCounter::new().map_err(|e| e.to_string())?;
            let mut timer = NativeTimer::new(TimerClock::BootTime).map_err(|e| e.to_string())?;
            if timer.wait_expirations_cancellable(Duration::ZERO, &cancel).map_err(|e| e.to_string())? != NativeTimerWait::TimedOut {
                return Err("disarmed native timer appeared ready".into());
            }
            let due = TimerDeadline::at(TimerClock::BootTime, Duration::from_nanos(1)).map_err(|e| e.to_string())?;
            timer.arm_at(due, None).map_err(|e| e.to_string())?;
            let one = std::num::NonZeroU64::MIN;
            if cancel.sender().and_then(|sender| sender.notify(one)).map_err(|e| e.to_string())? != EventNotify::Added {
                return Err("could not signal timer cancellation".into());
            }
            for _ in 0..2 {
                if timer.wait_expirations_cancellable(Duration::ZERO, &cancel).map_err(|e| e.to_string())? != NativeTimerWait::Cancelled {
                    return Err("native timer consumed an expiration while cancellation was ready".into());
                }
            }
            if cancel.try_take().map_err(|e| e.to_string())? != Some(one)
                || timer.wait_expirations_cancellable(Duration::from_millis(400), &cancel).map_err(|e| e.to_string())? != NativeTimerWait::Expired(one)
                || timer.wait_expirations_cancellable(Duration::ZERO, &cancel).map_err(|e| e.to_string())? != NativeTimerWait::TimedOut
            {
                return Err("native timer did not retain exactly one expired tick across cancellation".into());
            }
            log::info!("LutinRS verified raw timer cancellation preserves exactly one expired tick");
        }
        log::info!("LutinRS verified timerfd schedule swap preserved Looper registration and cleared old ticks");
        let mut boot = NativeTimer::new(TimerClock::BootTime).map_err(|e| e.to_string())?;
        boot.arm_after(Duration::from_secs(30), Some(Duration::from_secs(5)))
            .map_err(|e| e.to_string())?;
        if boot.schedule().map_err(|e| e.to_string())?.interval != Some(Duration::from_secs(5)) {
            return Err("native periodic timer interval mismatch".into());
        }
        boot.disarm().map_err(|e| e.to_string())?;
        if boot
            .schedule()
            .map_err(|e| e.to_string())?
            .remaining
            .is_some()
        {
            return Err("native timer did not disarm".into());
        }
        owner.remove(timer_token).map_err(|e| e.to_string())?;
        let wake = owner.wake_handle();
        let sender = wake.clone();
        let sender = std::thread::spawn(move || sender.wake());
        if !sender.join().map_err(|_| "wake thread failed")? {
            return Err("wake not accepted".into());
        }
        let outcome = owner
            .poll_once(Duration::from_millis(100))
            .map_err(|e| e.to_string())?;
        if !outcome.wake_observed {
            return Err("cross-thread wake not observed".into());
        }
        drop(owner);
        if wake.wake() {
            return Err("closed looper accepted wake".into());
        }
        Ok(())
    })
    .join()
    .map_err(|_| "native looper test thread panicked")?;
    result?;
    log::info!("LutinRS verified direct NDK Looper fd, relative/absolute timer and wake");
    Ok(())
}

fn verify_native_audio_output(api_level: i32) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::audio::{
        open_output_with_notices, AudioUsage, OutputConfig, PlaybackStartOutcome, PlaybackState,
    };
    use std::time::{Duration, Instant};
    // Disposable smoke uses silence only; no microphone, actual call, or
    // user audio. Native AAudio callback must consume from the Rust queue.
    let (mut producer, mut stream, mut notices) = open_output_with_notices::<i16>(OutputConfig {
        sample_rate_hz: 48000,
        channels: 1,
        ring_frames: 4096,
        usage: AudioUsage::VoiceCommunication,
    })?;
    let initial = notices.drain()?;
    if initial.wake || initial.retired || initial.fault.is_some() {
        return Err("new AAudio output unexpectedly delivered a fault or retirement notice".into());
    }
    if stream.effect_session().is_some() {
        return Err("default AAudio stream unexpectedly opted in to an effects session".into());
    }
    if !matches!(stream.wait_for_start(Duration::ZERO)?, PlaybackStartOutcome::NotStarted(PlaybackState::Open)) {
        return Err("AAudio startup probe did not leave the open stream in its original nonplaying state".into());
    }
    if stream.playback_timestamp()?.is_some() {
        return Err("AAudio reported a timestamp before the stream was started".into());
    }
    const SILENT_FRAMES: usize = 1024;
    if producer.push_silence(SILENT_FRAMES)? != SILENT_FRAMES {
        return Err("AAudio generated silence was not staged before startup".into());
    }

    // Separately assert real values on a software queue, never on speakers.
    let (mut generated, mut consume) = lutin_android_bridge::audio::pcm_ring::<i16>(4, 2)?;
    generated.push(&[1, -1, 2, -2, 3, -3])?;
    consume.render(&mut [0; 4])?;
    use lutin_android_bridge::audio::PcmGenerateError;
    if generated.try_push_generated(3, |frame, channel| {
        if (frame, channel) == (1, 1) { Err("synthetic source ended") } else { Ok(99) }
    }) != Err(PcmGenerateError::Generate("synthetic source ended"))
        || generated.free_frames() != 3
    {
        return Err("native smoke PCM generation published a failed wrapped batch".into());
    }
    log::info!("LutinRS verified failed PCM generation does not publish either wrapped region");
    if generated.push_generated(9, |frame, channel| 10 + (frame * 2 + channel) as i16)? != 3 {
        return Err("native smoke PCM generation did not accept exactly the free prefix".into());
    }
    let mut produced = [0; 8];
    if consume.render(&mut produced)? != 4 || produced != [3, -3, 10, 11, 12, 13, 14, 15] {
        return Err("native smoke PCM generation lost stereo order around wrap".into());
    }
    log::info!("LutinRS verified direct PCM generation across wrap and bounded stereo publication");
    use lutin_android_bridge::audio::{PcmDiscardObservation, PcmDiscardRequestError};
    generated.push(&[21, -21, 22, -22])?;
    let mut receipt = generated.request_tracked_discard()?;
    if receipt.poll() != PcmDiscardObservation::Pending
        || !matches!(generated.request_tracked_discard(), Err(PcmDiscardRequestError::Busy))
    {
        return Err("software PCM discard receipt admitted overlapping waits".into());
    }
    generated.push(&[23, -23])?;
    generated.request_discard_queued()?;
    generated.push(&[24, -24])?;
    if generated.free_frames() != 0
        || generated.software_discarded_frames() != 0
        || consume.render(&mut produced)? != 1
        || produced != [24, -24, 0, 0, 0, 0, 0, 0]
        || generated.free_frames() != 4
        || generated.software_discarded_frames() != 3
    {
        return Err("software PCM discard did not preserve the post-cutoff stereo frame".into());
    }
    if receipt.poll() != (PcmDiscardObservation::Applied { skipped_frames: 3 }) {
        return Err("PCM receipt did not acknowledge the coalesced cutoff".into());
    }
    let mut empty = generated.request_tracked_discard()?;
    if consume.render(&mut produced)? != 0
        || empty.poll() != (PcmDiscardObservation::Applied { skipped_frames: 0 })
    {
        return Err("PCM receipt treated a no-op as still pending".into());
    }
    log::info!("LutinRS verified PCM discard receipt distinguishes applied and acknowledged zero");
    log::info!("LutinRS verified software PCM discard preserves frames after its cutoff and counts applied frames");
    stream.request_start()?;
    let started = stream.wait_for_start(Duration::from_millis(750))?;
    if started != PlaybackStartOutcome::Started {
        return Err(format!("AAudio did not complete the requested startup: {started:?}").into());
    }
    log::info!("LutinRS verified bounded AAudio startup reached Started");
    let app_format = stream.format();
    match (api_level >= 34, stream.hardware_format()?) {
        (true, Some(hardware)) => {
            if hardware.sample_rate_hz == 0
                || hardware.channels == 0
                || app_format.sample_rate_hz != 48000
                || app_format.channels != 1
                || app_format.aaudio_format != 1
                || stream.format() != app_format
            {
                return Err("AAudio hardware geometry did not preserve the app PCM contract".into());
            }
            log::info!("LutinRS verified AAudio hardware format query separate from app PCM");
        }
        (false, None) => {}
        _ => return Err("unexpected AAudio hardware format capability".into()),
    }
    let deadline = Instant::now() + Duration::from_millis(2500);
    let mut first = None;
    loop {
        if let Some(error) = stream.callback_error() {
            return Err(error.into());
        }
        let stats = stream.stats()?;
        if let Some(timestamp) = stream.playback_timestamp()? {
            let initial = first.get_or_insert(timestamp);
            if timestamp.frame_position < initial.frame_position
                || timestamp.monotonic_nanos < initial.monotonic_nanos
            {
                return Err("AAudio timestamp regressed".into());
            }
            if stats.callbacks >= 2
                && timestamp.frame_position > initial.frame_position
                && timestamp.monotonic_nanos > initial.monotonic_nanos
            {
                let now = lutin_android_bridge::native::TimerClock::Monotonic
                    .now()?
                    .as_nanos();
                if now.abs_diff(u128::from(timestamp.monotonic_nanos)) > 2_000_000_000 {
                    return Err("AAudio timestamp did not use the native monotonic clock".into());
                }
                break;
            }
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "AAudio fixture output/timestamp deadline, state {:?}",
                stream.state()?
            )
            .into());
        }
        producer.push_silence(SILENT_FRAMES)?;
        // Only this app's native worker sleeps; audio callback never blocks.
        std::thread::sleep(Duration::from_millis(10));
    }
    {
        use lutin_android_bridge::{audio::PlaybackClock, native::TimerClock};
        let sample = stream.playback_timestamp_in(PlaybackClock::BootTime)?
            .ok_or("started AAudio did not publish its BOOTTIME timestamp")?;
        let now = TimerClock::BootTime.now()?.as_nanos();
        if sample.clock != PlaybackClock::BootTime || sample.as_monotonic().is_some()
            || now.abs_diff(u128::from(sample.elapsed_nanos)) > 2_000_000_000
        {
            return Err("AAudio BOOTTIME timestamp was not in its declared domain".into());
        }
        log::info!("LutinRS verified native AAudio BOOTTIME separate from monotonic timestamps");
    }
    if stream.state()? != PlaybackState::Started {
        return Err("AAudio playback stopped before buffer observation".into());
    }
    let max_request =
        core::num::NonZeroU32::new(u32::try_from(stream.format().buffer_capacity_frames)?)
            .ok_or("AAudio has no output frames capacity")?;
    {
        use lutin_android_bridge::audio::BufferTune;
        let mut tuner = stream.buffer_tuner(max_request);
        match tuner.tune_once()? {
            BufferTune::Baseline => {}
            _ => return Err("started native output did not establish xrun baseline".into()),
        }
    }
    log::info!("LutinRS verified native AAudio output-buffer tuning baseline");
    stream.request_stop()?;
    // Native requestStop is asynchronous; do not treat it as completion.
    let state = stream.state()?;
    if matches!(state, PlaybackState::Stopping) {
        let _ = stream.wait_state_change(state, Duration::from_millis(500));
    }
    use lutin_android_bridge::audio::OutputResourceRelease;
    match (api_level >= 30, stream.release_resources()?) {
        (true, OutputResourceRelease::Released(released)) => {
            if released.state()? != PlaybackState::Closing || released.format() != app_format {
                return Err("AAudio release did not preserve a queryable closing owner".into());
            }
            released.close()?;
            log::info!("LutinRS verified native AAudio two-phase release and final close");
        }
        (false, OutputResourceRelease::Unsupported(output)) => output.close()?,
        _ => return Err("unexpected AAudio release availability".into()),
    }
    let retirement = notices.drain()?;
    let drained = notices.drain()?;
    if !retirement.wake || !retirement.retired || retirement.fault.is_some()
        || drained.wake || !drained.retired || drained.fault.is_some()
    {
        return Err("AAudio retirement was not signaled exactly once without a fault".into());
    }
    log::info!("LutinRS verified native AAudio control notification on clean retirement");
    {
        use lutin_android_bridge::audio::{
            open_output_with_options, AudioOutputOptions, OutputSharingMode, OutputSharingPreference,
        };
        // Do not start playback. Request the mode only on this disposable
        // app stream, then release it before opening the ordinary default.
        let config = OutputConfig {
            sample_rate_hz: 48_000,
            channels: 2,
            ring_frames: 2048,
            usage: AudioUsage::Media,
        };
        let options = AudioOutputOptions::new().with_platform_sample_rate();
        let preferred = open_output_with_options::<i16>(
            config,
            options.with_sharing_preference(OutputSharingPreference::PreferExclusive),
        )?;
        let format = preferred.stream.format();
        let actual = match (format.negotiated_sharing(), format.sharing_mode) {
            (OutputSharingMode::Exclusive, 0) => "exclusive",
            (OutputSharingMode::Shared, 1) => "shared fallback",
            _ => return Err("AAudio reported unrecognized sharing negotiation".into()),
        };
        if preferred.stream.state()? != PlaybackState::Open || preferred.stream.stats()?.callbacks != 0 {
            return Err("AAudio sharing probe unexpectedly started".into());
        }
        preferred.stream.close()?;
        let default = open_output_with_options::<i16>(config, options)?;
        if default.stream.format().negotiated_sharing() != OutputSharingMode::Shared {
            return Err("AAudio default no longer preserves shared mode".into());
        }
        default.stream.close()?;
        log::info!("LutinRS verified AAudio exclusive preference with {actual} and subsequent shared default");
    }
    if api_level >= 28 {
        use lutin_android_bridge::audio::open_output_with_effect_session;
        let (_producer, session_stream) = open_output_with_effect_session::<i16>(OutputConfig {
            sample_rate_hz: 48000,
            channels: 1,
            ring_frames: 16,
            usage: AudioUsage::Media,
        })?;
        if session_stream.effect_session().map(|session| session.as_android_id() > 0) != Some(true)
            || session_stream.state()? != PlaybackState::Open
        {
            return Err("AAudio did not allocate a session on the new inactive own stream".into());
        }
        session_stream.close()?;
        log::info!("LutinRS verified opt-in native effects session on an inactive AAudio stream");
    }
    if api_level >= 32 {
        use lutin_android_bridge::audio::{open_output_with_channel_layout, AudioError, OutputChannelLayout};
        let stereo = OutputConfig {
            sample_rate_hz: 48000,
            channels: 2,
            ring_frames: 16,
            usage: AudioUsage::Media,
        };
        if !matches!(
            open_output_with_channel_layout::<i16>(stereo, OutputChannelLayout::Mono),
            Err(AudioError::InvalidConfig)
        ) {
            return Err("AAudio positional mask accepted a mismatched PCM ring channel count".into());
        }
        let (stereo_pcm, stream) =
            open_output_with_channel_layout::<i16>(stereo, OutputChannelLayout::Stereo)?;
        if stream.channel_layout() != Some(OutputChannelLayout::Stereo)
            || stream.format().channels != 2 || stereo_pcm.channels() != 2
            || stream.state()? != PlaybackState::Open
        {
            return Err("AAudio did not preserve the exact positional mask on inactive output".into());
        }
        stream.close()?;
        log::info!("LutinRS verified exact native AAudio stereo position mask");
    }
    if api_level >= 29 {
        use lutin_android_bridge::audio::{open_output_with_capture_restriction, OutputCaptureRestriction};
        let (_pcm, restricted) = open_output_with_capture_restriction::<i16>(
            OutputConfig {
                sample_rate_hz: 48000,
                channels: 1,
                ring_frames: 16,
                usage: AudioUsage::Media,
            },
            OutputCaptureRestriction::Disallow,
        )?;
        if restricted.capture_restriction() != Some(OutputCaptureRestriction::Disallow)
            || restricted.state()? != PlaybackState::Open
        {
            return Err("AAudio did not report the requested playback capture opt-out".into());
        }
        restricted.close()?;
        log::info!("LutinRS verified native AAudio playback capture opt-out");
    }
    if api_level >= 32 {
        use lutin_android_bridge::audio::{
            open_output_with_options, AudioError, AudioOutputOptions, OutputCaptureRestriction,
            OutputChannelLayout,
        };
        let capacity = core::num::NonZeroU32::new(256).expect("fixed fixture capacity");
        let options = AudioOutputOptions::new()
            .with_channel_layout(OutputChannelLayout::Stereo)
            .with_capture_restriction(OutputCaptureRestriction::Disallow)
            .with_effect_session()
            .with_control_notices()
            .with_native_buffer_capacity(capacity);
        let stereo = OutputConfig {
            sample_rate_hz: 48_000,
            channels: 2,
            ring_frames: 16,
            usage: AudioUsage::Media,
        };
        if !matches!(
            open_output_with_options::<i16>(OutputConfig { channels: 1, ..stereo }, options),
            Err(AudioError::InvalidConfig)
        ) {
            return Err("combined AAudio options accepted a mismatched PCM ring".into());
        }
        let too_large = options.with_native_buffer_capacity(
            core::num::NonZeroU32::new(u32::MAX).expect("nonzero overflow fixture"),
        );
        if !matches!(open_output_with_options::<i16>(stereo, too_large), Err(AudioError::InvalidConfig)) {
            return Err("AAudio accepted a capacity beyond the native signed range".into());
        }
        let opened = open_output_with_options::<i16>(stereo, options)?;
        if opened.producer.channels() != 2
            || opened.stream.channel_layout() != Some(OutputChannelLayout::Stereo)
            || opened.stream.native_buffer_capacity_request() != Some(capacity)
            || opened.stream.format().buffer_capacity_frames <= 0
            || opened.stream.capture_restriction() != Some(OutputCaptureRestriction::Disallow)
            || opened.stream.effect_session().map(|session| session.as_android_id() > 0) != Some(true)
            || opened.stream.state()? != PlaybackState::Open
        {
            return Err("combined AAudio options were not all preserved on the new stream".into());
        }
        let mut control = opened.notices.ok_or("combined AAudio control notices missing")?;
        let before = control.drain()?;
        opened.stream.close()?;
        let after = control.drain()?;
        if before.retired || before.wake || before.fault.is_some()
            || !after.retired || !after.wake || after.fault.is_some()
        {
            return Err("combined AAudio options missed clean retirement or presented a fault".into());
        }
        log::info!("LutinRS verified combined native AAudio output options");

        let quantum = core::num::NonZeroU32::new(96).expect("fixture callback quantum");
        let fixed_options = AudioOutputOptions::new()
            .with_fixed_callback_frames(quantum)
            .with_control_notices();
        if !matches!(open_output_with_options::<i16>(stereo, fixed_options), Err(AudioError::InvalidConfig)) {
            return Err("fixed audio callback larger than its app ring was accepted".into());
        }
        let fixed = open_output_with_options::<i16>(OutputConfig { ring_frames: 256, ..stereo }, fixed_options)?;
        let mut stream = fixed.stream;
        let mut notice = fixed.notices.ok_or("fixed audio notices unavailable")?;
        if stream.callback_frames()? != Some(quantum) {
            return Err("AAudio did not report the exact requested callback quantum".into());
        }
        stream.request_start()?;
        if stream.wait_for_start(Duration::from_millis(750))? != PlaybackStartOutcome::Started {
            return Err("fixed-quantum audio startup failed".into());
        }
        let until = Instant::now() + Duration::from_millis(700);
        while stream.stats()?.callbacks < 2 {
            if Instant::now() >= until || notice.drain()?.fault.is_some() {
                return Err("fixed-quantum audio callback delivery failed".into());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        if notice.drain()?.fault.is_some() || stream.callback_error().is_some() {
            return Err("native callbacks did not obey the configured quantum".into());
        }
        let sample = stream.sample_native_queue()?;
        if sample.frames_written_before > sample.frames_written_after
            || sample.pending_bounds().is_some_and(|bounds| bounds.minimum > bounds.maximum)
        {
            return Err("native output queue reported inconsistent bounded counters".into());
        }
        log::info!("LutinRS verified bracketed native AAudio queue counters");
        use lutin_android_bridge::audio::OutputDeviceStatus;
        let device = match stream.output_device_status()? {
            OutputDeviceStatus::SystemSelected(current) => current,
            _ => return Err("unrequested AAudio device selection was marked confirmed".into()),
        };
        stream.request_stop()?;
        stream.close()?;
        log::info!("LutinRS verified exact native fixed-size AAudio output callbacks");

        if let Some(current) = device {
            let selected = open_output_with_options::<i16>(
                stereo,
                AudioOutputOptions::new().with_required_output_device(current),
            );
            match selected {
                Ok(selected) => {
                    if selected.stream.output_device_status()? != OutputDeviceStatus::Confirmed(current)
                        || selected.stream.state()? != PlaybackState::Open
                    {
                        return Err("AAudio exact device check accepted an inconsistent output".into());
                    }
                    selected.stream.close()?;
                    log::info!("LutinRS verified exact AAudio output device while inactive");
                }
                Err(AudioError::OutputDeviceNotConfirmed) => {
                    log::info!("LutinRS AAudio refused an unconfirmed device before playback");
                }
                Err(error) => return Err(error.into()),
            }
        } else {
            log::info!("LutinRS AAudio default stream reported no concrete device ID");
        }
    }
    log::info!("LutinRS verified advancing native AAudio playback timestamp");
    verify_native_audio_render_gate()?;
    log::info!("LutinRS verified native AAudio silence output");
    Ok(())
}

fn verify_native_audio_render_gate() -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::audio::{
        AudioOutputOptions, AudioUsage, OpenedAudioOutput, OutputConfig,
        PlaybackStartOutcome, open_gated_output_with_options,
    };
    use std::time::{Duration, Instant};
    let (OpenedAudioOutput { mut producer, mut stream, .. }, mut gate) =
        open_gated_output_with_options::<i16>(
            OutputConfig { sample_rate_hz: 48_000, channels: 2, ring_frames: 256, usage: AudioUsage::Media },
            AudioOutputOptions::new(),
        )?;
    // Feed only silent application-owned samples. Gate statistics distinguish
    // suppression from normal render without needing playback/capture content.
    if gate.ready_for_new_pcm() || producer.push(&[0_i16; 64])? != 32 {
        return Err("gated AAudio unexpectedly started open or refused fixture PCM".into());
    }
    stream.request_start()?;
    if stream.wait_for_start(Duration::from_millis(750))? != PlaybackStartOutcome::Started {
        return Err("gated AAudio startup failed".into());
    }
    let wait = |test: &mut dyn FnMut() -> bool| {
        let deadline = Instant::now() + Duration::from_millis(700);
        while !test() {
            if Instant::now() >= deadline { return false; }
            std::thread::sleep(Duration::from_millis(2));
        }
        true
    };
    if !wait(&mut || gate.suppressed_frames() > 0 && producer.free_frames() == 256) {
        return Err("gated AAudio did not discard old queued PCM".into());
    }
    if !gate.resume() || !wait(&mut || gate.ready_for_new_pcm()) {
        return Err("AAudio gate did not observe its resume boundary".into());
    }
    let before = gate.suppressed_frames();
    if producer.push(&[0_i16; 64])? != 32 || !wait(&mut || producer.free_frames() == 256)
        || gate.suppressed_frames() != before
    {
        return Err("gated AAudio did not permit fresh PCM after the observed boundary".into());
    }
    if !gate.suspend() || !wait(&mut || gate.suppressed_frames() > before)
        || gate.ready_for_new_pcm()
    {
        return Err("gated AAudio callback did not return to deliberate silence".into());
    }
    gate.retire();
    if gate.resume() { return Err("retired AAudio gate was reopened".into()); }
    stream.close()?;
    log::info!("LutinRS verified native AAudio gate drains older PCM and prevents retired resume");
    Ok(())
}

fn verify_app_storage(
    env: &Env<'_>,
    app: &AndroidApp,
    activity: NonNull<c_void>,
) -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: app owns this live NativeActivity through the smoke check.
    let files = unsafe { env.app_files_dir(activity) }?;
    if app.internal_data_path().as_deref() != Some(files.as_path()) {
        return Err("app files directory differs from NativeActivity's own path".into());
    }
    // SAFETY: the same NativeActivity supplies the Context.
    let cache = unsafe { env.app_cache_dir(activity) }?;
    if cache == files {
        return Err("app cache directory must differ from files".into());
    }
    // SAFETY: the same live Context supplies all of these values.
    let (data, no_backup, code_cache, package) = unsafe {
        (
            env.app_data_dir(activity)?,
            env.app_no_backup_dir(activity)?,
            env.app_code_cache_dir(activity)?,
            env.app_package_name(activity)?,
        )
    };
    if package != APP_PACKAGE {
        return Err("Context package differs from demo manifest".into());
    }
    // Verify the real default Context layout, not a restriction in the library.
    let directories = [&files, &cache, &no_backup, &code_cache];
    for (i, &directory) in directories.iter().enumerate() {
        if !directory.starts_with(&data) || directory == &data || !directory.is_dir() {
            return Err("app-private directory is missing or outside data root".into());
        }
        if directories[..i].contains(&directory) {
            return Err("unexpected duplicate app-private directory".into());
        }
    }
    log::info!("LutinRS verified app context metadata");
    // Only the test demo writes a disposable, exclusively created probe.
    let probe = cache.join(format!(".lutinrs-smoke-{}", std::process::id()));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)?;
    drop(file);
    std::fs::remove_file(probe)?;
    if env.android_api_level()? >= 30 {
        use lutin_android_bridge::native::{AtomicFile, AtomicFileCommitError, DirectoryChangeFlags, NativeDirectoryWatch, open_published_app_file};
        use std::{ffi::OsStr, io::{Read, Write}};
        struct Clean(std::path::PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
        }
        let directory = cache.join(format!(".lutinrs-no-replace-{}", std::process::id()));
        std::fs::create_dir(&directory)?;
        let _cleanup = Clean(directory.clone());
        let owned = std::fs::File::open(&directory)?;
        let name = OsStr::new("native-winner");
        let mut watch = NativeDirectoryWatch::new(&owned)?;
        let mut directory_buffer = [0_u8; 4096];
        let mut first = AtomicFile::begin(&owned, name)?;
        let mut second = AtomicFile::begin(&owned, name)?;
        first.write_all(b"winner")?;
        second.write_all(b"loser")?;
        first.commit_if_absent()?;
        let published = watch.read_target_batch(name, &mut directory_buffer)?;
        if !published.needs_refresh() || published.rescan_required || published.directory_changed
            || !published.flags.is_some_and(|flags| flags.raw() & DirectoryChangeFlags::MOVED_TO != 0)
        {
            return Err("native target observer missed atomic publication".into());
        }

        if !matches!(second.commit_if_absent(), Err(AtomicFileCommitError::BeforePublish(e))
            if e.kind() == std::io::ErrorKind::AlreadyExists)
            || std::fs::read(directory.join(name))? != b"winner"
            || std::fs::read_dir(&directory)?.count() != 1
        {
            return Err("native no-replace publication lost its original entry".into());
        }
        let rejected = watch.read_target_batch(name, &mut directory_buffer)?;
        if rejected.needs_refresh() {
            return Err("failed publication unexpectedly invalidated the public entry".into());
        }
        let mut old = open_published_app_file(&owned, name)?;
        let mut next = AtomicFile::begin(&owned, name)?;
        next.write_all(b"fresh")?;
        next.commit()?;
        let mut new = open_published_app_file(&owned, name)?;
        let (mut old_bytes, mut new_bytes) = (Vec::new(), Vec::new());
        old.read_to_end(&mut old_bytes)?;
        new.read_to_end(&mut new_bytes)?;
        std::os::unix::fs::symlink(name, directory.join("linked"))?;
        if old_bytes != b"winner" || new_bytes != b"fresh"
            || open_published_app_file(&owned, OsStr::new("linked")).is_ok()
        {
            return Err("anchored app-private read followed a symlink or changed generations".into());
        }
        log::info!("LutinRS verified app-private snapshot keeps the original inode after publication");
        log::info!("LutinRS verified native target watch reports atomic publication only");
        log::info!("LutinRS verified native atomic no-replace app file publication");
    }
    log::info!("LutinRS verified app storage directories");
    Ok(())
}

fn verify_app_assets(
    env: &Env<'_>,
    activity: NonNull<c_void>,
    sealed_supported: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::{Read, Seek, SeekFrom};
    const FIXTURE: &[u8] = b"LutinRS packaged asset fixture\n";
    // SAFETY: this app owns the live NativeActivity Context.
    let manager = unsafe { env.app_assets(activity) }?;
    let mut asset = manager.open("lutinrs-smoke.txt")?;
    if asset.len()? != FIXTURE.len() as u64 || asset.is_empty()? {
        return Err("APK asset length mismatch".into());
    }
    let mut first = [0_u8; 7];
    asset.read_exact(&mut first)?;
    if first != FIXTURE[..7] || asset.seek(SeekFrom::Start(0))? != 0 {
        return Err("APK asset read/seek mismatch".into());
    }
    let mut bytes = Vec::new();
    asset.read_to_end(&mut bytes)?;
    if bytes != FIXTURE {
        return Err("APK asset contents differ from fixture".into());
    }
    let mut directory = manager.open_dir("")?;
    let first = directory.next_name().ok_or("APK asset directory was empty")?.to_owned();
    directory.rewind();
    if directory.next_name() != Some(first.as_c_str()) {
        return Err("native APK asset rewind changed the first file".into());
    }
    directory.rewind();
    let mut found = false;
    for _ in 0..128 {
        match directory.next_name() {
            Some(name) if name == c"lutinrs-smoke.txt" => {
                found = true;
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    if !found {
        return Err("borrowed APK asset directory entry missing fixture".into());
    }
    log::info!("LutinRS verified native borrowed APK asset names and rewind");
    // The cloud fixture packages the same known bytes twice, once compressed
    // and once uncompressed. The ordinary raw demo has only the original asset.
    if manager
        .open_dir("")?
        .any(|name| matches!(name.as_deref(), Ok("lutinrs-smoke-stored.bin")))
    {
        if asset.try_region()?.is_some() {
            return Err("compressed APK asset unexpectedly offered a descriptor".into());
        }
        let limit = FIXTURE.len() as u64;
        let original = asset.seek(SeekFrom::Start(3))?;
        let mut prefix = [0_u8; 5];
        asset.read_exact_at(1, &mut prefix)?;
        let mut unchanged = [0x88_u8];
        if prefix.as_slice() != &FIXTURE[1..6]
            || asset.read_exact_at(limit, &mut unchanged).err().map(|e| e.kind())
                != Some(std::io::ErrorKind::InvalidInput)
            || unchanged != [0x88]
        {
            return Err("bounded compressed APK read accepted an invalid range or returned wrong bytes".into());
        }
        asset.read_exact_at(limit, &mut [])?;
        if asset.stream_position()? != original {
            return Err("bounded compressed APK read did not restore the stream cursor".into());
        }
        log::info!("LutinRS verified bounded positional compressed APK read with preserved cursor");
        {
            use std::io::{ErrorKind, IoSliceMut};
            let mut two = [0xaa_u8; 2];
            let mut three = [0x55_u8; 3];
            let mut buffers = [IoSliceMut::new(&mut two), IoSliceMut::new(&mut []), IoSliceMut::new(&mut three)];
            if asset.read_exact_vectored_at(limit - 1, &mut buffers).err().map(|e| e.kind())
                != Some(ErrorKind::InvalidInput) || *buffers[0] != [0xaa; 2] || *buffers[2] != [0x55; 3]
            {
                return Err("compressed APK vectored read modified buffers for an out-of-bounds range".into());
            }
            asset.read_exact_vectored_at(1, &mut buffers)?;
            if *buffers[0] != FIXTURE[1..3] || *buffers[2] != FIXTURE[3..6]
                || asset.stream_position()? != original
            {
                return Err("compressed APK vectored read did not preserve order, bytes, or position".into());
            }
            asset.read_exact_vectored_at(limit, &mut [])?;
            log::info!("LutinRS verified compressed APK vectored positional read into caller slices");
        }
        if asset.borrow_buffer(limit - 1).err().map(|e| e.kind())
            != Some(std::io::ErrorKind::InvalidInput)
        {
            return Err("APK asset buffer ignored byte limit".into());
        }
        let compressed = asset.borrow_buffer(limit)?;
        if compressed.as_bytes() != FIXTURE || !compressed.is_allocated() {
            return Err("compressed APK asset did not expose allocated native bytes".into());
        }
        let mut stored = manager.open("lutinrs-smoke-stored.bin")?;
        let before = stored.seek(SeekFrom::Start(3))?;
        let view = stored.borrow_buffer(limit)?;
        if view.as_bytes() != FIXTURE {
            return Err("stored APK asset failed to expose whole native buffer".into());
        }
        let backing = if view.is_allocated() {
            "allocated"
        } else {
            "mapped"
        };
        if stored.stream_position()? != before {
            return Err("APK asset buffer did not preserve the stream position".into());
        }
        log::info!(
            "LutinRS verified bounded native APK buffer: compressed allocated, stored {backing}"
        );
        let mut region = {
            let region = stored
                .try_region()?
                .ok_or("stored APK asset has no descriptor")?;
            drop(stored);
            region
        };
        let mut tail = [0x55u8; 8];
        if region.len() != FIXTURE.len() as u64
            || region.read_at(region.len() - 3, &mut tail)? != 3
            || tail[..3] != FIXTURE[FIXTURE.len() - 3..]
            || tail[3..] != [0x55; 5]
            || region.stream_position()? != 0
            || region.seek(SeekFrom::End(1)).is_ok()
        {
            return Err("APK asset descriptor bounds mismatch".into());
        }
        let mut front = [0xa5_u8; 2];
        let mut back = [0xa5_u8; 6];
        let mut empty = [0_u8; 0];
        let got = region.read_vectored_at(region.len() - 5, &mut [
            std::io::IoSliceMut::new(&mut empty),
            std::io::IoSliceMut::new(&mut front),
            std::io::IoSliceMut::new(&mut back),
        ])?;
        if got != 5 || front != FIXTURE[FIXTURE.len() - 5..FIXTURE.len() - 3]
            || back[..3] != FIXTURE[FIXTURE.len() - 3..] || back[3..] != [0xa5; 3]
            || region.stream_position()? != 0
        {
            return Err("Android positional scatter leaked ZIP neighbors or changed cursor".into());
        }
        log::info!("LutinRS verified native asset scatter read stays inside its ZIP extent");
        region.seek(SeekFrom::Start(1))?;
        let view = region.subregion(region.len() - 6, 5)?;
        let mut nested = view.subregion(1, 3)?;
        if view.subregion(view.len(), 1).is_ok() || view.subregion(1, u64::MAX).is_ok()
            || !view.subregion(view.len(), 0)?.is_empty() || region.stream_position()? != 1
        {
            return Err("APK subregion escaped the parent or moved its cursor".into());
        }
        drop(view);
        nested.hint_read_ahead(0, 3)?;
        nested.hint_read_ahead(3, 0)?;
        if nested.hint_read_ahead(2, 2).is_ok() || nested.hint_read_ahead(1, u64::MAX).is_ok()
            || nested.stream_position()? != 0 || region.stream_position()? != 1
        {
            return Err("asset read-ahead escaped the nested window or changed its cursor".into());
        }
        log::info!("LutinRS verified native read-ahead hint on a bounded APK asset without moving its cursor");
        // SAFETY: this is a stored fixture in the immutable installed test APK.
        if unsafe { nested.map_read(2) }.is_ok() {
            return Err("asset mapping accepted an undersized budget".into());
        }
        {
            let mapped = unsafe { nested.map_read(3) }?;
            match mapped.prefault_readable() {
                Ok(()) => log::info!("LutinRS verified native prefault on a bounded APK asset window"),
                Err(error) if error.raw_os_error() == Some(22) =>
                    log::info!("LutinRS native APK asset prefault unsupported by this kernel"),
                Err(error) => return Err(error.into()),
            }
            if mapped.as_bytes() != &FIXTURE[FIXTURE.len() - 5..FIXTURE.len() - 2] {
                return Err("mapped asset window exposed adjacent APK bytes".into());
            }
        }
        let empty = nested.subregion(3, 0)?;
        let empty_view = unsafe { empty.map_read(0) }?;
        empty_view.prefault_readable()?;
        if !empty_view.as_bytes().is_empty() || nested.stream_position()? != 0 {
            return Err("mapping an asset changed its cursor or exposed bytes for an empty window".into());
        }
        log::info!("LutinRS verified read-only mapping of a bounded immutable APK asset window");
        let mut guarded = [0x77; 6];
        if nested.read(&mut guarded)? != 3
            || guarded[..3] != FIXTURE[FIXTURE.len() - 5..FIXTURE.len() - 2]
            || guarded[3..] != [0x77; 3] || nested.read(&mut guarded)? != 0
        {
            return Err("nested Android asset window read outside its exact range".into());
        }
        log::info!("LutinRS verified native nested APK asset windows bound reads and preserve parent cursor");
        // SAFETY: this is the live app-owned Activity's private cache.
        let cache = unsafe { env.app_cache_dir(activity) }?;
        verify_packaged_asset_stage(&cache, &mut nested, &FIXTURE[FIXTURE.len() - 5..FIXTURE.len() - 2])?;
        let mut deflated = manager.open_with_mode("lutinrs-smoke.txt", lutin_android_bridge::raw::android::AssetMode::Streaming)?;
        if deflated.try_region()?.is_some() {
            return Err("deflated APK stage fixture unexpectedly offered a descriptor".into());
        }
        let before_stage = deflated.seek(SeekFrom::Start(7))?;
        verify_asset_publication(&cache, &FIXTURE[1..5], |root, name, budget| {
            use lutin_android_bridge::native::{AtomicFile, StageSource};
            let source = StageSource::AssetStream { asset: &mut deflated, offset: 1, length: 4, max_bytes: budget };
            AtomicFile::begin_with(root, name, source, None)?
                .into_file()
                .ok_or_else(|| std::io::Error::other("uncancelled APK stream stage was discarded"))
        })?;
        if deflated.stream_position()? != before_stage {
            return Err("deflated APK stage did not restore the source cursor".into());
        }
        log::info!("LutinRS verified compressed APK stream staged and published only after commit");
        verify_cancelled_asset_publication(&cache, &mut deflated, &FIXTURE[1..5])?;
        region.rewind()?;
        let mut region_bytes = Vec::new();
        region.read_to_end(&mut region_bytes)?;
        if region_bytes != FIXTURE {
            return Err("APK asset descriptor bytes mismatch".into());
        }
        let api_level = env.android_api_level()?;
        if api_level >= 28 {
            verify_bundled_aac(sealed_supported, &manager)?;
        }
        if api_level >= 30 {
            verify_bundled_png(&manager)?;
        }
        log::info!("LutinRS verified bounded APK asset descriptor");
    }
    log::info!("LutinRS verified APK asset read, seek and directory");
    Ok(())
}

fn verify_packaged_asset_stage(
    cache: &std::path::Path,
    window: &mut lutin_android_bridge::raw::android::AssetRegion,
    expected: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Seek;
    let before = window.stream_position()?;
    if window.len() != expected.len() as u64 {
        return Err("stored APK fixture extent differs from expected bytes".into());
    }
    verify_asset_publication(cache, expected, |root, name, budget| {
        use lutin_android_bridge::native::{AtomicFile, StageSource};
        let source = StageSource::AssetRegion { region: window, max_bytes: budget };
        AtomicFile::begin_with(root, name, source, None)?
            .into_file()
            .ok_or_else(|| std::io::Error::other("uncancelled APK region stage was discarded"))
    })?;
    if window.stream_position()? != before {
        return Err("stored APK asset stage changed its source cursor".into());
    }
    log::info!("LutinRS verified exact APK asset window staged by native transfer and atomically published");
    use lutin_android_bridge::native::{AtomicFile, NativeEventCounter, StageSource, Staged};
    use std::{io, num::NonZeroU64};
    let region = |max_bytes| StageSource::AssetRegion { region: window, max_bytes };
    let mut cancellation = NativeEventCounter::new()?;
    let signal = NonZeroU64::new(5).ok_or("fixed cancellation count")?;
    let sender = cancellation.sender()?;
    verify_asset_publication(cache, expected, |root, name, budget| {
        if budget < window.len() {
            // Budget refusal must take precedence over a ready cancel.
            sender.notify(signal)?;
            let refused = AtomicFile::begin_with(root, name, region(budget), Some(&cancellation))
                .map(Staged::into_file);
            if cancellation.try_take()? != Some(signal) {
                return Err(io::Error::other("stored APK budget refusal drained cancellation"));
            }
            return refused.and(Err(io::Error::other("stored APK accepted short budget")));
        }
        sender.notify(signal)?;
        if AtomicFile::begin_with(root, name, region(budget), Some(&cancellation))?
            .into_file().is_some() || cancellation.try_take()? != Some(signal) {
            return Err(io::Error::other("stored APK cancel staged data or drained caller signal"));
        }
        AtomicFile::begin_with(root, name, region(budget), Some(&cancellation))?
            .into_file()
            .ok_or_else(|| io::Error::other("stored APK unexpectedly cancelled after signal was drained"))
    })?;
    if window.stream_position()? != before {
        return Err("stored APK cancellable stage changed its source cursor".into());
    }
    log::info!("LutinRS verified stored APK native transfer cancellation and explicit publication");
    Ok(())
}

fn verify_asset_publication(
    cache: &std::path::Path,
    expected: &[u8],
    mut stage: impl for<'directory> FnMut(
        &'directory std::fs::File, &std::ffi::OsStr, u64,
    ) -> std::io::Result<lutin_android_bridge::native::AtomicFile<'directory>>,
) -> Result<(), Box<dyn std::error::Error>> {
    use std::{ffi::OsStr, fs};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = cache.join(format!("lutinrs-apk-stage-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir(&folder)?;
    const ENTRY: &str = "selected";
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join(ENTRY));
            let _ = fs::remove_dir(&self.0);
        }
    }
    let _cleanup = Cleanup(folder.clone());
    let root = fs::File::open(&folder)?;
    let name = OsStr::new(ENTRY);
    let target = folder.join(name);
    let length = u64::try_from(expected.len())?;
    if !matches!(stage(&root, name, length - 1), Err(e) if e.kind() == std::io::ErrorKind::InvalidInput)
        || fs::read_dir(&folder)?.count() != 0
    {
        return Err("APK stage ignored its preflight byte budget".into());
    }
    fs::write(&target, b"previous generation")?;
    drop(stage(&root, name, length)?);
    if fs::read_dir(&folder)?.count() != 1 || fs::read(&target)? != b"previous generation" {
        return Err("aborted APK asset stage changed published content".into());
    }
    let staged = stage(&root, name, length)?;
    if fs::read(&target)? != b"previous generation" {
        return Err("APK asset stage changed published content before commit".into());
    }
    staged.commit()?;
    if fs::read(&target)? != expected {
        return Err("APK asset stage copied the wrong range".into());
    }
    Ok(())
}

fn verify_cancelled_asset_publication(
    cache: &std::path::Path,
    asset: &mut lutin_android_bridge::raw::android::AppAsset<'_>,
    expected: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    use lutin_android_bridge::native::{AtomicFile, NativeEventCounter, StageSource};
    use std::{ffi::OsStr, fs, io::Seek, num::NonZeroU64};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = cache.join(format!("lutinrs-asset-cancel-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir(&folder)?;
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let _cleanup = Cleanup(folder.clone());
    let directory = fs::File::open(&folder)?;
    let target = OsStr::new("selected");
    let before = asset.stream_position()?;
    let mut cancellation = NativeEventCounter::new()?;
    if cancellation.is_pending()? {
        return Err("fresh APK staging cancellation counter was already ready".into());
    }
    let signal = NonZeroU64::new(5).ok_or("fixed cancellation count")?;
    cancellation.sender()?.notify(signal)?;
    let length = u64::try_from(expected.len())?;
    let stream = StageSource::AssetStream { asset: &mut *asset, offset: 1, length, max_bytes: length };
    if AtomicFile::begin_with(&directory, target, stream, Some(&cancellation))?.into_file().is_some()
        || !cancellation.is_pending()? || cancellation.try_take()? != Some(signal)
        || cancellation.is_pending()? || asset.stream_position()? != before || fs::read_dir(&folder)?.count() != 0
    {
        return Err("cancelled APK staging changed its cursor, drained cancellation, or left a stage".into());
    }
    let stream = StageSource::AssetStream { asset: &mut *asset, offset: 1, length, max_bytes: length };
    let completed = AtomicFile::begin_with(&directory, target, stream, Some(&cancellation))?
        .into_file()
        .ok_or("uncancelled compressed stage was discarded")?;
    completed.commit()?;
    if fs::read(folder.join(target))? != expected || asset.stream_position()? != before {
        return Err("uncancelled APK staging did not preserve exact data and cursor".into());
    }
    log::info!("LutinRS verified cancellation preserves APK asset cursor and staged publication");
    Ok(())
}

fn verify_app_metadata(
    env: &Env<'_>,
    activity: NonNull<c_void>,
    cloud_launcher: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: current Activity is a live Context owned by the demo.
    let info = unsafe { env.app_info(activity) }?;
    if info.package_name != APP_PACKAGE
        || info.target_sdk != 35
        || info.version_code <= 0
        || info.version_name.as_deref().is_none_or(str::is_empty)
        || (cloud_launcher && (info.version_code != 1 || info.version_name.as_deref() != Some("1")))
    {
        return Err("own package metadata differs from demo manifest".into());
    }
    log::info!("LutinRS verified app version and target SDK");
    Ok(())
}

fn verify_app_resources(
    env: &Env<'_>,
    activity: NonNull<c_void>,
) -> Result<(), Box<dyn std::error::Error>> {
    // Use actual public framework resource IDs, not assumed numeric values.
    let ok = env.find_class(c"android/R$string")?.static_int(c"ok")?;
    let transparent = env
        .find_class(c"android/R$color")?
        .static_int(c"transparent")?;
    let icon_size = env
        .find_class(c"android/R$dimen")?
        .static_int(c"app_icon_size")?;
    // SAFETY: the demo owns this current Activity; APIs use its Context.
    if unsafe { env.app_string_resource(activity, ok) }?.is_empty()
        || unsafe { env.app_color_resource(activity, transparent) }? != 0
        || unsafe { env.app_dimension_pixels(activity, icon_size) }? <= 0
    {
        return Err("Android resource values differ from public framework fixtures".into());
    }
    // SAFETY: same live Context; use current resource metrics rather than
    // interpreting screen width as the Activity's actual window bounds.
    let metrics = unsafe { env.app_resource_metrics(activity) }?;
    let sp = unsafe { env.app_sp_to_px(activity, 12.0) }?;
    if !metrics.density.is_finite()
        || metrics.density <= 0.0
        || metrics.density_dpi <= 0
        || metrics.width_pixels <= 0
        || metrics.height_pixels <= 0
        || metrics.dp_to_px(10.0) <= 0.0
        || !sp.is_finite()
        || sp <= 0.0
    {
        return Err("Android resource display metrics are invalid".into());
    }
    // SAFETY: the same app-owned live Activity supplies its resource configuration.
    let config = unsafe { env.app_configuration(activity) }?;
    if config.language_tags.is_empty()
        || config.language_tags.iter().any(String::is_empty)
        || config.screen_width_dp <= 0
        || config.screen_height_dp <= 0
        || config.smallest_screen_width_dp <= 0
        || !config.font_scale.is_finite()
        || config.font_scale <= 0.0
    {
        return Err("invalid Android resource configuration".into());
    }
    // The locale and theme values themselves are deliberately not logged.
    log::info!("LutinRS verified resource configuration");
    log::info!("LutinRS verified resource metrics and SP conversion");
    log::info!("LutinRS verified Context resources");
    Ok(())
}

fn verify_app_preferences(
    env: &Env<'_>,
    activity: NonNull<c_void>,
) -> Result<(), Box<dyn std::error::Error>> {
    // This runs only in the controlled smoke, in a named disposable file,
    // never an existing user's preference file.
    // SAFETY: app owns this current Activity.
    let prefs = unsafe { env.app_preferences(activity, "lutinrs-smoke-preferences") }?;
    let keys = [
        "label",
        "count",
        "wide",
        "enabled",
        "abandoned",
        "ratio",
        "tags",
    ];
    let mut reset = prefs.edit()?;
    for key in keys {
        reset.remove(key)?;
    }
    if !reset.commit()? {
        return Err("could not reset isolated preference fixture".into());
    }
    if prefs.string("label", None)?.is_some()
        || prefs.int("count", -17)? != -17
        || !prefs.boolean("enabled", true)?
        || prefs.contains("wide")?
    {
        return Err("preference default mismatch".into());
    }
    let mut abandoned = prefs.edit()?;
    abandoned.put_int("abandoned", 7)?;
    drop(abandoned);
    if prefs.contains("abandoned")? {
        return Err("unapplied preference edit became visible".into());
    }
    let mut edit = prefs.edit()?;
    edit.put_string("label", "文字🦀")?;
    edit.put_int("count", -17)?;
    edit.put_long("wide", i64::MAX)?;
    edit.put_float("ratio", 0.75)?;
    edit.put_string_set("tags", &["🦀", "a", "a"])?;
    edit.put_boolean("enabled", false)?;
    edit.apply()?;
    // SAFETY: same app Context, same isolated fixture file.
    let reader = unsafe { env.app_preferences(activity, "lutinrs-smoke-preferences") }?;
    if reader.string("label", None)?.as_deref() != Some("文字🦀")
        || reader.int("count", 0)? != -17
        || reader.long("wide", 0)? != i64::MAX
        || reader.float("ratio", 0.0)? != 0.75
        || reader.string_set("tags", 2, 3)? != Some(vec!["a".into(), "🦀".into()])
        || reader.boolean("enabled", true)?
        || !reader.contains("enabled")?
    {
        return Err("applied preference values are not visible".into());
    }
    if reader.int("label", 0) != Err(lutin_android_bridge::raw::Error::PendingException)
        || !env.discard_pending_exception()?
    {
        return Err("preference wrong-type exception not preserved".into());
    }
    let mut cleanup = reader.edit()?;
    for key in keys {
        cleanup.remove(key)?;
    }
    // android_main runs on the native Activity worker, not the UI thread.
    if !cleanup.commit()? || reader.contains("label")? || reader.contains("enabled")? {
        return Err("isolated preference cleanup failed".into());
    }
    let mut clear = reader.edit()?;
    clear.put_string("clear-order-fixture", "keep")?;
    clear.clear()?;
    if !clear.commit()? || reader.string("clear-order-fixture", None)?.as_deref() != Some("keep") {
        return Err("preference clear ordering mismatch".into());
    }
    let mut cleanup = reader.edit()?;
    cleanup.remove("clear-order-fixture")?;
    if !cleanup.commit()? {
        return Err("isolated clear fixture cleanup failed".into());
    }
    log::info!("LutinRS verified app-private preferences");
    Ok(())
}

fn submit(app: &AndroidApp, receiver_sent: &mut bool) -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: NativeActivity owns the VM and the Activity. android_main joins
    // this self-check thread before it returns, and NativeActivity's onDestroy
    // waits for that return, so both stay live throughout this call.
    // with_attached_env supplies only this thread's env.
    let vm = unsafe { Vm::from_raw(app.vm_as_ptr()) }?;
    let activity = NonNull::new(app.activity_as_ptr()).ok_or("null NativeActivity reference")?;
    vm.with_attached_env(|env| {
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            // SAFETY: the current Activity is a live app-owned Java object.
            let cloud_launcher = unsafe { env.object_class_name(activity) }?
                == format!("{APP_PACKAGE}.CloudActivity");
            // A plain cloud Robo launch still exercises the resources,
            // preferences and retained-class diagnostics without Intent extras.
            let mut verify_retention = cloud_launcher;
            let mut verify_virtual_sensor = false;
            let mut simulate_missing_seals = false;
            // SAFETY: NativeActivity owns this live Activity reference.
            if let Some(intent) = unsafe { env.activity_intent(activity) }? {
                #[cfg(debug_assertions)]
                if intent.bool_extra("lutinrs-avc-bench", false)? {
                    video_bench::start();
                }
                if intent.int_extra("lutinrs-smoke-count", 0)? == -17
                    && intent.string_extra("lutinrs-smoke-text")?.as_deref()
                        == Some("callback-fixture")
                {
                    if intent.action()?.as_deref() != Some("dev.lutinrs.SMOKE")
                        || intent.data_string()?.as_deref() != Some("lutinrs-smoke://fixture")
                        || intent.mime_type()?.as_deref() != Some("text/plain")
                    {
                        return Err("Intent metadata differs from smoke launch".into());
                    }
                    if !intent.bool_extra("lutinrs-smoke-bool", false)?
                        || intent.bool_extra("lutinrs-smoke-false", true)?
                        || intent.long_extra("lutinrs-smoke-long", 0)? != -9_876_543_210_123
                        || !intent.has_extra("lutinrs-smoke-false")?
                        || intent.has_extra("lutinrs-smoke-absent")?
                        || intent.long_extra("lutinrs-smoke-absent", i64::MIN)? != i64::MIN
                    {
                        return Err("Intent primitive values differ from smoke launch".into());
                    }
                    log::info!("LutinRS verified Intent primitives");
                    log::info!("LutinRS verified Intent metadata");
                    log::info!("LutinRS verified Intent extras");
                    verify_retention = true;
                    verify_virtual_sensor =
                        intent.bool_extra("lutinrs-test-virtual-sensor", false)?;
                    simulate_missing_seals =
                        intent.bool_extra("lutinrs-test-no-strict-seals", false)?;
                    if simulate_missing_seals && !is_virtual_smoke_device() {
                        return Err("missing-seals fixture is restricted to emulators".into());
                    }
                }
            }
            // A cloud Robo launcher need not supply Intent extras. Run the
            // private-directory and package checks on every demo launch.
            verify_app_storage(env, app, activity)?;
            if verify_retention {
                if env.android_main_thread()?.is_some() {
                    return Err(
                        "native Activity worker unexpectedly has the Android main Looper".into(),
                    );
                }
                log::info!("LutinRS verified non-main worker");
                // SAFETY: the disposable demo has no INTERNET permission.
                // Passive self-check only, no OS consent dialog is requested.
                if unsafe { env.self_permission(activity, "android.permission.INTERNET") }?
                    != lutin_android_bridge::raw::android::PermissionState::Denied
                {
                    return Err("unexpected permission in the smoke APK".into());
                }
                log::info!("LutinRS verified passive self-permission query");
                // SAFETY: current Context owns these app-specific directory paths.
                // Do not enumerate, open or write files on external storage.
                let (files, cache, all_files, all_cache) = unsafe {
                    (
                        env.app_external_files_dir(activity)?,
                        env.app_external_cache_dir(activity)?,
                        env.app_external_files_dirs(activity)?,
                        env.app_external_cache_dirs(activity)?,
                    )
                };
                if files
                    .iter()
                    .chain(cache.iter())
                    .chain(all_files.iter().flatten())
                    .chain(all_cache.iter().flatten())
                    .any(|path| !path.is_absolute())
                {
                    return Err("Android returned a relative external app path".into());
                }
                log::info!("LutinRS verified app-specific external directories");
                // SAFETY: the same Activity is a live app-owned Context.
                let memory = unsafe { env.app_memory_info(activity) }?;
                if memory.total_bytes == 0 || memory.large_memory_class_mb < memory.memory_class_mb
                {
                    return Err("invalid Android memory sizing hints".into());
                }
                log::info!("LutinRS verified Android memory sizing");
                // SAFETY: live app-owned Context; read-only workload hints.
                let power = unsafe { env.app_power_info(activity) }?;
                log::info!("LutinRS thermal status {:?}", power.thermal_status);
                log::info!("LutinRS verified Android power sizing");
                // The disposable APK declares no ACCESS_NETWORK_STATE.
                // Only the permission-not-available branch is tested here.
                if unsafe { env.app_connectivity(activity) }?
                    != lutin_android_bridge::raw::android::ConnectivityState::PermissionUnavailable(
                        lutin_android_bridge::raw::android::PermissionState::Denied,
                    )
                {
                    return Err("unexpected network-state permission in smoke APK".into());
                }
                if env.android_api_level()? >= 30
                    && unsafe { env.app_default_network_link_mtu(activity) }?
                        != lutin_android_bridge::raw::android::AppDefaultNetworkLinkMtu::PermissionUnavailable(
                            lutin_android_bridge::raw::android::PermissionState::Denied,
                        )
                {
                    return Err("unexpected link MTU for a receiver without network-state permission".into());
                }
                log::info!("LutinRS verified unavailable network-state permission");
                // SAFETY: live Context, own application's locale override only.
                let _app_locales = unsafe { env.app_selected_locales(activity) }?;
                log::info!("LutinRS verified own app locale query");
                // Read-only color contrast from normal app Context.
                let contrast = unsafe { env.app_color_contrast(activity) }?;
                if !(-1.0..=1.0).contains(&contrast) {
                    return Err("app color contrast outside -1..=1".into());
                }
                log::info!("LutinRS verified app color contrast");
                // No timing claim: exercise all three distinct clock getters.
                use lutin_android_bridge::raw::android::AndroidClockSnapshot;
                let native_before = AndroidClockSnapshot::native()?;
                let first = env.android_clocks()?;
                let second = env.android_clocks()?;
                let native_after = AndroidClockSnapshot::native()?;
                if second.elapsed_realtime_nanos < first.elapsed_realtime_nanos
                    || second.uptime_millis < first.uptime_millis
                    || second.current_thread_cpu_millis < first.current_thread_cpu_millis
                {
                    return Err("Android monotonic clock regression".into());
                }
                if first.elapsed_realtime_nanos < native_before.elapsed_realtime_nanos
                    || second.elapsed_realtime_nanos > native_after.elapsed_realtime_nanos
                    || first.uptime_millis < native_before.uptime_millis
                    || second.uptime_millis > native_after.uptime_millis
                    || first.current_thread_cpu_millis < native_before.current_thread_cpu_millis
                    || second.current_thread_cpu_millis > native_after.current_thread_cpu_millis
                {
                    return Err("SDK fields disagreed with their same-thread native clock brackets".into());
                }
                log::info!("LutinRS verified all three Android clock values against native clock brackets");
                log::info!("LutinRS verified Android clock domains");
                // Query only current app display; mode refresh is not FPS.
                if let Some(display) = unsafe { env.app_display_info(activity) }? {
                    if !display.refresh_hz.is_finite()
                        || display.refresh_hz <= 0.0
                        || display.mode_width_pixels <= 0
                        || display.mode_height_pixels <= 0
                    {
                        return Err("invalid app display hints".into());
                    }
                } else if env.android_api_level()? >= 30 {
                    return Err("missing display on attached Activity".into());
                }
                log::info!("LutinRS verified own display mode");
                // Query coarse filesystem capacity of the app's own files dir.
                let capacity = unsafe {
                    env.app_storage_capacity(
                        activity,
                        lutin_android_bridge::raw::android::AppStorageArea::Files,
                    )
                }?
                .ok_or("missing app files capacity")?;
                if capacity.total_bytes == 0 || capacity.available_bytes > capacity.total_bytes {
                    return Err("invalid app filesystem capacity".into());
                }
                log::info!("LutinRS verified app storage capacity");
                if env.android_api_level()? >= 28 {
                    verify_native_audio_output(env.android_api_level()?)?;
                }
                if verify_virtual_sensor {
                    if !is_virtual_smoke_device() {
                        return Err("sensor fixture is restricted to virtual devices".into());
                    }
                    verify_virtual_motion_sensor(env, activity)?;
                }
                verify_native_looper()?;
                verify_app_fd_channel()?;
                verify_native_work_timing()?;
                verify_hardware_buffer()?;
                verify_hardware_buffer_channel(env.android_api_level()? >= 31)?;
                verify_native_shared_memory()?;
                let sealed_supported = if env.android_api_level()? >= 30 {
                    use lutin_android_bridge::native::{SealedAppMemory, SealedMemorySupport};
                    // Override only the disposable demo's input to this branch. The library
                    // always probes the actual kernel and never substitutes weaker seals.
                    let support = if simulate_missing_seals {
                        log::info!("LutinRS synthetic strict sealed memfd unavailability");
                        SealedMemorySupport::LibcUnavailable
                    } else {
                        SealedAppMemory::probe_support()?
                    };
                    match support {
                        SealedMemorySupport::Available => true,
                        unavailable => {
                            log::info!("LutinRS strict sealed memfd unavailable: {unavailable:?}");
                            false
                        }
                    }
                } else {
                    false
                };
                if sealed_supported {
                    verify_sealed_app_memory()?;
                }
                verify_native_egl()?;
                let completed_release_fence = verify_gpu_import()?;
                verify_owned_hardware_read(completed_release_fence.as_ref())?;
                verify_native_rgba_queue()?;
                verify_native_latest_queue()?;
                if env.android_api_level()? >= 34 {
                    verify_native_queue_color_tags()?;
                }
                if env.android_api_level()? >= 30 {
                    verify_native_image_decode(env.android_api_level()?)?;
                    verify_native_png_encode(sealed_supported)?;
                    verify_native_sampled_decode()?;
                    verify_native_srgb_decode()?;
                    if env.android_api_level()? >= 31 {
                        verify_native_animation_decode()?;
                    }
                }
                verify_native_adpf(env.android_api_level()?)?;
                verify_native_vulkan_queue()?;
                verify_native_vulkan_hardware_image()?;
                if env.android_api_level()? >= 29 {
                    verify_local_binder(sealed_supported)?;
                    verify_native_system_fonts()?;
                }
                let own_cache = unsafe { env.app_cache_dir(activity) }?;
                if lutin_android_bridge::native::mp4_explicit_track_end_supported() != (env.android_api_level()? >= 30) {
                    return Err("native MP4 explicit-duration gate differed from SDK_INT".into());
                }
                let mut decoders = avc_fixture::FixtureDecoders::default();
                if env.android_api_level()? >= 28 {
                    decoders = avc_fixture::verify_mp4(&own_cache, sealed_supported)?;
                    avc_fixture::verify_atomic_mux(&own_cache)?;
                }
                if env.android_api_level()? >= 30 {
                    verify_native_png_file(&own_cache)?;
                }
                if env.android_api_level()? >= 35 {
                    verify_native_allocation_commit(&own_cache)?;
                }
                verify_native_directory_watch(&own_cache)?;
                let codec_cache = if env.android_api_level()? >= 28 {
                    Some(own_cache)
                } else {
                    None
                };
                verify_native_codec(codec_cache)?;
                let pixels = decoders.pixels;
                avc_fixture::verify(completed_release_fence, decoders)?;
                avc_encode_fixture::verify(pixels)?;
                if env.android_api_level()? >= 29 || cfg!(target_pointer_width = "64") {
                    verify_native_frame_ticket(env.android_api_level()?, env.java_vm()?)?;
                }
                if env.android_api_level()? >= 34 {
                    // Local descriptor construction only. No account registration,
                    // permissions, network/media, or call operations.
                    let account = unsafe {
                        env.prepare_voip_account(activity, "lutinrs-smoke", "LutinRS smoke")
                    }?;
                    if !account.is_transactional()? {
                        return Err("VoIP transactional account capability missing".into());
                    }
                    log::info!("LutinRS verified local transactional VoIP account descriptor");
                    use lutin_android_bridge::telecom::CallDirection;
                    let attributes = account.prepare_audio_call(
                        CallDirection::Outgoing,
                        "fixture-peer@example.invalid",
                        "Synthetic app peer",
                        true,
                    )?;
                    let summary = attributes.summary()?;
                    if summary.direction != CallDirection::Outgoing
                        || !summary.audio_only
                        || !summary.can_hold
                    {
                        return Err("local VoIP call attributes mismatch".into());
                    }
                    log::info!("LutinRS verified local app VoIP attributes");
                    // This permission-free fixture must not attempt even
                    // the package lookup or report a service ready.
                    use lutin_android_bridge::raw::android::VoipBindingReadiness;
                    let binding_class = format!("{APP_PACKAGE}.MissingVoipBinding");
                    if unsafe { env.inspect_voip_binding_service(activity, &binding_class)? }
                        != VoipBindingReadiness::MissingOwnCallsPermission
                    {
                        return Err("unprivileged VoIP binding check did not fail closed".into());
                    }
                    log::info!("LutinRS verified unprivileged VoIP binding preflight denial");
                    verify_voip_handshake(&vm, env, activity)?;
                }
                {
                    // Only construct and inspect synthetic requests. Never open
                    // the system phone UI from the Android test fixture.
                    use lutin_android_bridge::raw::android::DialNumber;
                    let number = DialNumber::new("+12025550123")?;
                    let other = DialNumber::new("00123")?;
                    let empty = env.prepare_system_dialer(None)?;
                    let filled = env.prepare_system_dialer(Some(number))?;
                    if !empty.matches(None)?
                        || empty.matches(Some(number))?
                        || !filled.matches(Some(number))?
                        || filled.matches(Some(other))?
                        || filled.matches(None)?
                    {
                        return Err("framework dialer request did not match its input".into());
                    }
                    log::info!("LutinRS verified user-mediated dialer Intent without launching");
                }
                verify_app_assets(env, activity, sealed_supported)?;
                verify_app_metadata(env, activity, cloud_launcher)?;
                verify_app_resources(env, activity)?;
                verify_app_preferences(env, activity)?;
            }
            let native = binding::NativeBinding {
                method: RUN,
                function: NonNull::new(run as *mut c_void).ok_or("null callback pointer")?,
            };
            // SAFETY: android-activity supplies a live global Activity reference.
            let loader = unsafe { env.activity_class_loader(activity) }?;
            // SAFETY: build.rs uses the same spec, and run implements ()V and
            // no callbacks can outlive this app library.
            let class = if verify_retention {
                let parent = Some(loader.as_raw());
                // SAFETY: same trusted build output and live Activity loader.
                let retained = unsafe {
                    binding::bind_retained(&vm, env, parent, &CALLBACK_SPEC, DEX, &[native])
                }?;
                // SAFETY: parent is a live loader from this frame, and None
                // is a valid null parent that must not match the app loader.
                let first = unsafe { retained.local_for_parent(env, parent) }?
                    .ok_or("retained class rejected its actual parent")?;
                drop(first);
                if unsafe { retained.local_for_parent(env, None) }?.is_some() {
                    return Err("retained class accepted a different parent".into());
                }
                let local = unsafe { retained.local_for_parent(env, parent) }?
                    .ok_or("retained class could not be reused")?;
                retained.close()?;
                log::info!("LutinRS verified parent-checked retained binding");
                local
            } else {
                // SAFETY: same trusted declaration and live Activity loader.
                unsafe {
                    binding::bind_embedded(
                        env,
                        Some(loader.as_raw()),
                        &CALLBACK_SPEC,
                        DEX,
                        &[native],
                    )
                }?
            };
            let class = if verify_retention {
                let retained = vm.keep_class(&class)?;
                drop(class);
                let result = std::thread::scope(|scope| {
                    scope
                        .spawn(|| {
                            vm.with_attached_env(|worker| {
                                let local = retained.local(worker)?;
                                // SAFETY: generated stateless Runnable can be allocated and
                                // dropped on this worker without submitting a callback.
                                let _instance = unsafe { local.alloc_instance() }?;
                                Ok::<(), lutin_android_bridge::raw::Error>(())
                            })
                        })
                        .join()
                });
                result.map_err(|_| "retained class worker panicked")???;
                let local = retained.local(env)?;
                retained.close()?;
                log::info!("LutinRS verified retained class across attachments");
                local
            } else {
                class
            };
            // SAFETY: our generated Runnable has no fields or constructor invariants.
            let runnable = unsafe { class.alloc_instance() }?;
            // Only the generated test launcher has this non-exported
            // receiver. The ordinary NativeActivity starter never sends it.
            // SAFETY: the same live Activity is a Context for this app.
            if !*receiver_sent && cloud_launcher {
                // SAFETY: explicit fixed class in this app's package.
                let mut intent =
                    unsafe { env.app_intent(activity, &format!("{APP_PACKAGE}.CloudReceiver")) }?;
                intent.set_action("dev.lutinrs.SMOKE_RECEIVER")?;
                intent.put_string("lutinrs-receiver-text", "fixture")?;
                intent.put_int("lutinrs-receiver-int", -17)?;
                intent.put_long("lutinrs-receiver-long", i64::MIN)?;
                intent.put_boolean("lutinrs-receiver-bool", true)?;
                intent.put_float("lutinrs-receiver-float", -2.25)?;
                intent.put_double("lutinrs-receiver-double", 0.125)?;
                intent.put_byte_array("lutinrs-receiver-bytes", &[0, 127, 128, 255])?;
                intent.put_int_array("lutinrs-receiver-ints", &[i32::MIN, i32::MAX])?;
                intent.put_long_array("lutinrs-receiver-longs", &[i64::MIN, i64::MAX])?;
                intent.put_string_array(
                    "lutinrs-receiver-strings",
                    &[Some("🦀"), None, Some("字")],
                )?;
                unsafe { intent.send_broadcast(activity) }?;
                *receiver_sent = true;
            }
            // SAFETY: receiver is a live NativeActivity; the instance implements Runnable.
            unsafe { env.activity_run_on_ui_thread(activity, &runnable) }?;
            Ok(())
        })();
        if result.is_err() {
            // This native activity worker has no Java caller to receive the
            // error. Consume it here so a future Resume can retry.
            env.discard_pending_exception()?;
        }
        result
    })?
}

fn emit_native_trace_fixture() {
    use lutin_android_bridge::native::{
        begin_native_async_trace, native_trace_counter, native_trace_enabled, with_native_trace,
    };
    if !native_trace_enabled() {
        return;
    }
    if let Ok(worker) = std::thread::Builder::new()
        .name("lutin-trace".into())
        .spawn(|| {
            let value = with_native_trace(c"lutinrs-fixture-outer", || {
                with_native_trace(c"lutinrs-fixture-inner", || std::hint::black_box(42))
            });
            if value == 42 {
                log::info!("LutinRS emitted native trace fixture");
                let label = c"lutinrs-fixture-async";
                if let (Some(first), Some(second)) =
                    (begin_native_async_trace(label), begin_native_async_trace(label))
                {
                    if !native_trace_counter(c"lutinrs-fixture-count", -4_294_967_297) {
                        return;
                    }
                    if let Ok(finisher) = std::thread::Builder::new()
                        .name("lutin-trace-end".into())
                        .spawn(move || {
                            drop(first);
                            drop(second);
                            log::info!("LutinRS finished async native traces");
                        })
                    {
                        let _ = finisher.join();
                    }
                }
            }
        })
    {
        let _ = worker.join();
    }
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("lutinrs-demo")
            .with_max_level(log::LevelFilter::Info),
    );
    emit_native_trace_fixture();
    static NEXT_INSTANCE: AtomicUsize = AtomicUsize::new(1);
    // Only a diagnostic identity, not an Activity reference or synchronization primitive.
    let instance = NEXT_INSTANCE.fetch_add(1, Ordering::Relaxed);
    log::info!("LutinRS activity instance {instance} created");
    let mut done = false;
    let mut submitted = false;
    let mut receiver_sent = false;
    let mut window_verified = false;
    // The self-check takes seconds (GPU fences, codecs, sensor batches). The
    // NativeActivity glue blocks Java's UI thread in onPause, onStop and
    // window teardown until this loop handles the command, so the check runs
    // on its own thread and this loop stays free for lifecycle events.
    let mut check: Option<SelfCheck> = None;
    while !done {
        app.poll_events(None, |event| match event {
            PollEvent::Main(MainEvent::InitWindow { .. }) if !window_verified => {
                match verify_native_window(&app) {
                    Ok(()) => window_verified = true,
                    Err(error) => log::error!("Native window fixture failed: {error:?}"),
                }
            }
            PollEvent::Main(MainEvent::Resume { .. }) => {
                if let Some(running) = check.take() {
                    if running.is_finished() {
                        running.finish(&mut submitted, &mut receiver_sent);
                    } else {
                        check = Some(running);
                    }
                }
                if submitted {
                    log::info!("LutinRS activity instance {instance} resumed without resubmission");
                } else if check.is_some() {
                    log::info!("LutinRS activity instance {instance} resumed while its self-check runs");
                } else {
                    check = SelfCheck::start(&app, receiver_sent);
                }
            }
            PollEvent::Main(MainEvent::Pause) => {
                log::info!("LutinRS activity instance {instance} paused");
            }
            PollEvent::Main(MainEvent::Destroy) => {
                log::info!("LutinRS activity instance {instance} destroyed");
                done = true;
            }
            _ => {}
        });
        // The worker wakes this loop when it ends; collect its result.
        if check.as_ref().is_some_and(SelfCheck::is_finished) {
            if let Some(finished) = check.take() {
                finished.finish(&mut submitted, &mut receiver_sent);
            }
        }
    }
    // The Activity global reference used by the worker belongs to
    // NativeActivity, whose onDestroy waits for android_main to return.
    // Joining here keeps that reference live until the check has ended.
    if let Some(running) = check.take() {
        running.finish(&mut submitted, &mut receiver_sent);
    }
}

/// One `submit` run on a dedicated thread. It reports whether the callback
/// was submitted and whether the one-shot receiver Intent was already sent.
struct SelfCheck {
    worker: std::thread::JoinHandle<(bool, bool)>,
    /// Set just before the worker wakes the loop, so the wake-up is never
    /// missed while the thread is still exiting; join then waits only for that.
    ended: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl SelfCheck {
    fn start(app: &AndroidApp, receiver_sent: bool) -> Option<Self> {
        let worker_app = app.clone();
        let waker = app.create_waker();
        let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_ended = ended.clone();
        let spawned = std::thread::Builder::new()
            .name("lutin-self-check".into())
            .spawn(move || {
                let mut sent = receiver_sent;
                let submitted = match submit(&worker_app, &mut sent) {
                    Ok(()) => true,
                    Err(error) => {
                        log::error!("Could not submit bridge callback: {error:?}");
                        false
                    }
                };
                worker_ended.store(true, Ordering::Release);
                waker.wake();
                (submitted, sent)
            });
        match spawned {
            Ok(worker) => Some(Self { worker, ended }),
            Err(error) => {
                log::error!("Could not submit bridge callback: self-check thread: {error}");
                None
            }
        }
    }

    fn is_finished(&self) -> bool {
        self.ended.load(Ordering::Acquire) || self.worker.is_finished()
    }

    /// Wait for the worker. A failed run leaves `submitted` false so that
    /// a later Resume retries, exactly as the synchronous check did.
    fn finish(self, submitted: &mut bool, receiver_sent: &mut bool) {
        match self.worker.join() {
            Ok((done, sent)) => {
                *submitted |= done;
                *receiver_sent |= sent;
            }
            Err(_) => log::error!("Could not submit bridge callback: self-check thread panicked"),
        }
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyNativeWorkerSleep(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{TimerClock, TimerDeadline};
    match std::thread::spawn(|| -> Result<(), i32> {
        for clock in [TimerClock::Monotonic, TimerClock::BootTime] {
            let deadline = TimerDeadline::after(clock, std::time::Duration::from_millis(2)).map_err(|_| 1)?;
            deadline.sleep_on_current_thread().map_err(|_| 2)?;
            if clock.now().map_err(|_| 3)? < deadline.elapsed_timestamp() { return Err(4); }
            deadline.sleep_on_current_thread().map_err(|_| 5)?;
        }
        Ok(())
    }).join() {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => 6,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyNativeCadence(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    use lutin_android_bridge::native::{TimerCadence, TimerClock, TimerDeadline};
    use std::time::Duration;
    let check = || -> Result<(), i32> {
        let first = TimerDeadline::at(TimerClock::BootTime, Duration::from_nanos(10)).map_err(|_| 1)?;
        let observed = TimerDeadline::at(TimerClock::BootTime, Duration::new(1_000_000, 9)).map_err(|_| 2)?;
        let mut cadence = TimerCadence::new(first, Duration::from_nanos(10)).map_err(|_| 3)?;
        let result = cadence.advance_after(observed).map_err(|_| 4)?;
        if result.elapsed_deadlines != 100_000_000_000_000
            || result.next.elapsed_timestamp() != Duration::new(1_000_000, 10)
        {
            return Err(5);
        }
        let wrong = TimerDeadline::at(TimerClock::Monotonic, Duration::new(2_000_000, 0)).map_err(|_| 6)?;
        if cadence.advance_after(wrong).is_ok() || cadence.next_deadline() != result.next {
            return Err(7);
        }
        Ok(())
    };
    check().err().unwrap_or(0)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyFloatBitsRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 901 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 902 };
    let mut read = [-77.0_f32; 2];
    if unsafe { env.float_array_region_into(wrong, 0, &mut read) } != Err(Error::UnexpectedJavaType("float[]"))
        || unsafe { env.float_array_region_from(wrong, 0, &[9.0]) } != Err(Error::UnexpectedJavaType("float[]"))
        || unsafe { env.float_array_region_into(values, 3, &mut read) } != Err(Error::ArrayTooLarge)
        || read != [-77.0; 2]
    {
        return 903;
    }
    if unsafe { env.float_array_region_into(values, 1, &mut read) }.is_err()
        || read.map(f32::to_bits) != [0x8000_0000, 0x7fc0_1234]
    {
        return 904;
    }
    let input = [f32::from_bits(1), f32::from_bits(0x7fc0_5678)];
    if unsafe { env.float_array_region_from(values, 3, &input) } != Err(Error::ArrayTooLarge)
        || unsafe { env.float_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.float_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.float_array_region_from(values, 1, &input) }.is_err()
    {
        return 905;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyDoubleBitsRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 901 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 902 };
    let mut read = [-77.0_f64; 2];
    if unsafe { env.double_array_region_into(wrong, 0, &mut read) } != Err(Error::UnexpectedJavaType("double[]"))
        || unsafe { env.double_array_region_from(wrong, 0, &[9.0]) } != Err(Error::UnexpectedJavaType("double[]"))
        || unsafe { env.double_array_region_into(values, 3, &mut read) } != Err(Error::ArrayTooLarge)
        || read != [-77.0; 2]
    {
        return 903;
    }
    if unsafe { env.double_array_region_into(values, 1, &mut read) }.is_err()
        || read.map(f64::to_bits) != [0x8000_0000_0000_0000, 0x7ff8_0000_0000_1234]
    {
        return 904;
    }
    let input = [f64::from_bits(1), f64::from_bits(0x7ff8_0000_0000_5678)];
    if unsafe { env.double_array_region_from(values, 3, &input) } != Err(Error::ArrayTooLarge)
        || unsafe { env.double_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.double_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.double_array_region_from(values, 1, &input) }.is_err()
    {
        return 905;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyBooleanArrayRegion(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 921 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 922 };
    let mut read = [0x55_u8; 2];
    if unsafe { env.boolean_array_region_into(wrong, 0, &mut read) } != Err(Error::UnexpectedJavaType("boolean[]"))
        || unsafe { env.boolean_array_region_from(wrong, 0, &[1]) } != Err(Error::UnexpectedJavaType("boolean[]"))
        || unsafe { env.boolean_array_region_into(values, 3, &mut read) } != Err(Error::ArrayTooLarge)
        || read != [0x55; 2]
    {
        return 923;
    }
    if unsafe { env.boolean_array_region_into(values, 1, &mut read) }.is_err() || read != [0, 1] {
        return 924;
    }
    if unsafe { env.boolean_array_region_from(values, 1, &[1, 2]) } != Err(Error::InvalidBooleanArrayValue)
        || unsafe { env.boolean_array_region_into(values, 1, &mut read) }.is_err() || read != [0, 1]
    {
        return 925;
    }
    if unsafe { env.boolean_array_region_from(values, 3, &[1, 1]) } != Err(Error::ArrayTooLarge)
        || unsafe { env.boolean_array_region_from(values, 4, &[]) }.is_err()
        || unsafe { env.boolean_array_region_into(values, 4, &mut []) }.is_err()
        || unsafe { env.boolean_array_region_from(values, 1, &[1, 0]) }.is_err()
    {
        return 926;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_notificationLedgerAction(
    ptr: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    stage: i32,
    small_icon: i32,
) -> i32 {
    use lutin_android_bridge::raw::android::{
        NotificationImportance, NotificationUpdateAlert, TextNotification, TextNotificationPresentation,
    };
    const EXPANDED: &str = "Synthetic expanded notification\n第二行 ✓";
    const ID: i32 = 0x4c52_0135;
    const CHANNEL: &str = "lutinrs.ci.ledger";
    // SAFETY: JNI verification runs on main with its own disposable app Context.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Ok(Some(main)) = env.android_main_thread() else { return -2 };
    let Some(context) = NonNull::new(context) else { return -3 };
    if stage == 3 {
        return if unsafe { main.cancel_notification(context, ID) }.is_ok() { 0 } else { 3 };
    }
    if stage == 1 && unsafe {
        main.ensure_notification_channel(context, CHANNEL, "Disposable test", NotificationImportance::Min)
    }.is_err() { return 4; }
    if stage == 8 {
        let id = ID + 2;
        let Ok(mut target) = (unsafe {
            env.app_intent(context, "dev.lutinrs.runnable.CloudPermissionActivity")
        }) else {
            return -9;
        };
        if target.put_int("lutinrs.ci.warm_route", 0x1234).is_err() {
            return -10;
        }
        let spec = TextNotification {
            id, channel_id: CHANNEL, small_icon, title: "LutinRS CI tap",
            text: "synthetic warm route",
        };
        let Some(request) = core::num::NonZeroI32::new(id) else { return 8 };
        return if unsafe {
            main.post_text_notification_with_activity_tap(context, spec, request, &target)
        } == Ok(true) { 0 } else { 8 };
    }
    if (4..=6).contains(&stage) {
        let id = if stage == 5 { ID + 1 } else { ID };
        let text = match stage {
            4 => "synthetic tap first",
            5 => "synthetic tap other",
            _ => "synthetic tap replacement",
        };
        let Ok(mut target) = (unsafe { env.app_intent(context, "dev.lutinrs.runnable.AudioFocusFixtureActivity") }) else {
            return -5;
        };
        if target.put_int("lutinrs.ci.synthetic", stage).is_err() { return -6; }
        let spec = TextNotification { id, channel_id: CHANNEL, small_icon, title: "LutinRS CI tap", text };
        let Some(request) = core::num::NonZeroI32::new(id) else { return 6 };
        let posted = if stage == 6 {
            unsafe { main.post_text_notification_with_activity_tap_and_presentation(
                context, spec, request, &target,
                TextNotificationPresentation::new(NotificationUpdateAlert::OnlyAlertOnce, Some(EXPANDED)),
            ) }
        } else {
            unsafe { main.post_text_notification_with_activity_tap(context, spec, request, &target) }
        };
        return if posted == Ok(true) {
            0
        } else {
            6
        };
    }
    let text = match stage {
        0 => "synthetic denied",
        1 => "synthetic first",
        2 => "synthetic replacement",
        7 => "synthetic default refresh",
        _ => return -4,
    };
    let spec = TextNotification { id: ID, channel_id: CHANNEL, small_icon, title: "LutinRS CI", text };
    let posted = if stage == 0 || stage == 2 {
        unsafe { main.post_text_notification_with_presentation(
            context, spec, TextNotificationPresentation::new(NotificationUpdateAlert::OnlyAlertOnce, Some(EXPANDED)),
        ) }
    } else {
        unsafe { main.post_text_notification(context, spec) }
    };
    if posted == Ok(stage != 0) { 0 } else { 5 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkPrivateShareProvider(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::PrivateShareProvider;
    // SAFETY: dedicated disposable emulator supplies its own live Activity.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Some(activity) = NonNull::new(activity) else { return -2 };
    for (index, (authority, expected)) in [
        ("dev.lutinrs.runnable.fixture.clipboard", PrivateShareProvider::PathScopedGrants),
        ("dev.lutinrs.runnable.fixture.save", PrivateShareProvider::GrantsNotDeclared),
        ("dev.lutinrs.runnable.fixture.absent", PrivateShareProvider::Unavailable),
        ("dev.external.unrelated", PrivateShareProvider::Unavailable),
    ].into_iter().enumerate() {
        let observed = match unsafe { env.private_share_provider(activity, authority) } {
            Ok(value) if value == expected => continue,
            Ok(PrivateShareProvider::Unavailable) => 1,
            Ok(PrivateShareProvider::Disabled) => 2,
            Ok(PrivateShareProvider::Exported) => 3,
            Ok(PrivateShareProvider::GrantsNotDeclared) => 4,
            Ok(PrivateShareProvider::PathScopedGrants) => 5,
            Ok(PrivateShareProvider::Ready) => 6,
            Err(_) => 9,
        };
        return ((index + 1) as i32) * 10 + observed;
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkPrivateSharePath(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::PrivateSharePath;
    // SAFETY: actual JNI frame for own disposable emulator fixture.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Some(activity) = NonNull::new(activity) else { return -2 };
    for (index, (uri, expected)) in [
        ("content://dev.lutinrs.runnable.fixture.clipboard/one-synthetic-uri", PrivateSharePath::ManifestAllowsPath),
        ("content://dev.lutinrs.runnable.fixture.clipboard/%6fne-synthetic-uri", PrivateSharePath::ManifestAllowsPath),
        ("content://dev.lutinrs.runnable.fixture.clipboard/one-synthetic-uri-neighbor", PrivateSharePath::NotInDeclaredGrantPaths),
        ("content://dev.lutinrs.runnable.fixture.save/synthetic", PrivateSharePath::Unavailable),
        ("content://dev.lutinrs.runnable.fixture.clipboard/one-synthetic-uri?variant", PrivateSharePath::Unavailable),
    ].into_iter().enumerate() {
        if unsafe { env.private_share_path(activity, uri) } != Ok(expected) { return index as i32 + 1; }
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkOwnAttachmentChooser(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    eligible: u8,
) -> i32 {
    // SAFETY: this is the disposable test Activity's foreground JNI frame.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Ok(Some(main)) = env.android_main_thread() else { return -2 };
    let Some(activity) = NonNull::new(activity) else { return -3 };
    let uri = if eligible == 0 {
        "content://dev.lutinrs.runnable.fixture.clipboard/one-synthetic-uri-neighbor"
    } else {
        "content://dev.lutinrs.runnable.fixture.clipboard/%6fne-synthetic-uri"
    };
    if unsafe { main.show_private_attachment_sharesheet(activity, uri, "image/png") } == Ok(eligible != 0) {
        0
    } else {
        1
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_inspectIncomingImageClip(
    ptr: *mut c_void,
    _: *mut c_void,
    intent: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::IncomingImageClipResult::*;
    // SAFETY: actual JNI frame with disposable synthetic send Intent.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Some(intent) = NonNull::new(intent) else { return -2 };
    let Ok(intent) = (unsafe { env.borrow_intent(intent) }) else { return -3 };
    match intent.incoming_image_clip() {
        Ok(NotImageShare) => 0,
        Ok(ExplicitStreamPresent) => 1,
        Ok(MissingClip) => 2,
        Ok(MalformedClip) => 3,
        Ok(OverBudget) => 4,
        Ok(Images(batch)) if batch.mime_type == "image/*" && batch.content_uris == [
            "content://fixture.shared/one", "content://fixture.shared/two", "content://fixture.shared/one",
        ] => 5,
        _ => -4,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_inspectIncomingImageShares(
    ptr: *mut c_void,
    _: *mut c_void,
    intent: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::IncomingImageSharesResult::*;
    // SAFETY: fixture sends its own synthetic Intent handle in this JNI frame.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Some(intent) = NonNull::new(intent) else { return -2 };
    let Ok(intent) = (unsafe { env.borrow_intent(intent) }) else { return -3 };
    match intent.incoming_image_shares() {
        Ok(NotImageSendMultiple) => 0,
        Ok(MissingStream) => 2,
        Ok(MalformedStream) => 3,
        Ok(OverBudget) => 4,
        Ok(Images(batch)) if batch.mime_type == "image/*" && batch.content_uris == [
            "content://fixture.shared/one", "content://fixture.shared/two", "content://fixture.shared/one",
        ] => 5,
        _ => -4,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkBoundedIntentCaption(
    ptr: *mut c_void,
    _: *mut c_void,
    intent: *mut c_void,
    units: i32,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    // SAFETY: actual JNI frame with the disposable test's live Intent.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Some(intent) = NonNull::new(intent) else { return -2 };
    let Ok(intent) = (unsafe { env.borrow_intent(intent) }) else { return -3 };
    // A negative Java bound must not wrap into a huge limit.
    let Ok(units) = usize::try_from(units) else { return -5 };
    match intent.string_extra_bounded("android.intent.extra.TEXT", units) {
        Ok(None) => 0,
        Ok(Some(value)) if value.is_empty() => 1,
        Err(Error::StringTooLong) => 2,
        Ok(Some(value)) if value == "图🦀" => 3,
        _ => -4,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_inspectIncomingImageShare(
    ptr: *mut c_void,
    _: *mut c_void,
    intent: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::android::IncomingImageShareResult::*;
    // SAFETY: the disposable AVD passes its own synthetic Intent in this frame.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Some(intent) = NonNull::new(intent) else { return -2 };
    let Ok(intent) = (unsafe { env.borrow_intent(intent) }) else { return -3 };
    match intent.incoming_image_share() {
        Ok(NotImageSend) => 0,
        Ok(MissingStream) => 2,
        Ok(MalformedStream) => 3,
        Ok(OverBudget) => 4,
        Ok(Image(image))
            if image.mime_type == "image/png" && image.content_uri == "content://fixture.shared/%F0%9F%A6%80" => 5,
        _ => -4,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_copySensitiveClipboardFixture(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    sensitive: u8,
) -> i32 {
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context)) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else { return 2 };
    let result = if sensitive != 0 {
        unsafe { main.copy_plain_text_with_sensitive_hint(context, "lutinrs disposable clipboard metadata", "A界🦀") }
    } else {
        unsafe { main.copy_plain_text(context, "lutinrs disposable clipboard metadata", "A界🦀") }
    };
    if result.is_ok() { 0 } else { 3 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkBoundedPlainPaste(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    scenario: i32,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let (Ok(env), Some(context)) = (unsafe { Env::from_raw(raw) }, NonNull::new(context)) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else { return 2 };
    match scenario {
        0 => {
            let normal = unsafe { main.paste_plain_text(context) };
            let bounded = unsafe { main.paste_plain_text_bounded(context, 4) };
            let short = unsafe { main.paste_plain_text_bounded(context, 3) };
            if normal.as_ref().ok().and_then(|value| value.as_deref()) != Some("A界🦀")
                || bounded != normal
                || short != Err(Error::StringTooLong)
            { return 3; }
        }
        1 => {
            if unsafe { main.paste_plain_text_bounded(context, 0) } != Ok(None)
                || unsafe { main.paste_plain_text(context) } != Ok(None)
            { return 4; }
        }
        2 => {
            let bounded = unsafe { main.paste_plain_text_bounded(context, 0) };
            if bounded.as_ref().ok().and_then(|value| value.as_deref()) != Some("") { return 5; }
        }
        _ => return 6,
    }
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_checkImagePasteUri(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    previous_time: i64,
) -> i32 {
    use lutin_android_bridge::raw::android::{ClipboardImageOffer, ClipboardImagePaste};
    // SAFETY: the dedicated disposable emulator passes its own foreground Activity.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -1 };
    let Ok(Some(main)) = env.android_main_thread() else { return -2 };
    let Some(activity) = NonNull::new(activity) else { return -3 };
    let offer = (previous_time > 0).then_some(ClipboardImageOffer {
        copied_at_unix_millis: Some(previous_time),
    });
    match unsafe { main.paste_image_content_uri(activity, offer) } {
        Ok(ClipboardImagePaste::Unavailable) => 0,
        Ok(ClipboardImagePaste::ChangedSinceOffer) => 1,
        Ok(ClipboardImagePaste::ContentUri(value)) => {
            if value == "content://dev.lutinrs.runnable.fixture.clipboard/one-synthetic-uri" { 2 } else { -5 }
        }
        Err(_) => -6,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_readClipboardImageOffer(
    ptr: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
) -> i64 {
    // SAFETY: the dedicated disposable emulator passes its own live foreground Activity.
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return -2 };
    let Ok(Some(main)) = env.android_main_thread() else { return -3 };
    let Some(activity) = NonNull::new(activity) else { return -4 };
    match unsafe { main.clipboard_image_offer(activity) } {
        Ok(Some(offer)) => offer.copied_at_unix_millis.unwrap_or(0),
        Ok(None) => -1,
        Err(_) => -5,
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyLocalIntArray(
    ptr: *mut c_void, _: *mut c_void, values: *mut c_void, wrong: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(ptr) }) else { return 931 };
    let (Some(values), Some(wrong)) = (NonNull::new(values), NonNull::new(wrong)) else { return 932 };
    if !matches!(unsafe { env.local_int_array(wrong) }, Err(Error::UnexpectedJavaType("int[]"))) {
        return 933;
    }
    let Ok(mut array) = (unsafe { env.local_int_array(values) }) else { return 934 };
    if array.len() != 4 || array.is_empty() { return 935; }
    let mut first = [-77; 2];
    if array.read_region(usize::MAX, &mut first) != Err(Error::ArrayTooLarge)
        || array.write_region(3, &[0, 0]) != Err(Error::ArrayTooLarge)
        || first != [-77; 2]
        || array.read_region(1, &mut first).is_err()
        || first != [-8, 17]
    {
        return 936;
    }
    if array.write_region(1, &[i32::MIN + 5]).is_err()
        || array.write_region(2, &[0x7000_0009]).is_err()
        || array.read_region(1, &mut first).is_err()
        || array.read_region(4, &mut []).is_err()
        || array.write_region(4, &[]).is_err()
        || first != [i32::MIN + 5, 0x7000_0009]
    {
        return 937;
    }
    0
}
