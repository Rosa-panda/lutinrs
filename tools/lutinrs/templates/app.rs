//! Minimal NativeActivity starter. Add application features here; the full
//! emulator and physical-device verification fixture stays in LutinRS.
#![cfg(target_os = "android")]
#![deny(unsafe_op_in_unsafe_fn)]

use core::{ffi::c_void, ptr::NonNull};
use lutin_android_bridge::{binding, raw::Env};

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

fn submit(env: &Env<'_>, activity: NonNull<c_void>) -> Result<(), Box<dyn std::error::Error>> {
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        // SAFETY: the host supplied its live Activity in this VM and frame.
        if unsafe { env.app_package_name(activity) }? != APP_PACKAGE {
            return Err("unexpected application package".into());
        }
        let native = binding::NativeBinding {
            method: RUN,
            function: NonNull::new(run as *mut c_void).ok_or("null callback pointer")?,
        };
        // SAFETY: this Activity remains live and the trusted DEX was built
        // from the same callback declaration and native signature.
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
        // Do not return a pending exception from an NDK/native lifecycle callback.
        env.discard_pending_exception()?;
    }
    result
}

fn initialize_logger() {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("lutinrs-demo")
            .with_max_level(log::LevelFilter::Info),
    );
}
