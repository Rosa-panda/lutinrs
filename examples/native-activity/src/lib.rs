#![cfg(target_os = "android")]
#![deny(unsafe_op_in_unsafe_fn)]
use core::ffi::{c_char, CStr};
use lutin_android_bridge::native::{
    ActivityEvent, AppSurfaceLayer, HardwareBuffer, HardwareBufferUsage, InputQueueEvent,
    NativeActivityContext, NativeActivityError, NativeActivityHandler, NativeWindow, PixelFormat,
    SurfaceCommitStatus, SurfaceEvent,
};
use lutin_android_bridge::raw::android::NativeConfiguration;
use lutin_android_bridge::rust_native_activity;
use std::{
    ffi::CString,
    io::Read,
    sync::atomic::{AtomicUsize, Ordering},
};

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
static NEXT_INSTANCE: AtomicUsize = AtomicUsize::new(1);
fn log_instance(id: usize, event: &str) {
    if let Ok(message) = CString::new(format!(
        "LutinRS direct NativeActivity {event} instance={id}"
    )) {
        log(&message);
    }
}
struct Demo {
    id: usize,
    finish_on_resume: bool,
    configuration: NativeConfiguration,
    next_configuration: NativeConfiguration,
    surface_fixture: Option<AppSurfaceLayer<'static>>,
}
impl NativeActivityHandler for Demo {
    fn create(
        context: &NativeActivityContext<'_>,
        saved: &[u8],
    ) -> Result<Self, NativeActivityError> {
        // Before any JNI query: direct ANativeActivity asset manager must
        // deliver the disposable APK's fixed asset bytes.
        let assets = context.assets()?;
        let configuration = assets
            .configuration()
            .map_err(|_| NativeActivityError::AppRejected)?;
        let mut copy = configuration
            .try_clone()
            .map_err(|_| NativeActivityError::AppRejected)?;
        if !copy.changes_from(&configuration).is_empty()
            || copy.layout_metrics() != configuration.layout_metrics()
        {
            return Err(NativeActivityError::AppRejected);
        }
        // Exercise in-place refresh. A real configuration change between
        // snapshots is allowed, so do not assume its diff is always empty.
        assets.refresh_configuration(&mut copy);
        let mut asset = assets
            .open("native-fixture.txt")
            .map_err(|_| NativeActivityError::AppRejected)?;
        let mut bytes = Vec::new();
        asset
            .read_to_end(&mut bytes)
            .map_err(|_| NativeActivityError::AppRejected)?;
        if bytes != b"LutinRS native Activity asset fixture\n" {
            return Err(NativeActivityError::AppRejected);
        }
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
        let id = NEXT_INSTANCE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| NativeActivityError::AppRejected)?;
        log_instance(id, "create");
        Ok(Self {
            id,
            finish_on_resume,
            configuration,
            next_configuration: copy,
            surface_fixture: None,
        })
    }
    fn event(&mut self, ctx: &NativeActivityContext<'_>, event: ActivityEvent<'_>) {
        match event {
            ActivityEvent::Start => log_instance(self.id, "start"),
            ActivityEvent::Resume => {
                log_instance(self.id, "resume");
                if self.finish_on_resume {
                    self.finish_on_resume = false;
                    if ctx.finish().is_ok() {
                        log_instance(self.id, "finish requested");
                    }
                }
            }
            ActivityEvent::ConfigurationChanged => {
                if let Ok(assets) = ctx.assets() {
                    assets.refresh_configuration(&mut self.next_configuration);
                    let changes = self.next_configuration.changes_from(&self.configuration);
                    if !changes.is_empty() {
                        // App render/resource code can invalidate only the affected categories.
                        // Keep the demo log free of locale/details and avoid per-event allocation.
                        log(c"LutinRS direct native resource configuration changed");
                    }
                    std::mem::swap(&mut self.configuration, &mut self.next_configuration);
                }
            }
            ActivityEvent::Pause => log_instance(self.id, "pause"),
            ActivityEvent::Stop => log_instance(self.id, "stop"),
            ActivityEvent::Destroy => {
                self.surface_fixture.take();
                log_instance(self.id, "destroy");
            }
            ActivityEvent::Surface(SurfaceEvent::Created, window) => {
                // SAFETY: this callback owns an app-created producer and
                // only queries dimensions; no competing renderer exists.
                let window = unsafe { NativeWindow::retain_raw(window.as_raw()) };
                if window.dimensions().is_ok() {
                    log_instance(self.id, "window");
                }
                if ctx.sdk_version().is_ok_and(|api| api >= 29) {
                    match start_surface_fixture(window, self.id) {
                        Ok(layer) => self.surface_fixture = Some(layer),
                        Err(()) => log(c"LutinRS own SurfaceControl fixture failed to submit"),
                    }
                }
            }
            ActivityEvent::Surface(SurfaceEvent::Destroyed, _) => {
                self.surface_fixture.take();
            }
            ActivityEvent::InputQueue(InputQueueEvent::Created, _) => {
                log_instance(self.id, "input queue")
            }
            ActivityEvent::InputQueue(InputQueueEvent::Destroyed, _) => {
                log_instance(self.id, "input queue destroyed")
            }
            _ => {}
        }
    }
    fn save_state(&mut self, _: &NativeActivityContext<'_>) -> Option<Vec<u8>> {
        log_instance(self.id, "save");
        Some(b"lutinrs-native-state".to_vec())
    }
}
// The host window, fixed private buffer and layer are solely this fixture's.
// Never wait for the compositor while handling the Activity callback.
fn start_surface_fixture(window: NativeWindow, id: usize) -> Result<AppSurfaceLayer<'static>, ()> {
    let mut buffer =
        HardwareBuffer::allocate(8, 8, PixelFormat::Rgba8888, HardwareBufferUsage::GpuSampled)
            .map_err(|_| ())?;
    // SAFETY: this fresh buffer has no previous CPU or GPU consumers.
    let mut writer = unsafe { buffer.lock_write() }.map_err(|_| ())?;
    let mut pixels = [0u8; 8 * 8 * 4];
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[0x20, 0x40, 0x60, 0xff]);
    }
    writer.write_packed(&pixels).map_err(|_| ())?;
    writer.unlock_sync().map_err(|_| ())?;
    let mut child = AppSurfaceLayer::from_owned_window(window).map_err(|_| ())?;
    // SAFETY: private buffer, CPU write already synchronized, no aliases.
    let ticket = unsafe { child.submit(buffer, None) }.map_err(|_| ())?;
    std::thread::Builder::new()
        .name("lutin-surface-fixture".into())
        .spawn(move || {
            for _ in 0..40 {
                match ticket.status() {
                    SurfaceCommitStatus::Completed => {
                        if let Ok(message) = CString::new(format!(
                            "LutinRS verified own SurfaceControl completion instance={id}"
                        )) {
                            log(&message);
                        }
                        return;
                    }
                    SurfaceCommitStatus::Cancelled => return,
                    SurfaceCommitStatus::Pending => {
                        std::thread::sleep(std::time::Duration::from_millis(50))
                    }
                }
            }
            log(c"LutinRS own SurfaceControl fixture completion timed out");
        })
        .map_err(|_| ())?;
    Ok(child)
}

rust_native_activity!(Demo);
