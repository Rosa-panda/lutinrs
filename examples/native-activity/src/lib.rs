#![cfg(target_os = "android")]
#![deny(unsafe_op_in_unsafe_fn)]
use core::ffi::{c_char, CStr};
mod input_fixture;
mod surface_fixture;
use lutin_android_bridge::native::{
    ActivityEvent, BorrowedInputEvent, FrameRateCompatibility, FrameRateHint, FrameRateSwitch,
    InputError, InputQueueEvent, MotionAction, NativeActivityContext, NativeActivityError,
    NativeActivityHandler, NativeSavedState, NativeWindow, PixelFormat, SurfaceEvent,
};
use lutin_android_bridge::raw::android::{
    ConfigurationChanges, NativeConfiguration, NativeConfigurationTracker, ResourceDensity,
    ResourceNightMode, ResourceOrientation,
};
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
fn verify_resource_matching(configuration: &NativeConfiguration) -> std::io::Result<bool> {
    use ResourceNightMode::{Day, Night};
    use ResourceOrientation::{Landscape, Portrait};

    let mut requested = configuration.try_clone()?;
    requested.set_orientation(Landscape)?;
    requested.set_night_mode(Night)?;
    let default = NativeConfiguration::unqualified()?;
    let mut portrait = NativeConfiguration::unqualified()?;
    portrait.set_orientation(Portrait)?;
    let mut landscape = NativeConfiguration::unqualified()?;
    landscape.set_orientation(Landscape)?;
    let mut landscape_day = landscape.try_clone()?;
    landscape_day.set_night_mode(Day)?;
    let mut landscape_night = landscape.try_clone()?;
    landscape_night.set_night_mode(Night)?;
    let duplicate_night = landscape_night.try_clone()?;
    let invalid = landscape_night
        .set_orientation(ResourceOrientation::Unrecognized(-1))
        .is_err();
    let selected = |value: Option<&NativeConfiguration>, expected: &NativeConfiguration| {
        value.is_some_and(|value| core::ptr::eq(value, expected))
    };
    let cases = [
        (invalid, c"unknown qualifier rejected"),
        (
            requested
                .best_resource_match([&portrait, &landscape_day])
                .is_none(),
            c"incompatible candidates rejected",
        ),
        (
            selected(
                requested.best_resource_match([&default, &portrait]),
                &default,
            ),
            c"unqualified fallback selected",
        ),
        (
            selected(
                requested.best_resource_match([
                    &landscape_day,
                    &default,
                    &landscape,
                    &landscape_night,
                    &duplicate_night,
                ]),
                &landscape_night,
            ),
            c"exact qualifier selected over fallback",
        ),
        (
            selected(
                requested.best_resource_match([&duplicate_night, &landscape_night]),
                &duplicate_night,
            ),
            c"first equivalent candidate retained",
        ),
    ];
    for (passed, case) in cases {
        if !passed {
            log(c"LutinRS resource qualifier assertion failed");
            log(case);
            return Ok(false);
        }
    }
    Ok(true)
}

const SAVED_MAGIC: &[u8; 8] = b"LRS\0ST\xff1";
const SAVED_TAIL: [u8; 4] = [0, 0xff, 0x5a, 0xa5];

fn saved_payload(source_pid: u32, source_id: u64) -> [u8; 24] {
    let mut data = [0; 24];
    write_saved_payload(&mut data, source_pid, source_id);
    data
}

fn write_saved_payload(out: &mut [u8], source_pid: u32, source_id: u64) {
    out[..8].copy_from_slice(SAVED_MAGIC);
    out[8..12].copy_from_slice(&source_pid.to_le_bytes());
    out[12..20].copy_from_slice(&source_id.to_le_bytes());
    out[20..].copy_from_slice(&SAVED_TAIL);
}

fn decode_saved_payload(bytes: &[u8]) -> Option<(u32, u64)> {
    let source_pid = u32::from_le_bytes(bytes.get(8..12)?.try_into().ok()?);
    let source_id = u64::from_le_bytes(bytes.get(12..20)?.try_into().ok()?);
    (source_pid != 0 && source_id != 0 && bytes == saved_payload(source_pid, source_id).as_slice())
        .then_some((source_pid, source_id))
}

struct Demo {
    id: usize,
    check_save: bool,
    finish_on_resume: bool,
    finish_on_touch: bool,
    configuration: NativeConfigurationTracker,
    surface_fixture: Option<surface_fixture::Fixture>,
}
impl NativeActivityHandler for Demo {
    const MANAGE_INPUT: bool = true;
    fn create(
        context: &NativeActivityContext<'_>,
        saved: &[u8],
    ) -> Result<Self, NativeActivityError> {
        // Before any JNI query: direct ANativeActivity asset manager must
        // deliver the disposable APK's fixed asset bytes.
        let assets = context.assets()?;
        let mut configuration = assets
            .configuration_tracker()
            .map_err(|_| NativeActivityError::AppRejected)?;
        let copy = configuration
            .current()
            .try_clone()
            .map_err(|_| NativeActivityError::AppRejected)?;
        if !copy.changes_from(configuration.current()).is_empty()
            || copy.layout_metrics() != configuration.current().layout_metrics()
        {
            return Err(NativeActivityError::AppRejected);
        }
        // Configuration is allowed to change between independent reads.
        context.refresh_resource_configuration(&mut configuration)?;
        let mut asset = assets
            .open("native-fixture.txt")
            .map_err(|_| NativeActivityError::AppRejected)?;
        const ASSET: &[u8] = b"LutinRS native Activity asset fixture\n";
        if asset
            .borrow_buffer(ASSET.len() as u64)
            .map_err(|_| NativeActivityError::AppRejected)?
            .as_bytes()
            != ASSET
        {
            return Err(NativeActivityError::AppRejected);
        }
        let mut bytes = Vec::new();
        asset
            .read_to_end(&mut bytes)
            .map_err(|_| NativeActivityError::AppRejected)?;
        if bytes != ASSET {
            return Err(NativeActivityError::AppRejected);
        }
        let env = context.env()?;
        let activity = context.activity()?;
        let package = unsafe { env.app_package_name(activity) }?;
        if package != "dev.lutinrs.nativecore" || env.android_main_thread()?.is_none() {
            return Err(NativeActivityError::AppRejected);
        }
        let (finish_on_resume, finish_on_touch, check_save) = match unsafe { env.activity_intent(activity) }? {
            Some(intent) => (
                intent.bool_extra("lutinrs-native-finish", false)?,
                intent.bool_extra("lutinrs-native-finish-on-touch", false)?,
                intent.bool_extra("lutinrs-native-check-save", false)?,
            ),
            None => (false, false, false),
        };
        let restored = if saved.is_empty() || (!check_save && saved == b"lutinrs-native-state") {
            None
        } else if check_save {
            Some(decode_saved_payload(saved).ok_or(NativeActivityError::AppRejected)?)
        } else {
            return Err(NativeActivityError::AppRejected);
        };
        let id = NEXT_INSTANCE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| NativeActivityError::AppRejected)?;
        if !verify_resource_matching(configuration.current())
            .map_err(|_| NativeActivityError::AppRejected)?
        {
            return Err(NativeActivityError::AppRejected);
        }
        if let Ok(message) = CString::new(format!(
            "LutinRS native resource qualifier matching verified instance={id}"
        )) {
            log(&message);
        }
        log_instance(id, "create");
        if let Some((source_pid, source_id)) = restored {
            if source_pid != std::process::id() && env.android_api_level()? >= 30 {
                use core::num::NonZeroU32;
                use lutin_android_bridge::raw::android::AppProcessExitQuery;
                let pid = NonZeroU32::new(source_pid).ok_or(NativeActivityError::AppRejected)?;
                // Disposable acceptance only: allow the OS's async record
                // to arrive after am kill. Normal apps should query off UI.
                let mut received = false;
                for _ in 0..30 {
                    match unsafe { env.previous_app_process_exit(activity, pid) } {
                        Ok(AppProcessExitQuery::Recorded(record)) if record.timestamp_ms != 0 => {
                            received = true;
                            break;
                        }
                        Ok(AppProcessExitQuery::NotRecorded) => std::thread::sleep(std::time::Duration::from_millis(20)),
                        _ => {
                            log(c"LutinRS app exit query rejected the synthetic old PID");
                            return Err(NativeActivityError::AppRejected);
                        }
                    }
                }
                if !received {
                    log(c"LutinRS app exit query did not find the synthetic old PID");
                    return Err(NativeActivityError::AppRejected);
                }
                if let Ok(message) = CString::new(format!(
                    "LutinRS verified own prior process exit record source_pid={source_pid}"
                )) {
                    log(&message);
                }
                if env.android_api_level()? >= 35 {
                    use lutin_android_bridge::{native::TimerClock, raw::android::AppStartupQuery};
                    let mut observed_start = false;
                    for _ in 0..30 {
                        match unsafe { env.app_startup_timing(activity) } {
                            Ok(AppStartupQuery::Recorded(timing)) => {
                                let now = TimerClock::Monotonic.now().map_err(|_| NativeActivityError::AppRejected)?;
                                if timing.launch.is_zero() || timing.launch > now {
                                    log(c"LutinRS app startup timing was outside the monotonic clock");
                                    return Err(NativeActivityError::AppRejected);
                                }
                                observed_start = true;
                                break;
                            }
                            Ok(AppStartupQuery::NotRecorded) => std::thread::sleep(std::time::Duration::from_millis(20)),
                            _ => {
                                log(c"LutinRS app startup timing query failed");
                                return Err(NativeActivityError::AppRejected);
                            }
                        }
                    }
                    if !observed_start {
                        log(c"LutinRS app startup record was unavailable");
                        return Err(NativeActivityError::AppRejected);
                    }
                    log(c"LutinRS verified own cold process startup on the monotonic clock");
                }
            }
            if let Ok(message) = CString::new(format!(
                "LutinRS restored exact native saved state source_pid={source_pid} source_instance={source_id} instance={id}"
            )) {
                log(&message);
            }
        }
        Ok(Self {
            id,
            check_save,
            finish_on_resume,
            finish_on_touch,
            configuration,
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
                let previous = self.configuration.current().layout_metrics().density;
                match ctx.refresh_resource_configuration(&mut self.configuration) {
                    Ok(changes) => {
                        let current = self.configuration.current().layout_metrics().density;
                        if let Ok(message) = CString::new(format!(
                            "LutinRS native resource callback {previous:?}->{current:?} mask={:#x} instance={}",
                            changes.bits(), self.id,
                        )) {
                            log(&message);
                        }
                        if let (ResourceDensity::Dpi(from), ResourceDensity::Dpi(to)) =
                            (previous, current)
                        {
                            if from != to && changes.contains(ConfigurationChanges::DENSITY) {
                                if let Ok(message) = CString::new(format!(
                                    "LutinRS verified native resource density {from}->{to} instance={}",
                                    self.id,
                                )) {
                                    log(&message);
                                }
                            }
                        }
                    }
                    Err(_) => log(c"LutinRS native resource callback could not refresh Context"),
                }
            }
            ActivityEvent::WindowFocus(focused) => {
                // Fixture-only signal from our own Activity callback, not a
                // parsed shell dump whose format differs across Android builds.
                let status = if focused { "gained" } else { "lost" };
                if let Ok(message) = CString::new(format!(
                    "LutinRS own native window focus {status} instance={}",
                    self.id
                )) {
                    log(&message);
                }
            }
            ActivityEvent::Pause => log_instance(self.id, "pause"),
            ActivityEvent::Stop => log_instance(self.id, "stop"),
            ActivityEvent::Destroy => {
                self.surface_fixture.take();
                log_instance(self.id, "destroy");
            }
            ActivityEvent::Surface(SurfaceEvent::Created, window) => {
                self.surface_fixture.take();
                // SAFETY: this callback owns an app-created producer and
                // only queries dimensions; no competing renderer exists.
                let mut window = unsafe { NativeWindow::retain_raw(window.as_raw()) };
                if paint_own_parent(&mut window).is_ok() {
                    log_instance(self.id, "window");
                } else {
                    log(c"LutinRS native fixture parent window not posted");
                }
                if ctx.sdk_version().is_ok_and(|api| api >= 30) {
                    let hint = FrameRateHint::new(
                        30.0,
                        FrameRateCompatibility::Adaptive,
                        FrameRateSwitch::SeamlessOnly,
                    )
                    .expect("constant valid fixture rate");
                    if window.request_frame_rate(hint).is_ok() && window.clear_frame_rate().is_ok()
                    {
                        log_instance(self.id, "frame rate hint applied and cleared");
                    }
                }
                if ctx.sdk_version().is_ok_and(|api| api >= 29) {
                    match surface_fixture::start(
                        window,
                        self.id,
                        ctx.sdk_version().is_ok_and(|api| api >= 33),
                    ) {
                        Ok(layer) => self.surface_fixture = Some(layer),
                        Err(()) => log(c"LutinRS own SurfaceControl fixture failed to submit"),
                    }
                }
            }
            ActivityEvent::Surface(SurfaceEvent::Destroyed, _) => {
                self.surface_fixture.take();
            }
            ActivityEvent::InputQueue(InputQueueEvent::Created, queue) => {
                if queue.is_managed() {
                    log_instance(self.id, "input queue");
                } else {
                    log(c"LutinRS native input dispatch unavailable");
                }
            }
            ActivityEvent::InputQueue(InputQueueEvent::Destroyed, queue) if queue.is_managed() => {
                log_instance(self.id, "input queue destroyed");
            }
            _ => {}
        }
    }
    fn input(&mut self, ctx: &NativeActivityContext<'_>, event: BorrowedInputEvent<'_>) -> bool {
        let up = self.finish_on_touch
            && event
                .motion()
                .is_some_and(|motion| motion.action() == MotionAction::Up);
        let handled = input_fixture::verify(event, self.id);
        if up && handled {
            self.finish_on_touch = false;
            if ctx.finish().is_ok() {
                log_instance(self.id, "finish from input requested");
            }
        }
        handled
    }

    fn input_error(&mut self, _: &NativeActivityContext<'_>, _: InputError) {
        log(c"LutinRS native input dispatch stopped after queue error");
    }

    fn save_state(&mut self, _: &NativeActivityContext<'_>) -> Option<Vec<u8>> {
        log_instance(self.id, "save");
        Some(b"lutinrs-native-state".to_vec())
    }

    fn save_native_state(&mut self, ctx: &NativeActivityContext<'_>) -> Option<NativeSavedState> {
        if !self.check_save {
            return self.save_state(ctx)
                .and_then(|bytes| NativeSavedState::copy_from(&bytes));
        }
        let state = NativeSavedState::encode(24, |out| {
            write_saved_payload(out, std::process::id(), self.id as u64);
            true
        })?;
        log_instance(self.id, "save");
        if let Ok(message) = CString::new(format!(
            "LutinRS wrote native saved state directly into platform buffer instance={}", self.id
        )) {
            log(&message);
        }
        Some(state)
    }
}
// Post a synthetic opaque parent frame before exercising its child or
// the window's input. No readback or external producer is involved.
fn paint_own_parent(window: &mut NativeWindow) -> Result<(), Box<dyn std::error::Error>> {
    window.set_buffers_geometry(0, 0, Some(PixelFormat::Rgba8888))?;
    let mut frame = window.lock()?;
    let layout = frame.layout();
    if layout.format() != PixelFormat::Rgba8888 {
        return Err("native fixture requires an RGBA parent".into());
    }
    let mut row = vec![0u8; layout.row_bytes()];
    for pixel in row.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    for y in 0..layout.height() {
        frame.write_row(y, &row)?;
    }
    frame.post()?;
    Ok(())
}

rust_native_activity!(Demo);
