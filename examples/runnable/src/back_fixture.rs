//! Disposable API 35 own Activity Back acceptance, not normal demo navigation.
use core::{ffi::c_void, ptr::NonNull, sync::atomic::{AtomicI32, Ordering}};
use std::{cell::RefCell, sync::OnceLock};
use lutin_android_bridge::raw::{android::{AppBackError, AppBackRegistration}, Env, Vm, VmGlobalClass};

static VM: OnceLock<Vm<'static>> = OnceLock::new();
// The fixture has one app class loader and one process-wide ART VM. Only
// the stateless callback class is cached; no Activity/window is retained.
static LISTENER_CLASS: OnceLock<VmGlobalClass<'static, 'static>> = OnceLock::new();
static CLASS_BINDINGS: AtomicI32 = AtomicI32::new(0);
static DELIVERIES: AtomicI32 = AtomicI32::new(0);
thread_local! {
    static REGISTRATION: RefCell<Option<AppBackRegistration<'static, 'static>>> =
        const { RefCell::new(None) };
    static BACK_READER: RefCell<Option<lutin_android_bridge::raw::android::AppBackEventReader<'static, 'static>>> =
        const { RefCell::new(None) };
}

unsafe extern "system" fn on_back(raw: *mut c_void, receiver: *mut c_void) {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return };
    let Ok(Some(main)) = env.android_main_thread() else { return };
    let Some(receiver) = NonNull::new(receiver) else { return };
    REGISTRATION.with(|slot| {
        if let Ok(slot) = slot.try_borrow() {
            if slot.as_ref().is_some_and(|guard| unsafe { guard.accepts(&main, receiver) }.unwrap_or(false)) {
                DELIVERIES.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_installOwnBack(
    raw: *mut c_void,
    _: *mut c_void,
    activity: *mut c_void,
    loader: *mut c_void,
) -> i32 {
    prepare_back_fixture(raw, activity, loader, true)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_prepareDormantBack(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void, loader: *mut c_void,
) -> i32 {
    prepare_back_fixture(raw, activity, loader, false)
}

fn prepare_back_fixture(
    raw: *mut c_void, activity: *mut c_void, loader: *mut c_void, activate: bool,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Ok(Some(main)) = env.android_main_thread() else { return 2 };
    let (Some(activity), Some(loader)) = (NonNull::new(activity), NonNull::new(loader)) else { return 3 };
    let Ok(vm) = env.java_vm() else { return 4 };
    // SAFETY: this Android instrumentation process owns one ART VM for
    // the entire process lifetime. No fixture destroys or replaces it.
    let Ok(stable) = (unsafe { Vm::from_raw(vm.as_raw()) }) else { return 5 };
    let owner = VM.get_or_init(|| stable);
    // All initialization is confined to the Android main thread, so a
    // second Activity can reuse the already initialized global.
    if LISTENER_CLASS.get().is_none() {
        let Ok(Some(local)) = (unsafe {
            env.bind_app_back_listener_class(
                Some(loader), "Ldev/lutinrs/runnable/OwnBackListener;",
                include_bytes!(concat!(env!("OUT_DIR"), "/app-back-listener.dex")), on_back,
            )
        }) else { return 6 };
        let Ok(global) = owner.keep_class(&local) else { return 11 };
        if LISTENER_CLASS.set(global).is_err() {
            return 12;
        }
        CLASS_BINDINGS.fetch_add(1, Ordering::Release);
    }
    let Some(global) = LISTENER_CLASS.get() else { return 13 };
    let Ok(class) = global.local(&env) else { return 14 };
    REGISTRATION.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else { return 7 };
        if slot.is_some() {
            return 8;
        }
        let Ok(Some(mut registration)) = (unsafe { main.prepare_app_back(owner, activity, &class) })
        else { return 9 };
        if activate && registration.activate(&main).is_err() {
            return 10;
        }
        *slot = Some(registration);
        0
    })
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_activateRetiredBack(
    raw: *mut c_void, _: *mut c_void,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Ok(Some(main)) = env.android_main_thread() else { return 2 };
    let Some(mut guard) = REGISTRATION.with(|slot| slot.try_borrow_mut().ok()?.take()) else { return 3 };
    let retired = guard.activate(&main) == Err(AppBackError::WindowRetired);
    let closed = guard.close(&main).is_ok();
    if retired && closed { 0 } else { 4 }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_uninstallOwnBack(
    raw: *mut c_void, _: *mut c_void,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Ok(Some(main)) = env.android_main_thread() else { return 2 };
    REGISTRATION.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else { return 3 };
        let Some(guard) = slot.as_mut() else { return 0 };
        if guard.close(&main).is_err() {
            return 4;
        }
        *slot = None;
        0
    })
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_dropOwnBackWithPending(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Ok(Some(main)) = env.android_main_thread() else { return 2 };
    let Some(activity) = NonNull::new(activity) else { return 3 };
    let Some(guard) = REGISTRATION.with(|slot| slot.try_borrow_mut().ok()?.take()) else { return 4 };
    let pending = unsafe { main.set_activity_title(activity, "lutinrs-back-drop-fixture") };
    drop(guard);
    if matches!(pending, Err(Error::PendingException)) && env.exception_pending().unwrap_or(false) {
        0 // the unchanged pending object is what really returns to Java
    } else {
        5
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_ownBackClassBindings(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    CLASS_BINDINGS.load(Ordering::Acquire)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_ownBackDeliveries(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    DELIVERIES.load(Ordering::Acquire)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_verifyActivityWindowSnapshot(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void, sdk: i32,
) -> i32 {
    use lutin_android_bridge::raw::Error;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Ok(Some(main)) = env.android_main_thread() else { return 2 };
    let Some(activity) = NonNull::new(activity) else { return 3 };
    let Ok(reader) = main.activity_window_reader() else { return 6 };
    let first = unsafe { reader.snapshot(activity) };
    let second = unsafe { reader.snapshot(activity) };
    if first != second {
        return 7;
    }
    match second {
        Err(Error::UnexpectedJavaType("Activity")) if sdk == -1 => 0,
        Ok(state) => {
            let bits = i32::from(state.window_focused)
                | (i32::from(state.finishing) << 1)
                | (i32::from(state.destroyed) << 2)
                | (i32::from(state.in_multi_window) << 3)
                | (i32::from(state.in_picture_in_picture) << 4);
            if bits == sdk { 0 } else { 4 }
        }
        _ => 5,
    }
}

unsafe fn read_fixture_back_event(
    main: &lutin_android_bridge::raw::android::MainThread<'_, '_>, event: NonNull<c_void>,
) -> Result<lutin_android_bridge::raw::android::AppBackEventSnapshot, lutin_android_bridge::raw::android::AppBackEventError> {
    BACK_READER.with(|reader| {
        let reader = reader.borrow();
        let reader = reader.as_ref().ok_or(lutin_android_bridge::raw::Error::NullResult("fixture Back reader"))?;
        // SAFETY: forwards the caller's real frame-local BackEvent.
        unsafe { reader.read(main, event) }
    })
}

const PREDICTIVE_NAME: &str = "Ldev/lutinrs/runnable/OwnPredictiveBackListener;";
static PREDICTIVE_CLASS: OnceLock<VmGlobalClass<'static, 'static>> = OnceLock::new();
static PREDICTIVE_PHASES: AtomicI32 = AtomicI32::new(0);
static GESTURE_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static GESTURE_START: AtomicI32 = AtomicI32::new(0);
static GESTURE_PROGRESS: AtomicI32 = AtomicI32::new(0);
static GESTURE_CANCEL: AtomicI32 = AtomicI32::new(0);

fn gesture_receiver(
    main: &lutin_android_bridge::raw::android::MainThread<'_, '_>, receiver: *mut c_void,
) -> bool {
    let Some(receiver) = NonNull::new(receiver) else { return false; };
    REGISTRATION.with(|slot| {
        slot.try_borrow().ok().is_some_and(|slot| slot.as_ref().is_some_and(|guard| {
            // SAFETY: this is the live JNI callback receiver.
            unsafe { guard.accepts(main, receiver) }.unwrap_or(false)
        }))
    })
}

unsafe extern "system" fn back_started(raw: *mut c_void, receiver: *mut c_void, event: *mut c_void) {
    use lutin_android_bridge::raw::android::{AppBackEventSnapshot, BackSwipeEdge};
    let (Ok(env), Some(event)) = (unsafe { Env::from_raw(raw) }, NonNull::new(event)) else { return; };
    let Ok(Some(main)) = env.android_main_thread() else { return; };
    if GESTURE_ACTIVE.load(Ordering::Relaxed) {
        if gesture_receiver(&main, receiver)
            && matches!(unsafe { read_fixture_back_event(&main, event) },
                Ok(AppBackEventSnapshot { touch: Some(_), edge: BackSwipeEdge::Left, .. }))
        {
            GESTURE_START.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }
    let expected = AppBackEventSnapshot {
        touch: Some([-3.5, 87.0]), progress: 0.0, edge: BackSwipeEdge::Left,
    };
    if unsafe { read_fixture_back_event(&main, event) } == Ok(expected)
        && unsafe { main.back_event_snapshot(event) } == Ok(Some(expected))
    {
        PREDICTIVE_PHASES.fetch_or(1, Ordering::Relaxed);
    }
}

unsafe extern "system" fn back_progressed(raw: *mut c_void, receiver: *mut c_void, event: *mut c_void) {
    use lutin_android_bridge::raw::android::{AppBackEventError, AppBackEventSnapshot, BackSwipeEdge};
    let (Ok(env), Some(event)) = (unsafe { Env::from_raw(raw) }, NonNull::new(event)) else { return; };
    let Ok(Some(main)) = env.android_main_thread() else { return; };
    if GESTURE_ACTIVE.load(Ordering::Relaxed) {
        if gesture_receiver(&main, receiver)
            && matches!(unsafe { read_fixture_back_event(&main, event) },
                Ok(AppBackEventSnapshot { touch: Some(_), edge: BackSwipeEdge::Left, progress }) if progress > 0.01)
        {
            GESTURE_PROGRESS.fetch_add(1, Ordering::Relaxed);
        }
        return;
    }
    let bit = match unsafe { read_fixture_back_event(&main, event) } {
        Ok(AppBackEventSnapshot {
            touch: Some([44.25, 10.0]), progress: 0.625, edge: BackSwipeEdge::Right,
        }) => 2,
        Ok(AppBackEventSnapshot { touch: None, progress: 1.0, edge: BackSwipeEdge::Left }) => 4,
        Err(AppBackEventError::InvalidProgress) => 8,
        _ => 0,
    };
    PREDICTIVE_PHASES.fetch_or(bit, Ordering::Relaxed);
}

unsafe extern "system" fn back_cancelled(raw: *mut c_void, receiver: *mut c_void) {
    if GESTURE_ACTIVE.load(Ordering::Relaxed) {
        let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return; };
        let Ok(Some(main)) = env.android_main_thread() else { return; };
        if gesture_receiver(&main, receiver) { GESTURE_CANCEL.fetch_add(1, Ordering::Relaxed); }
        return;
    }
    PREDICTIVE_PHASES.fetch_or(16, Ordering::Relaxed);
}

unsafe extern "system" fn predictive_invoked(raw: *mut c_void, receiver: *mut c_void) {
    PREDICTIVE_PHASES.fetch_or(32, Ordering::Relaxed);
    // SAFETY: forwards the exact JNI callback frame to the already checked
    // registration gate. The unregistered synthetic instance is ignored.
    unsafe { on_back(raw, receiver) };
}

fn predictive_class<'env, 'thread>(
    env: &'env Env<'thread>, loader: NonNull<c_void>,
) -> Option<lutin_android_bridge::raw::LocalClass<'env, 'thread>> {
    use lutin_android_bridge::AppBackAnimationCallbacks;
    let current = env.java_vm().ok()?;
    // SAFETY: the Android test process has one live ART VM for its lifetime.
    let stable = unsafe { Vm::from_raw(current.as_raw()) }.ok()?;
    let vm = VM.get_or_init(|| stable);
    if vm.as_raw() != current.as_raw() { return None; }
    if PREDICTIVE_CLASS.get().is_none() {
        let local = unsafe { env.bind_app_back_animation_class(
            Some(loader), PREDICTIVE_NAME,
            include_bytes!(concat!(env!("OUT_DIR"), "/app-back-animation.dex")),
            AppBackAnimationCallbacks { started: back_started, progressed: back_progressed,
                cancelled: back_cancelled, invoked: predictive_invoked },
        ) }.ok()??;
        PREDICTIVE_CLASS.set(vm.keep_class(&local).ok()?).ok()?;
    }
    PREDICTIVE_CLASS.get()?.local(env).ok()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_makeSyntheticPredictiveBack(
    raw: *mut c_void, _: *mut c_void, loader: *mut c_void,
) -> *mut c_void {
    let (Ok(env), Some(loader)) = (unsafe { Env::from_raw(raw) }, NonNull::new(loader))
        else { return core::ptr::null_mut(); };
    let Ok(Some(main)) = env.android_main_thread() else { return core::ptr::null_mut(); };
    let Some(class) = predictive_class(&env, loader) else { return core::ptr::null_mut(); };
    let Some(vm) = VM.get() else { return core::ptr::null_mut(); };
    let Ok(Some(reader)) = main.prepare_back_event_reader(vm) else { return core::ptr::null_mut(); };
    BACK_READER.with(|slot| *slot.borrow_mut() = Some(reader));
    PREDICTIVE_PHASES.store(0, Ordering::Relaxed);
    unsafe { class.alloc_instance() }.ok()
        .map_or(core::ptr::null_mut(), lutin_android_bridge::raw::LocalInstance::into_raw)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_predictiveBackPhases(
    _: *mut c_void, _: *mut c_void,
) -> i32 {
    PREDICTIVE_PHASES.load(Ordering::Relaxed)
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_installPredictiveBack(
    raw: *mut c_void, _: *mut c_void, activity: *mut c_void, loader: *mut c_void,
) -> i32 {
    let (Ok(env), Some(activity), Some(loader)) = (
        unsafe { Env::from_raw(raw) }, NonNull::new(activity), NonNull::new(loader),
    ) else { return 1; };
    let Ok(Some(main)) = env.android_main_thread() else { return 2; };
    let Some(class) = predictive_class(&env, loader) else { return 3; };
    let Some(vm) = VM.get() else { return 4; };
    REGISTRATION.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else { return 5; };
        if slot.is_some() { return 6; }
        let Ok(Some(mut sub)) = (unsafe { main.prepare_app_back(vm, activity, &class) }) else { return 7; };
        if sub.activate(&main).is_err() { return 8; }
        *slot = Some(sub);
        0
    })
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_setPredictiveGestureFixture(
    _: *mut c_void, _: *mut c_void, active: u8,
) {
    if active != 0 {
        GESTURE_START.store(0, Ordering::Relaxed);
        GESTURE_PROGRESS.store(0, Ordering::Relaxed);
        GESTURE_CANCEL.store(0, Ordering::Relaxed);
    }
    GESTURE_ACTIVE.store(active != 0, Ordering::Relaxed);
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_predictiveGestureObservation(
    _: *mut c_void, _: *mut c_void, phase: i32,
) -> i32 {
    match phase {
        1 => GESTURE_START.load(Ordering::Relaxed),
        2 => GESTURE_PROGRESS.load(Ordering::Relaxed),
        3 => GESTURE_CANCEL.load(Ordering::Relaxed),
        _ => -1,
    }
}
