use lutin_android_bridge::{
    raw::{
        android::{PrivateServiceSession, PrivateServiceSessionError},
        Env, Vm,
    },
    service_binding::{PrivateServiceBindingState, PrivateServiceEvent},
};
use std::{cell::RefCell, ffi::c_void, ptr::NonNull, rc::Rc, sync::OnceLock};

static FIXTURE_VM: OnceLock<Vm<'static>> = OnceLock::new();
thread_local! {
    static ACTIVE: RefCell<Option<Rc<PrivateServiceSession<'static, 'static>>>> = const { RefCell::new(None) };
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
    if session.unbind(&main).is_err() || session.state() != PrivateServiceBindingState::Closed {
        return 4;
    }
    if require_connected == 0 {
        return 0;
    }
    if previous != PrivateServiceBindingState::Connected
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
