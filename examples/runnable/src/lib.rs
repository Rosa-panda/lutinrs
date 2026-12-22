#![cfg(target_os = "android")]
#![deny(unsafe_op_in_unsafe_fn)]

use android_activity::{AndroidApp, MainEvent, PollEvent};
use jni::errors::LogErrorAndDefault;
use jni::objects::JObject;
use jni::refs::Global;
use jni::{jni_sig, jni_str, Env, EnvUnowned, JValue, JavaVM};
use lutin_android_bridge::runtime::{BindError, CallbackClass, NativeBinding};
#[path = "../callback.rs"]
mod callback;
use callback::{CALLBACK_SPEC, RUN};
use std::sync::Mutex;

static DEX: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/callback.dex"));
static CALLBACK: Mutex<Option<CallbackClass>> = Mutex::new(None);

extern "system" fn run<'local>(mut env: EnvUnowned<'local>, _this: JObject<'local>) {
    env.with_env(|_| -> jni::errors::Result<()> {
        log::info!("Android delivered Runnable.run() to Rust");
        Ok(())
    })
    .resolve::<LogErrorAndDefault>()
}

fn submit(env: &mut Env<'_>, activity: &JObject<'_>) -> Result<(), BindError> {
    let callback = {
        let mut slot = CALLBACK.lock().unwrap_or_else(|err| err.into_inner());
        if slot.is_none() {
            let parent = env
                .call_method(
                    activity,
                    jni_str!("getClassLoader"),
                    jni_sig!("()Ljava/lang/ClassLoader;"),
                    &[],
                )?
                .l()?;
            let native = NativeBinding {
                method: RUN,
                function: run as *mut _,
            };
            // SAFETY: build.rs uses the same spec, and run implements its ()V instance ABI.
            *slot = Some(unsafe {
                CallbackClass::bind_embedded(env, &parent, &CALLBACK_SPEC, DEX, &[native])
            }?);
        }
        slot.as_ref()
            .expect("class initialized")
            .new_instance(env)?
    };
    env.call_method(
        activity,
        jni_str!("runOnUiThread"),
        jni_sig!("(Ljava/lang/Runnable;)V"),
        &[JValue::Object(&callback)],
    )?;
    Ok(())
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
            PollEvent::Main(MainEvent::Resume { .. }) if !submitted => {
                // SAFETY: android-activity supplies the live VM for this app.
                let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
                let result = vm.attach_current_thread(|env| -> Result<(), BindError> {
                    let raw = app.activity_as_ptr() as jni::sys::jobject;
                    // SAFETY: android-activity owns this global reference and app is still live.
                    let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&raw)? };
                    submit(env, activity.as_ref())
                });
                match result {
                    Ok(()) => submitted = true,
                    Err(error) => log::error!("Could not submit bridge callback: {error:?}"),
                }
            }
            PollEvent::Main(MainEvent::Destroy) => done = true,
            _ => {}
        });
    }
}
