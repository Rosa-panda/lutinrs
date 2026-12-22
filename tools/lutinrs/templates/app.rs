//! Minimal NativeActivity starter. Add application features here; the full
//! emulator and physical-device verification fixture stays in LutinRS.
#![cfg(target_os = "android")]
#![deny(unsafe_op_in_unsafe_fn)]

use android_activity::{AndroidApp, MainEvent, PollEvent};
use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::{
    binding,
    raw::{Env, Vm},
};

#[path = "../callback.rs"]
mod callback;
use callback::{CALLBACK_SPEC, RUN};

const APP_PACKAGE: &str = "dev.lutinrs.runnable";
static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/callback.dex"));

extern "system" fn run(ptr: *mut c_void, _this: *mut c_void) {
    // SAFETY: Android supplies the callback's current JNIEnv.
    let main = unsafe { Env::from_raw(ptr) }
        .and_then(|env| env.android_main_thread().map(|guard| guard.is_some()));
    if main != Ok(true) {
        log::error!("Runnable callback did not run on the Android main Looper");
        return;
    }
    log::info!("Android delivered Runnable.run() to Rust");
}

fn submit(app: &AndroidApp) -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: NativeActivity supplies its live VM and global Activity reference.
    let vm = unsafe { Vm::from_raw(app.vm_as_ptr()) }?;
    let activity = NonNull::new(app.activity_as_ptr()).ok_or("null NativeActivity reference")?;
    vm.with_attached_env(|env| {
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            // SAFETY: the current Activity is a live Context in this VM.
            if unsafe { env.app_package_name(activity) }? != APP_PACKAGE {
                return Err("unexpected application package".into());
            }
            let native = binding::NativeBinding {
                method: RUN,
                function: NonNull::new(run as *mut c_void).ok_or("null callback pointer")?,
            };
            // SAFETY: the Activity is live and the trusted embedded DEX was
            // built from the same callback declaration and native signature.
            let loader = unsafe { env.activity_class_loader(activity) }?;
            let class = unsafe {
                binding::bind_embedded(env, Some(loader.as_raw()), &CALLBACK_SPEC, DEX, &[native])
            }?;
            // SAFETY: generated stateless Runnable has no constructor invariants.
            let runnable = unsafe { class.alloc_instance() }?;
            // SAFETY: live Activity and Runnable in this environment.
            unsafe { env.activity_run_on_ui_thread(activity, &runnable) }?;
            Ok(())
        })();
        if result.is_err() {
            // There is no Java caller on this native worker to consume an exception.
            env.discard_pending_exception()?;
        }
        result
    })?
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("lutinrs-demo")
            .with_max_level(log::LevelFilter::Info),
    );
    let mut done = false;
    let mut submitted = false;
    while !done {
        app.poll_events(None, |event| match event {
            PollEvent::Main(MainEvent::Resume { .. }) if !submitted => match submit(&app) {
                Ok(()) => submitted = true,
                Err(error) => log::error!("Could not submit bridge callback: {error:?}"),
            },
            PollEvent::Main(MainEvent::Destroy) => done = true,
            _ => {}
        });
    }
}
