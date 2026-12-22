//! Disposable instrumentation ABI fixture. Never registers an observer.
use core::{cell::Cell, ffi::c_void, ptr::NonNull};
use lutin_android_bridge::raw::{Env, Error, NativeMethod};

static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/network-callback.dex"));
thread_local! {
    static SEEN: Cell<u32> = const { Cell::new(0) };
}

fn record(previous: u32, next: u32, no_payload: bool) {
    let _ = SEEN.try_with(|cell| {
        cell.set(if cell.get() == previous && no_payload {
            next
        } else {
            u32::MAX
        });
    });
}

extern "system" fn available(_: *mut c_void, _: *mut c_void, network: *mut c_void) {
    record(0, 1, network.is_null());
}
extern "system" fn capabilities(
    _: *mut c_void,
    _: *mut c_void,
    network: *mut c_void,
    caps: *mut c_void,
) {
    record(1, 2, network.is_null() && caps.is_null());
}
extern "system" fn lost(_: *mut c_void, _: *mut c_void, network: *mut c_void) {
    record(2, 3, network.is_null());
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_newNetworkFixture(
    raw: *mut c_void,
    _: *mut c_void,
    loader: *mut c_void,
) -> *mut c_void {
    let build = || -> Result<*mut c_void, Error> {
        // SAFETY: the current Java instrumentation passes its loader and env.
        let env = unsafe { Env::from_raw(raw) }?;
        let loader = NonNull::new(loader).ok_or(Error::NullResult("fixture class loader"))?;
        let class = unsafe {
            env.load_embedded_dex_class(
                Some(loader),
                DEX,
                c"dev.lutinrs.runnable.NetworkFixtureCallback",
            )
        }?;
        let methods = [
            NativeMethod::new(
                c"onAvailable",
                c"(Landroid/net/Network;)V",
                NonNull::new(available as *mut c_void).ok_or(Error::NullResult("onAvailable"))?,
            ),
            NativeMethod::new(
                c"onCapabilitiesChanged",
                c"(Landroid/net/Network;Landroid/net/NetworkCapabilities;)V",
                NonNull::new(capabilities as *mut c_void)
                    .ok_or(Error::NullResult("onCapabilitiesChanged"))?,
            ),
            NativeMethod::new(
                c"onLost",
                c"(Landroid/net/Network;)V",
                NonNull::new(lost as *mut c_void).ok_or(Error::NullResult("onLost"))?,
            ),
        ];
        let [Some(a), Some(b), Some(c)] = methods else {
            return Err(Error::InvalidClassName);
        };
        // SAFETY: DEX natives above have matching instance JNI ABI, static Rust
        // lifetimes, and only run this local fixture. The class is app-owned.
        unsafe { class.register_natives(&[a, b, c]) }?;
        SEEN.set(0);
        // SAFETY: the known generated constructor runs only the Android
        // superclass constructor and does not register this callback.
        let instance = unsafe { class.construct_no_args() }?;
        Ok(instance.into_raw())
    };
    build().unwrap_or(core::ptr::null_mut())
}

#[no_mangle]
extern "system" fn Java_dev_lutinrs_runnable_VoipEndpointsInstrumentation_networkFixtureCount(
    _: *mut c_void,
    _: *mut c_void,
) -> i32 {
    match SEEN.try_with(|cell| cell.replace(0)) {
        Ok(3) => 3,
        _ => -1,
    }
}
