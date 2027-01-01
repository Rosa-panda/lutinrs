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
#[cfg(not(feature = "invalid-bootstrap-fixture"))]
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

// The disposable APK never creates or destroys a VM. Android owns the
// single app-process JavaVM; neither an Activity nor an Env enters this cell.
static EXIT_FIXTURE_VM: std::sync::OnceLock<lutin_android_bridge::raw::Vm<'static>> =
    std::sync::OnceLock::new();

fn start_exit_history_fixture(
    context: &NativeActivityContext<'_>,
    env: &lutin_android_bridge::raw::Env<'_>,
    activity: core::ptr::NonNull<core::ffi::c_void>,
    source_pid: u32, instance: usize,
) -> Result<(), NativeActivityError> {
    use core::{num::NonZeroU32, ptr::NonNull};
    use lutin_android_bridge::raw::{android::{AppProcessExitError, AppProcessExitQuery}, Error, Vm};
    use std::time::{Duration, Instant};

    let pid = NonZeroU32::new(source_pid).ok_or(NativeActivityError::AppRejected)?;
    let raw = context.vm()?.as_raw();
    if EXIT_FIXTURE_VM.get().is_none() {
        // SAFETY: Android's sole VM lives for this app process, including
        // the bounded worker; only Android terminates it. This never owns it.
        let vm = unsafe { Vm::from_raw(raw) }?;
        let _ = EXIT_FIXTURE_VM.set(vm);
    }
    let vm = EXIT_FIXTURE_VM.get().ok_or(NativeActivityError::AppRejected)?;
    if vm.as_raw() != raw {
        return Err(NativeActivityError::AppRejected);
    }
    // SAFETY: Activity is borrowed from its live onCreate on the JNI thread.
    // The checked result is an Application, not the Activity or its window.
    let application = unsafe { env.app_process_application(activity) }?
        .ok_or(NativeActivityError::AppRejected)?;
    let retained = vm.keep_instance(&application)?;
    let worker = std::thread::Builder::new().name("lutinrs-exit-check".into()).spawn(move || {
        let result = vm.with_attached_env(|thread| -> Result<bool, AppProcessExitError> {
            let observed = (|| {
                let local = retained.local(thread)?;
                let app = NonNull::new(local.as_raw()).ok_or(Error::NullResult("Application ref"))?;
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    // SAFETY: this frame owns a strong reference to the same app.
                    match unsafe { thread.previous_app_process_exit(app, pid) }? {
                        AppProcessExitQuery::Recorded(record) => return Ok(record.timestamp_ms != 0),
                        AppProcessExitQuery::NotRecorded if Instant::now() < deadline => {
                            std::thread::sleep(Duration::from_millis(25));
                        }
                        _ => return Ok(false),
                    }
                }
            })();
            // Drop the global on the attached worker before returning.
            retained.close()?;
            observed
        });
        if matches!(result, Ok(Ok(true))) {
            if let Ok(message) = CString::new(format!(
                "LutinRS verified own prior process exit record off UI source_pid={source_pid} instance={instance}"
            )) {
                log(&message);
            }
        } else {
            log(c"LutinRS worker did not verify the synthetic old PID");
        }
    }).map_err(|_| NativeActivityError::AppRejected)?;
    // This test-only worker owns no Activity or Java environment from
    // onCreate. It polls its own app history and may finish after resume.
    drop(worker);
    Ok(())
}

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

fn verify_resource_size_qualifiers() -> std::io::Result<bool> {
    let mut requested = NativeConfiguration::unqualified()?;
    requested.set_orientation(ResourceOrientation::Landscape)?;
    requested.set_size_qualifiers(Some(760), Some(800), Some(600))?;
    let before = requested.layout_metrics();
    if before.width_dp != Some(760) || before.height_dp != Some(800)
        || before.smallest_width_dp != Some(600)
        || before.orientation != ResourceOrientation::Landscape
    {
        return Ok(false);
    }
    if requested.set_size_qualifiers(Some(2), Some(3), Some(65_536)).is_ok()
        || requested.set_size_qualifiers(Some(0), None, None).is_ok()
        || requested.layout_metrics() != before
    {
        return Ok(false);
    }
    let candidate = |width, height, smallest| -> std::io::Result<NativeConfiguration> {
        let mut config = NativeConfiguration::unqualified()?;
        config.set_size_qualifiers(width, height, smallest)?;
        Ok(config)
    };
    let default = candidate(None, None, None)?;
    let below = candidate(Some(600), Some(700), Some(590))?;
    let exact = candidate(Some(760), Some(800), Some(600))?;
    let too_wide = candidate(Some(761), Some(800), Some(600))?;
    let too_tall = candidate(Some(760), Some(801), Some(600))?;
    let too_large = candidate(Some(760), Some(800), Some(601))?;
    let unsupported = [&too_wide, &too_tall, &too_large];
    if requested.best_resource_match(unsupported).is_some()
        || !requested.best_resource_match([&below, &too_wide, &default, &exact])
            .is_some_and(|selected| core::ptr::eq(selected, &exact))
    {
        return Ok(false);
    }
    requested.set_size_qualifiers(None, Some(65_535), None)?;
    let cleared = requested.layout_metrics();
    Ok(cleared.width_dp.is_none() && cleared.smallest_width_dp.is_none()
        && cleared.height_dp == Some(65_535) && cleared.orientation == before.orientation)
}

fn verify_resource_render_qualifiers() -> std::io::Result<bool> {
    use lutin_android_bridge::raw::android::{ResourceDensity as D, ResourceLayoutDirection as L};
    let mut requested = NativeConfiguration::unqualified()?;
    requested.set_size_qualifiers(Some(760), Some(800), Some(600))?;
    requested.set_density(D::Dpi(320))?;
    requested.set_layout_direction(L::RightToLeft)?;
    let before = requested.layout_metrics();
    if before.density != D::Dpi(320) || before.direction != L::RightToLeft
        || before.width_dp != Some(760) || before.smallest_width_dp != Some(600)
    {
        return Ok(false);
    }
    for invalid in [D::Dpi(0), D::Dpi(0xfffe), D::Dpi(0xffff), D::Dpi(65536), D::Unrecognized(-1)] {
        if requested.set_density(invalid).is_ok() {
            return Ok(false);
        }
    }
    if requested.set_layout_direction(L::Unrecognized(3)).is_ok()
        || requested.layout_metrics() != before
    {
        return Ok(false);
    }
    let candidate = |density, direction| -> std::io::Result<NativeConfiguration> {
        let mut config = NativeConfiguration::unqualified()?;
        config.set_density(density)?;
        config.set_layout_direction(direction)?;
        Ok(config)
    };
    let ltr = candidate(D::Dpi(320), L::LeftToRight)?;
    let exact = candidate(D::Dpi(320), L::RightToLeft)?;
    let any = candidate(D::Any, L::RightToLeft)?;
    let none = candidate(D::None, L::Unspecified)?;
    if any.layout_metrics().density != D::Any || none.layout_metrics().density != D::None
        || requested.best_resource_match([&ltr]).is_some()
        || !requested.best_resource_match([&ltr, &exact, &any])
            .is_some_and(|value| core::ptr::eq(value, &any))
    {
        return Ok(false);
    }
    requested.set_density(D::Default)?;
    requested.set_layout_direction(L::Unspecified)?;
    let cleared = requested.layout_metrics();
    Ok(cleared.density == D::Default && cleared.direction == L::Unspecified
        && cleared.width_dp == before.width_dp && cleared.smallest_width_dp == before.smallest_width_dp)
}

fn verify_legacy_locale_candidates() -> std::io::Result<bool> {
    let request = NativeConfiguration::legacy_locale_candidate("EN", Some("us"))?;
    let french = NativeConfiguration::legacy_locale_candidate("fr", Some("FR"))?;
    let english = NativeConfiguration::legacy_locale_candidate("en", None)?;
    let american = NativeConfiguration::legacy_locale_candidate("en", Some("US"))?;
    let generic = NativeConfiguration::unqualified()?;
    if NativeConfiguration::legacy_locale_candidate("en-US", None).is_ok()
        || NativeConfiguration::legacy_locale_candidate("é", None).is_ok()
        || NativeConfiguration::legacy_locale_candidate("en", Some("001")).is_ok()
        || NativeConfiguration::legacy_locale_candidate("en", Some("U0")).is_ok()
    {
        return Ok(false);
    }
    if request.best_resource_match([&french]).is_some() {
        return Ok(false);
    }
    let uses = |value: Option<&NativeConfiguration>, expected: &NativeConfiguration| {
        value.is_some_and(|value| core::ptr::eq(value, expected))
    };
    Ok(uses(request.best_resource_match([&generic, &french, &english]), &english)
        && uses(request.best_resource_match([&english, &french, &american]), &american))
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
    panic_on_input: bool,
    panic_on_resume: bool,
    panic_on_save: bool,
    configuration: NativeConfigurationTracker,
    surface_fixture: Option<surface_fixture::Fixture>,
}
impl NativeActivityHandler for Demo {
    const MANAGE_INPUT: bool = !cfg!(feature = "unmanaged-lifecycle-fixture");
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
        let (finish_on_resume, finish_on_touch, panic_on_input, check_save, panic_on_resume, panic_on_save) = match unsafe { env.activity_intent(activity) }? {
            Some(intent) => (
                intent.bool_extra("lutinrs-native-finish", false)?,
                intent.bool_extra("lutinrs-native-finish-on-touch", false)?,
                intent.bool_extra("lutinrs-native-panic-on-input", false)?,
                intent.bool_extra("lutinrs-native-check-save", false)?,
                intent.bool_extra("lutinrs-native-panic-on-resume", false)?,
                intent.bool_extra("lutinrs-native-panic-on-save", false)?,
            ),
            None => (false, false, false, false, false, false),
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
        if !verify_resource_size_qualifiers().map_err(|_| NativeActivityError::AppRejected)? {
            return Err(NativeActivityError::AppRejected);
        }
        if let Ok(message) = CString::new(format!(
            "LutinRS native DP resource qualifiers verified instance={id}"
        )) {
            log(&message);
        }
        if !verify_resource_render_qualifiers().map_err(|_| NativeActivityError::AppRejected)? {
            return Err(NativeActivityError::AppRejected);
        }
        if let Ok(message) = CString::new(format!(
            "LutinRS native density and direction qualifiers verified instance={id}"
        )) {
            log(&message);
        }
        if !verify_legacy_locale_candidates().map_err(|_| NativeActivityError::AppRejected)? {
            return Err(NativeActivityError::AppRejected);
        }
        if let Ok(message) = CString::new(format!(
            "LutinRS native language and region resource candidates verified instance={id}"
        )) {
            log(&message);
        }
        log_instance(id, "create");
        if panic_on_resume || panic_on_save {
            let mode = if Self::MANAGE_INPUT { "managed" } else { "unmanaged" };
            if let Ok(message) = CString::new(format!(
                "LutinRS native lifecycle fixture input={mode} instance={id}"
            )) {
                log(&message);
            }
        }
        if let Some((source_pid, source_id)) = restored {
            if source_pid != std::process::id() && env.android_api_level()? >= 30 {
                start_exit_history_fixture(context, &env, activity, source_pid, id)?;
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
            panic_on_input,
            panic_on_resume,
            panic_on_save,
            configuration,
            surface_fixture: None,
        })
    }
    fn event(&mut self, ctx: &NativeActivityContext<'_>, event: ActivityEvent<'_>) {
        match event {
            ActivityEvent::Start => log_instance(self.id, "start"),
            ActivityEvent::Resume => {
                log_instance(self.id, "resume");
                if self.panic_on_resume {
                    log_lifecycle_fault(self.id, "resume", "entered");
                    panic!("disposable Activity resume fixture panic");
                }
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
        if self.panic_on_input && event.motion().is_some_and(|motion| motion.action() == MotionAction::Down) {
            log_input_fault(self.id, "entered");
            panic!("disposable input fixture panic");
        }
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
        log(c"LutinRS native input queue read error");
    }

    fn save_state(&mut self, _: &NativeActivityContext<'_>) -> Option<Vec<u8>> {
        log_instance(self.id, "save");
        Some(b"lutinrs-native-state".to_vec())
    }

    fn save_native_state(&mut self, ctx: &NativeActivityContext<'_>) -> Option<NativeSavedState> {
        if self.panic_on_save {
            log_lifecycle_fault(self.id, "save", "entered");
            panic!("disposable Activity save callback fixture panic");
        }
        if !self.check_save {
            return self.save_state(ctx)
                .and_then(|bytes| NativeSavedState::copy_from(&bytes));
        }
        const ABOVE_SEND_CAP: usize = 48 * 1024 + 1;
        if NativeSavedState::encode_with_budget(ABOVE_SEND_CAP, usize::MAX, |_| {
            panic!("writer ran above the native state send cap");
        }).is_some() {
            return None;
        }
        if let Ok(message) = CString::new(format!(
            "LutinRS refused oversized native saved state before encoder instance={}", self.id
        )) {
            log(&message);
        }
        const TEST_BUDGET: usize = 24;
        if NativeSavedState::encode_with_budget(TEST_BUDGET + 1, TEST_BUDGET, |_| {
            panic!("oversized save-state writer was called");
        }).is_some() {
            return None;
        }
        let state = NativeSavedState::encode_with_budget(24, TEST_BUDGET, |out| {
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
fn log_input_fault(instance: usize, stage: &str) {
    if let Ok(message) = CString::new(format!(
        "LutinRS synthetic input fault {stage} instance={instance}"
    )) {
        log(&message);
    }
}

fn log_lifecycle_fault(instance: usize, phase: &str, stage: &str) {
    if let Ok(message) = CString::new(format!(
        "LutinRS synthetic lifecycle fault {phase} {stage} instance={instance}"
    )) {
        log(&message);
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        if self.panic_on_resume {
            log_lifecycle_fault(self.id, "resume", "retired");
        }
        if self.panic_on_save {
            log_lifecycle_fault(self.id, "save", "retired");
        }
        if self.panic_on_input {
            log_input_fault(self.id, "retired");
        }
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

#[cfg(not(feature = "invalid-bootstrap-fixture"))]
rust_native_activity!(Demo);

#[cfg(feature = "invalid-bootstrap-fixture")]
/// Test-only Activity entry that replaces `rust_native_activity!` and passes
/// a deliberately invalid restore envelope (null buffer, positive size) so
/// the bridge's rejection path can be observed on a device.
///
/// # Safety
///
/// Only Android may call this, once, on the main thread, as the
/// `ANativeActivity_onCreate` entry with the live NDK `ANativeActivity`
/// pointer that no other bootstrap has claimed. The caller's saved-state
/// arguments are ignored; the null buffer passed on is rejected before any
/// read.
#[no_mangle]
pub unsafe extern "C" fn ANativeActivity_onCreate(
    activity: *mut core::ffi::c_void,
    _: *mut core::ffi::c_void,
    _: usize,
) {
    use lutin_android_bridge::native::{install_native_activity, NativeActivityError};
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: Android owns the live Activity on this thread. The
        // synthetic null restore buffer is rejected before any read.
        let result = unsafe { install_native_activity::<Demo>(activity, core::ptr::null_mut(), 1) };
        if matches!(result, Err(NativeActivityError::InvalidSavedState)) {
            log(c"LutinRS rejected a synthetic invalid restore envelope before installing callbacks");
        }
    }));
}
