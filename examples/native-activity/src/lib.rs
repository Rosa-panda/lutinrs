#![cfg(target_os = "android")]
#![deny(unsafe_op_in_unsafe_fn)]
use core::ffi::{c_char, CStr};
use lutin_android_bridge::native::{
    ActivityEvent, InputQueueEvent, NativeActivityContext, NativeActivityError,
    NativeActivityHandler, NativeWindow, SurfaceEvent,
};
use lutin_android_bridge::rust_native_activity;

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: i32, tag: *const c_char, text: *const c_char) -> i32;
}
fn log(message: &CStr) {
    // SAFETY: static tag and live C string, test-only message.
    unsafe {
        __android_log_write(4, c"lutinrs-native".as_ptr(), message.as_ptr());
    }
}
struct Demo {
    finish_on_resume: bool,
}
impl NativeActivityHandler for Demo {
    fn create(
        context: &NativeActivityContext<'_>,
        saved: &[u8],
    ) -> Result<Self, NativeActivityError> {
        let env = context.env()?;
        let activity = context.activity()?;
        let package = unsafe { env.app_package_name(activity) }?;
        if package != "dev.lutinrs.nativecore" || env.android_main_thread()?.is_none() {
            return Err(NativeActivityError::AppRejected);
        }
        let finish_on_resume = match unsafe { env.activity_intent(activity) }? {
            Some(intent) => intent.bool_extra("lutinrs-native-finish", false)?,
            None => false,
        };
        if !saved.is_empty() && saved != b"lutinrs-native-state" {
            return Err(NativeActivityError::AppRejected);
        }
        log(c"LutinRS direct NativeActivity create");
        Ok(Self { finish_on_resume })
    }
    fn event(&mut self, ctx: &NativeActivityContext<'_>, event: ActivityEvent<'_>) {
        match event {
            ActivityEvent::Start => log(c"LutinRS direct NativeActivity start"),
            ActivityEvent::Resume => {
                log(c"LutinRS direct NativeActivity resume");
                if self.finish_on_resume {
                    self.finish_on_resume = false;
                    let _ = ctx.finish();
                }
            }
            ActivityEvent::Pause => log(c"LutinRS direct NativeActivity pause"),
            ActivityEvent::Stop => log(c"LutinRS direct NativeActivity stop"),
            ActivityEvent::Destroy => log(c"LutinRS direct NativeActivity destroy"),
            ActivityEvent::Surface(SurfaceEvent::Created, window) => {
                // SAFETY: this callback owns an app-created producer and
                // only queries dimensions; no competing renderer exists.
                let window = unsafe { NativeWindow::retain_raw(window.as_raw()) };
                if window.dimensions().is_ok() {
                    log(c"LutinRS direct NativeActivity window");
                }
            }
            ActivityEvent::InputQueue(InputQueueEvent::Created, _) => {
                log(c"LutinRS direct NativeActivity input queue")
            }
            ActivityEvent::InputQueue(InputQueueEvent::Destroyed, _) => {
                log(c"LutinRS direct NativeActivity input queue destroyed")
            }
            _ => {}
        }
    }
    fn save_state(&mut self, _: &NativeActivityContext<'_>) -> Option<Vec<u8>> {
        log(c"LutinRS direct NativeActivity save");
        Some(b"lutinrs-native-state".to_vec())
    }
}
rust_native_activity!(Demo);
