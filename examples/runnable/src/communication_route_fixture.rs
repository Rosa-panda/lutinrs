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
