use lutin_android_bridge::{
    native::{LocalBinderError, SealedAppMemory, SealedMemorySupport},
    raw::{
        android::{PrivateServiceSession, PrivateServiceSessionError},
        Env, Vm,
    },
    service_binding::{PrivateServiceBindingId, PrivateServiceBindingState, PrivateServiceEvent},
};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::NonNull,
    rc::Rc,
    sync::{
        atomic::{AtomicU32, Ordering},
        OnceLock,
    },
};

#[path = "fd_batch_fixture.rs"]
mod fd_batch_fixture;
#[path = "notification_policy_fixture.rs"]
mod notification_policy_fixture;
#[path = "clock_offset_fixture.rs"]
mod clock_offset_fixture;
#[path = "periodic_timer_fixture.rs"]
mod periodic_timer_fixture;
#[path = "stage_cancel_fixture.rs"]
mod stage_cancel_fixture;
#[path = "gpu_cancel_fixture.rs"]
mod gpu_cancel_fixture;

#[path = "../private_service_spec.rs"]
mod private_service_spec;
const PRIVATE_CONNECTION_DEX: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/private-service-connection.dex"));

static GENERATED_SERVICE_BINDS: AtomicU32 = AtomicU32::new(0);
static GENERATED_SERVICE_UNBINDS: AtomicU32 = AtomicU32::new(0);
static GENERATED_SERVICE_REBINDS: AtomicU32 = AtomicU32::new(0);

#[no_mangle]
extern "system" fn Java_dev_lutinrs_bindingprobe_RustPrivateService_onBind(
    raw: *mut c_void,
    service: *mut c_void,
    _: *mut c_void,
) -> *mut c_void {
    use lutin_android_bridge::native::AppLocalBinder;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
        return ptr_null();
    };
    let Some(service) = NonNull::new(service) else {
        return ptr_null();
    };
    // The fixture exports only its own process-local Rust Binder. The
    // handler has no operations beyond this synthetic scalar echo.
    let Ok(binder) = AppLocalBinder::builder(|operation, value| {
        if operation == 7 {
            Ok(value.wrapping_add(11))
        } else {
            Err(std::num::NonZeroI32::new(-23).expect("nonzero fixture code"))
        }
    })
    .with_sealed_reply_handler(4, |operation, request| {
        let rejection = std::num::NonZeroI32::new(-24).expect("fixture status");
        if operation != 9 {
            return Err(rejection);
        }
        let source = request.map().map_err(|_| rejection)?;
        if source.bytes() != [7, 0, 0xff, 2] {
            return Err(rejection);
        }
        SealedAppMemory::try_generate(c"lutinrs-service-reply", source.bytes().len(), |target| {
            for (dest, item) in target.iter_mut().zip(source.bytes().iter().rev()) {
                *dest = *item;
            }
            Ok::<_, std::io::Error>(target.len())
        })
        .map_err(|_| rejection)
    })
    .and_then(|builder| builder.build()) else {
        return ptr_null();
    };
    let Ok(java) = (unsafe { env.return_private_service_binder(service, &binder) }) else {
        return ptr_null();
    };
    GENERATED_SERVICE_BINDS.fetch_add(1, Ordering::Relaxed);
    // Return a local ref to this JNI frame; the Java Binder owns its result.
    java.into_raw()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_bindingprobe_RustPrivateService_onUnbind(
    raw: *mut c_void,
    service: *mut c_void,
    intent: *mut c_void,
) -> u8 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 0 };
    if !service.is_null()
        && !intent.is_null()
        && matches!(env.android_main_thread(), Ok(Some(_)))
    {
        GENERATED_SERVICE_UNBINDS.fetch_add(1, Ordering::Relaxed);
    }
    // The fixture only binds; do not ask Android for a rebind callback.
    0
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_bindingprobe_RustPrivateService_onRebind(
    _: *mut c_void,
    _: *mut c_void,
    _: *mut c_void,
) {
    GENERATED_SERVICE_REBINDS.fetch_add(1, Ordering::Relaxed);
}

#[path = "audio_output_fixture.rs"]
mod audio_output_fixture;

static FIXTURE_VM: OnceLock<Vm<'static>> = OnceLock::new();
// Receipt state is independent of the ordinary scalar and unbind checks.
enum SealedServiceReceipt {
    NotRun,
    Unavailable,
    Reply(SealedAppMemory),
    Verified,
}

thread_local! {
    static ACTIVE: RefCell<Option<Rc<PrivateServiceSession<'static, 'static>>>> = const { RefCell::new(None) };
    static GENERATED_ID: Cell<Option<PrivateServiceBindingId>> = const { Cell::new(None) };
    static GENERATED_SAW_BINDER: Cell<bool> = const { Cell::new(false) };
    static GENERATED_SERVICE_BASELINE: Cell<u32> = const { Cell::new(0) };
    static GENERATED_UNBIND_BASELINE: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    static GENERATED_SEALED_RECEIPT: RefCell<SealedServiceReceipt> = const { RefCell::new(SealedServiceReceipt::NotRun) };
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_beginPrivateService(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    connection: *mut c_void,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    let (Some(context), Some(connection)) = (NonNull::new(context), NonNull::new(connection))
    else {
        return 3;
    };
    let Ok(vm) = env.java_vm() else { return 4 };
    // SAFETY: the probe VM is the live Android instrumentation process VM.
    // The static never calls DestroyJavaVM; the main-thread session is
    // explicitly retired before the instrumentation reports completion.
    let vm: Vm<'static> = unsafe { core::mem::transmute(vm) };
    let fixture_vm = FIXTURE_VM.get_or_init(|| vm);
    let Ok(session) = (unsafe {
        main.prepare_private_service_session(
            fixture_vm,
            context,
            "dev.lutinrs.bindingprobe.InertPrivateService",
            connection,
        )
    }) else {
        return 5;
    };
    let session = Rc::new(session);
    if !ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_some() {
            return false;
        }
        *slot = Some(Rc::clone(&session));
        true
    }) {
        return 6;
    }
    if matches!(session.submit(&main), Ok(true)) {
        0
    } else {
        7
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_recordPrivateService(
    raw: *mut c_void,
    _: *mut c_void,
    connection: *mut c_void,
    component: *mut c_void,
    binder: *mut c_void,
    event: i32,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    let (Some(connection), Some(component)) = (NonNull::new(connection), NonNull::new(component))
    else {
        return 3;
    };
    let event = match event {
        1 => PrivateServiceEvent::Connected,
        2 => PrivateServiceEvent::Disconnected,
        3 => PrivateServiceEvent::NullBinding,
        4 => PrivateServiceEvent::BindingDied,
        _ => return 4,
    };
    let Some(session) = ACTIVE.with(|slot| slot.borrow().clone()) else {
        return 5;
    };
    if matches!(
        unsafe { session.observe(&main, connection, component, event, NonNull::new(binder)) },
        Ok(true)
    ) {
        0
    } else {
        6
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_finishPrivateService(
    raw: *mut c_void,
    _: *mut c_void,
    connection: *mut c_void,
    component: *mut c_void,
    binder: *mut c_void,
    require_connected: u8,
) -> i32 {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
        return 1;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 2;
    };
    let Some(session) = ACTIVE.with(|slot| slot.borrow_mut().take()) else {
        return if require_connected == 0 { 0 } else { 3 };
    };
    let previous = session.state();
    let exact_binder = binder;
    let current = session.with_connected_binder(&main, |value| {
        let (Some(from_session), Some(delivered)) =
            (NonNull::new(value.as_raw()), NonNull::new(exact_binder))
        else {
            return false;
        };
        // SAFETY: both are live references from this app's main callback.
        matches!(
            unsafe { env.is_same_object(from_session, delivered) },
            Ok(true)
        )
    });
    probe_stage(c"before native Binder conversion");
    let exact_native = session.with_connected_native_binder(&main, |native| {
        probe_stage(c"inside scoped native Binder before Java projection");
        let Ok(roundtrip) = native.java_local() else {
            return false;
        };
        let (Some(projected), Some(delivered)) =
            (NonNull::new(roundtrip.as_raw()), NonNull::new(exact_binder))
        else {
            return false;
        };
        probe_stage(c"after Java Binder projection");
        // SAFETY: JNI references are both live app-local Binder identities.
        native.is_alive()
            && matches!(
                native.call_app_local_scalar(7, 1),
                Err(lutin_android_bridge::native::LocalBinderError::UnexpectedEndpointClass)
            )
            && matches!(
                unsafe { env.is_same_object(projected, delivered) },
                Ok(true)
            )
    });
    probe_stage(c"returned from scoped native Binder conversion");
    if session.unbind(&main).is_err() || session.state() != PrivateServiceBindingState::Closed {
        return 4;
    }
    if require_connected == 0 {
        return 0;
    }
    if previous != PrivateServiceBindingState::Connected
        || !matches!(current, Ok(Some(true)))
        || !matches!(exact_native, Ok(Some(true)))
        || !matches!(
            session.with_connected_native_binder(&main, |_| ()),
            Ok(None)
        )
        || !matches!(session.with_connected_binder(&main, |_| ()), Ok(None))
        || !matches!(
            session.unbind(&main),
            Err(PrivateServiceSessionError::UnbindNotPending)
        )
    {
        return 5;
    }
    let (Some(connection), Some(component), Some(binder)) = (
        NonNull::new(connection),
        NonNull::new(component),
        NonNull::new(binder),
    ) else {
        return 6;
    };
    // Synthetic replay of the prior callback after a real Android unbind.
    if matches!(
        unsafe {
            session.observe(
                &main,
                connection,
                component,
                PrivateServiceEvent::Connected,
                Some(binder),
            )
        },
        Ok(false)
    ) && session.state() == PrivateServiceBindingState::Closed
    {
        0
    } else {
        7
    }
}

unsafe extern "system" fn generated_connected(
    env: *mut c_void,
    receiver: *mut c_void,
    component: *mut c_void,
    binder: *mut c_void,
) {
    let status = Java_dev_lutinrs_runnable_TelecomBindingProbe_recordPrivateService(
        env,
        ptr_null(),
        receiver,
        component,
        binder,
        1,
    );
    if status == 0 {
        GENERATED_SAW_BINDER.with(|seen| seen.set(true));
    }
}
unsafe extern "system" fn generated_disconnected(
    env: *mut c_void,
    receiver: *mut c_void,
    component: *mut c_void,
) {
    let _ = Java_dev_lutinrs_runnable_TelecomBindingProbe_recordPrivateService(
        env,
        ptr_null(),
        receiver,
        component,
        ptr_null(),
        2,
    );
}
unsafe extern "system" fn generated_null(
    env: *mut c_void,
    receiver: *mut c_void,
    component: *mut c_void,
) {
    let _ = Java_dev_lutinrs_runnable_TelecomBindingProbe_recordPrivateService(
        env,
        ptr_null(),
        receiver,
        component,
        ptr_null(),
        3,
    );
}
unsafe extern "system" fn generated_died(
    env: *mut c_void,
    receiver: *mut c_void,
    component: *mut c_void,
) {
    let _ = Java_dev_lutinrs_runnable_TelecomBindingProbe_recordPrivateService(
        env,
        ptr_null(),
        receiver,
        component,
        ptr_null(),
        4,
    );
}

fn ptr_null() -> *mut c_void {
    core::ptr::null_mut()
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_generatedPrivateServiceStep(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    parent: *mut c_void,
    step: i32,
    service_kind: i32,
) -> i32 {
    use lutin_android_bridge::PrivateServiceConnectionCallbacks;
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else {
        return 4;
    };
    let Ok(Some(main)) = env.android_main_thread() else {
        return 5;
    };
    if !matches!(service_kind, 0..=2) {
        return 18;
    }
    if step == 4 && service_kind == 2 {
        return GENERATED_SEALED_RECEIPT.with(|slot| match &*slot.borrow() {
            SealedServiceReceipt::Verified => 0,
            SealedServiceReceipt::Unavailable => 1,
            _ => 2,
        });
    }
    if step == 3 && service_kind == 2 {
        let (unbind, rebind) = GENERATED_UNBIND_BASELINE.with(Cell::get);
        if GENERATED_SERVICE_REBINDS.load(Ordering::Relaxed) != rebind {
            return 2;
        }
        return match GENERATED_SERVICE_UNBINDS
            .load(Ordering::Relaxed)
            .checked_sub(unbind)
        {
            Some(1) => 0,
            Some(0) => 1,
            _ => 2,
        };
    }
    let expect_null = service_kind == 1;
    // Poll and release are separate main-thread calls. The instrumentation
    // thread never blocks the delivery thread waiting for the callback.
    if step == 1 {
        if expect_null && GENERATED_SAW_BINDER.with(Cell::get) {
            return 3;
        }
        let Some(session) = ACTIVE.with(|slot| slot.borrow().clone()) else {
            return 2;
        };
        let binder_is_present = session.with_connected_binder(&main, |_| ());
        if service_kind == 2 && session.state() == PrivateServiceBindingState::Connected {
            let baseline = GENERATED_SERVICE_BASELINE.with(Cell::get);
            if GENERATED_SERVICE_BINDS
                .load(Ordering::Relaxed)
                .checked_sub(baseline)
                != Some(1)
                || !matches!(
                    session.with_connected_native_binder(&main, |binder| {
                        if !binder.is_alive()
                            || !matches!(binder.call_app_local_scalar(7, 31), Ok(42))
                            || !matches!(
                                binder.call_app_local_scalar(8, 31),
                                Err(LocalBinderError::Rejected(code)) if code.get() == -23
                            )
                        {
                            return false;
                        }
                        match SealedAppMemory::probe_support() {
                            Ok(SealedMemorySupport::Available) => {}
                            Ok(SealedMemorySupport::LibcUnavailable
                                | SealedMemorySupport::KernelUnavailable { .. }) => {
                                GENERATED_SEALED_RECEIPT.with(|slot| {
                                    slot.replace(SealedServiceReceipt::Unavailable);
                                });
                                return true;
                            }
                            _ => return false,
                        }
                        let Ok(oversize) = SealedAppMemory::from_bytes(
                            c"lutinrs-service-oversize", &[0; 5], 5
                        ) else { return false };
                        if !matches!(
                            binder.exchange_app_local_sealed_memory(9, &oversize),
                            Err(LocalBinderError::SealedPayloadTooLarge { maximum: 4 })
                        ) {
                            return false;
                        }
                        let Ok(request) = SealedAppMemory::from_bytes(
                            c"lutinrs-service-request", &[7, 0, 0xff, 2], 4
                        ) else { return false };
                        if !matches!(
                            binder.exchange_app_local_sealed_memory(10, &request),
                            Err(LocalBinderError::Rejected(code)) if code.get() == -24
                        ) {
                            return false;
                        }
                        let Ok(reply) = binder.exchange_app_local_sealed_memory(9, &request)
                        else { return false };
                        GENERATED_SEALED_RECEIPT.with(|slot| {
                            slot.replace(SealedServiceReceipt::Reply(reply));
                        });
                        true
                    }),
                    Ok(Some(true))
                )
            {
                return 19;
            }
        }
        return match (session.state(), binder_is_present) {
            (PrivateServiceBindingState::Connected, Ok(Some(()))) if !expect_null => 0,
            (PrivateServiceBindingState::NullNeedsUnbind, Ok(None)) if expect_null => 0,
            (PrivateServiceBindingState::Waiting, Ok(None)) => 1,
            _ => 2,
        };
    }
    if step == 2 {
        let Some(session) = ACTIVE.with(|slot| slot.borrow_mut().take()) else {
            return 6;
        };
        let before = session.state();
        let expected = if !expect_null {
            PrivateServiceBindingState::Connected
        } else {
            PrivateServiceBindingState::NullNeedsUnbind
        };
        if session.unbind(&main).is_ok()
            && before == expected
            && session.state() == PrivateServiceBindingState::Closed
            && matches!(session.with_connected_binder(&main, |_| ()), Ok(None))
            && matches!(
                session.unbind(&main),
                Err(PrivateServiceSessionError::UnbindNotPending)
            )
        {
            if service_kind == 2 {
                let receipt = GENERATED_SEALED_RECEIPT.with(|slot| {
                    slot.replace(SealedServiceReceipt::NotRun)
                });
                let checked = match receipt {
                    SealedServiceReceipt::Reply(reply)
                        if reply.map().is_ok_and(|mapping| mapping.bytes() == [2, 0xff, 0, 7]) =>
                    {
                        SealedServiceReceipt::Verified
                    }
                    SealedServiceReceipt::Unavailable => SealedServiceReceipt::Unavailable,
                    _ => return 20,
                };
                GENERATED_SEALED_RECEIPT.with(|slot| slot.replace(checked));
            }
            return 0;
        }
        GENERATED_SEALED_RECEIPT.with(|slot| slot.replace(SealedServiceReceipt::NotRun));
        return 7;
    }
    if step != 0 || ACTIVE.with(|slot| slot.borrow().is_some()) {
        return 8;
    }
    let (Some(context), Some(parent)) = (NonNull::new(context), NonNull::new(parent)) else {
        return 9;
    };
    let Some(vm) = FIXTURE_VM.get() else {
        return 10;
    };
    // Trusted bytes produced by the Rust build step from exactly this declaration.
    const CLASS: &str = private_service_spec::PRIVATE_CONNECTION_CLASS;
    let callbacks = PrivateServiceConnectionCallbacks {
        connected: generated_connected,
        disconnected: generated_disconnected,
        binding_died: generated_died,
        null_binding: generated_null,
    };
    let Ok(class) = (unsafe {
        env.bind_private_service_connection_class(
            Some(parent),
            CLASS,
            PRIVATE_CONNECTION_DEX,
            callbacks,
        )
    }) else {
        return 12;
    };
    let Ok(connection) = (unsafe { class.alloc_instance() }) else {
        return 13;
    };
    let Some(connection_handle) = NonNull::new(connection.as_raw()) else {
        return 14;
    };
    let target = match service_kind {
        0 => "dev.lutinrs.bindingprobe.InertPrivateService",
        1 => "dev.lutinrs.bindingprobe.InertNullService",
        2 => "dev.lutinrs.bindingprobe.RustPrivateService",
        _ => unreachable!(),
    };
    let Ok(session) =
        (unsafe { main.prepare_private_service_session(vm, context, target, connection_handle) })
    else {
        return 15;
    };
    let session = Rc::new(session);
    if GENERATED_ID.with(|previous| previous.replace(Some(session.id()))) == Some(session.id()) {
        return 17;
    }
    GENERATED_SAW_BINDER.with(|seen| seen.set(false));
    GENERATED_SEALED_RECEIPT.with(|slot| slot.replace(SealedServiceReceipt::NotRun));
    GENERATED_SERVICE_BASELINE
        .with(|saved| saved.set(GENERATED_SERVICE_BINDS.load(Ordering::Relaxed)));
    GENERATED_UNBIND_BASELINE.with(|saved| {
        saved.set((
            GENERATED_SERVICE_UNBINDS.load(Ordering::Relaxed),
            GENERATED_SERVICE_REBINDS.load(Ordering::Relaxed),
        ));
    });
    ACTIVE.with(|slot| *slot.borrow_mut() = Some(Rc::clone(&session)));
    if matches!(session.submit(&main), Ok(true)) {
        0
    } else {
        16
    }
}

fn probe_stage(message: &'static core::ffi::CStr) {
    use core::ffi::{c_char, c_int};
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }
    // SAFETY: stable liblog ABI, fixed tag and a live static diagnostic string.
    let _ = unsafe { __android_log_write(4, c"lutinrs-bp".as_ptr(), message.as_ptr()) };
}

type TrimSub = lutin_android_bridge::raw::android::AppTrimSubscription<'static, 'static>;
thread_local! {
    static TRIM_SUBSCRIPTION: RefCell<Option<TrimSub>> = const { RefCell::new(None) };
    static TRIM_OBSERVED: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
    static CONFIG_OBSERVED: Cell<(u32, bool)> = const { Cell::new((0, false)) };
}

extern "system" fn trim_memory(raw: *mut c_void, _: *mut c_void, value: i32) {
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return };
    if !matches!(env.android_main_thread(), Ok(Some(_))) {
        return;
    }
    let signal = lutin_android_bridge::raw::android::AppTrimSignal::from_raw(value);
    if signal.background_or_higher() {
        TRIM_OBSERVED.with(|seen| {
            let (a, b) = seen.get();
            match signal.raw() {
                97 => seen.set((a.saturating_add(1), b)),
                98 => seen.set((a, b.saturating_add(1))),
                _ => {}
            }
        });
    }
}

extern "system" fn trim_low_memory(_: *mut c_void, _: *mut c_void) {}
extern "system" fn trim_configuration(raw: *mut c_void, _: *mut c_void, config: *mut c_void) {
    use lutin_android_bridge::raw::android::{NightMode, Orientation};
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return };
    let Some(config) = NonNull::new(config) else { return };
    // SAFETY: actual live payload delivered by the own Application.
    let Ok(config) = (unsafe { env.configuration_from_resource_callback(config) }) else {
        return;
    };
    if config.screen_width_dp == 689 {
        CONFIG_OBSERVED.with(|seen| {
            let (count, _) = seen.get();
            seen.set((
                count.saturating_add(1),
                config.screen_height_dp == 417
                    && config.orientation == Orientation::Landscape
                    && config.night_mode == NightMode::Dark
                    && config.language_tags == ["en-CA", "ja-JP"],
            ));
        });
    }
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_TelecomBindingProbe_trimStep(
    raw: *mut c_void,
    _: *mut c_void,
    context: *mut c_void,
    loader: *mut c_void,
    phase: i32,
) -> i32 {
    use lutin_android_bridge::raw::{
        android::{AppTrimClose, AppTrimRegistration},
        NativeMethod,
    };
    let Ok(env) = (unsafe { Env::from_raw(raw) }) else { return 1 };
    let Ok(Some(main)) = env.android_main_thread() else { return 2 };
    if phase == 2 {
        return i32::from(TRIM_OBSERVED.with(Cell::get) != (1, 0)
            || CONFIG_OBSERVED.with(Cell::get) != (1, true));
    }
    if phase == 1 {
        let Some(mut subscription) = TRIM_SUBSCRIPTION.with(|slot| slot.take()) else { return 4 };
        let result = subscription.unregister(&main);
        if !matches!(result, Ok(AppTrimClose::Unregistered)) {
            return 5;
        }
        return i32::from(TRIM_OBSERVED.with(Cell::get) != (1, 0)
            || !matches!(subscription.unregister(&main), Ok(AppTrimClose::AlreadyAttempted)));
    }
    if phase != 0 || TRIM_SUBSCRIPTION.with(|slot| slot.borrow().is_some()) {
        return 6;
    }
    let (Some(context), Some(loader), Some(vm)) =
        (NonNull::new(context), NonNull::new(loader), FIXTURE_VM.get())
    else { return 7 };
    const DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app-trim-callback.dex"));
    let Ok(class) = (unsafe {
        env.load_embedded_dex_class(Some(loader), DEX, c"dev.lutinrs.runnable.TrimCallback")
    }) else { return 8 };
    let native = |name, signature, pointer| {
        NativeMethod::new(name, signature, NonNull::new(pointer)?)
    };
    let (Some(configuration), Some(low), Some(trim)) = (
        native(c"onConfigurationChanged", c"(Landroid/content/res/Configuration;)V",
            trim_configuration as *mut c_void),
        native(c"onLowMemory", c"()V", trim_low_memory as *mut c_void),
        native(c"onTrimMemory", c"(I)V", trim_memory as *mut c_void),
    ) else { return 9 };
    // SAFETY: Rust build output has this exact native method table.
    if unsafe { class.register_natives(&[configuration, low, trim]) }.is_err() {
        return 10;
    }
    let Ok(callback) = (unsafe { class.alloc_instance() }) else { return 11 };
    TRIM_OBSERVED.with(|seen| seen.set((0, 0)));
    CONFIG_OBSERVED.with(|seen| seen.set((0, false)));
    if !matches!(
        unsafe { env.configuration_from_resource_callback(context) },
        Err(lutin_android_bridge::raw::Error::UnexpectedJavaType("Configuration"))
    ) {
        return 13;
    }
    // SAFETY: own disposable Context, exact live ComponentCallbacks2.
    match unsafe { vm.register_app_trim_callbacks(&main, context, &callback) } {
        Ok(AppTrimRegistration::Registered(guard)) => {
            TRIM_SUBSCRIPTION.with(|slot| { slot.replace(Some(guard)); });
            0
        }
        _ => 12,
    }
}
