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
