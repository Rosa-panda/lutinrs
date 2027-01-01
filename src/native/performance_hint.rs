//! Public Android Dynamic Performance Framework for an app's own current
//! thread. Hints are advisory, not CPU-frequency changes, boosts or overrides.
use super::NativeWorkBreakdown;
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::NonNull,
};
use std::{rc::Rc, sync::OnceLock, time::Duration};

#[repr(C)]
struct Manager {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Session {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Work {
    _opaque: [u8; 0],
}
type WorkSetter = unsafe extern "C" fn(*mut Work, i64);
struct StructuredApi {
    create: unsafe extern "C" fn() -> *mut Work,
    release: unsafe extern "C" fn(*mut Work),
    start: WorkSetter,
    elapsed: WorkSetter,
    cpu: WorkSetter,
    gpu: WorkSetter,
    report: unsafe extern "C" fn(*mut Session, *mut Work) -> i32,
}
struct WorkSlot {
    raw: NonNull<Work>,
    api: &'static StructuredApi,
}
impl Drop for WorkSlot {
    fn drop(&mut self) {
        // SAFETY: this slot owns exactly one NDK work structure.
        unsafe { (self.api.release)(self.raw.as_ptr()) };
    }
}
fn structured_api() -> Option<&'static StructuredApi> {
    static API: OnceLock<Option<StructuredApi>> = OnceLock::new();
    API.get_or_init(|| {
        macro_rules! get {
            ($name:expr, $kind:ty) => {{
                let symbol = super::image_reader::lookup_optional(c"libandroid.so", $name)?;
                // SAFETY: each symbol is a fixed public API-35 NDK function
                // with its exact header-checked ABI.
                unsafe { core::mem::transmute::<*mut c_void, $kind>(symbol.as_ptr()) }
            }};
        }
        Some(StructuredApi {
            create: get!(c"AWorkDuration_create", unsafe extern "C" fn() -> *mut Work),
            release: get!(c"AWorkDuration_release", unsafe extern "C" fn(*mut Work)),
            start: get!(
                c"AWorkDuration_setWorkPeriodStartTimestampNanos",
                WorkSetter
            ),
            elapsed: get!(c"AWorkDuration_setActualTotalDurationNanos", WorkSetter),
            cpu: get!(c"AWorkDuration_setActualCpuDurationNanos", WorkSetter),
            gpu: get!(c"AWorkDuration_setActualGpuDurationNanos", WorkSetter),
            report: get!(
                c"APerformanceHint_reportActualWorkDuration2",
                unsafe extern "C" fn(*mut Session, *mut Work) -> i32
            ),
        })
    })
    .as_ref()
}
type SetPowerPreference = unsafe extern "C" fn(*mut Session, bool) -> i32;
fn power_preference_api() -> Option<SetPowerPreference> {
    static API: OnceLock<Option<SetPowerPreference>> = OnceLock::new();
    *API.get_or_init(|| {
        super::image_reader::lookup_optional(
            c"libandroid.so",
            c"APerformanceHint_setPreferPowerEfficiency",
        )
        // SAFETY: fixed public API-35 symbol with the header-checked bool ABI.
        .map(|ptr| unsafe { core::mem::transmute::<*mut c_void, SetPowerPreference>(ptr.as_ptr()) })
    })
}

type SetOwnedWorkers = unsafe extern "C" fn(*mut Session, *const i32, usize) -> i32;
fn set_owned_workers_api() -> Option<SetOwnedWorkers> {
    static API: OnceLock<Option<SetOwnedWorkers>> = OnceLock::new();
    *API.get_or_init(|| {
        super::image_reader::lookup_optional(c"libandroid.so", c"APerformanceHint_setThreads")
            // SAFETY: fixed public API34 NDK symbol checked with the NDK header.
            .map(|ptr| unsafe {
                core::mem::transmute::<*mut c_void, SetOwnedWorkers>(ptr.as_ptr())
            })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintPowerPreference {
    Default,
    PreferEfficiency,
}

struct Api {
    manager: unsafe extern "C" fn() -> *mut Manager,
    create: unsafe extern "C" fn(*mut Manager, *const i32, usize, i64) -> *mut Session,
    preferred: unsafe extern "C" fn(*mut Manager) -> i64,
    target: unsafe extern "C" fn(*mut Session, i64) -> i32,
    report: unsafe extern "C" fn(*mut Session, i64) -> i32,
    close: unsafe extern "C" fn(*mut Session),
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
unsafe extern "C" {
    fn gettid() -> i32;
}
static API: OnceLock<Option<Api>> = OnceLock::new();
fn api() -> Result<&'static Api, PerformanceHintError> {
    API.get_or_init(|| {
        let handle = NonNull::new(unsafe { dlopen(c"libandroid.so".as_ptr(), 2) })?;
        struct Guard(NonNull<c_void>);
        impl Drop for Guard {
            fn drop(&mut self) {
                unsafe {
                    dlclose(self.0.as_ptr());
                }
            }
        }
        let guard = Guard(handle);
        macro_rules! get {
            ($name:expr, $kind:ty) => {{
                let symbol = NonNull::new(unsafe { dlsym(handle.as_ptr(), $name.as_ptr()) })?;
                unsafe { core::mem::transmute::<*mut c_void, $kind>(symbol.as_ptr()) }
            }};
        }
        let result = Api {
            manager: get!(
                c"APerformanceHint_getManager",
                unsafe extern "C" fn() -> *mut Manager
            ),
            create: get!(
                c"APerformanceHint_createSession",
                unsafe extern "C" fn(*mut Manager, *const i32, usize, i64) -> *mut Session
            ),
            preferred: get!(
                c"APerformanceHint_getPreferredUpdateRateNanos",
                unsafe extern "C" fn(*mut Manager) -> i64
            ),
            target: get!(
                c"APerformanceHint_updateTargetWorkDuration",
                unsafe extern "C" fn(*mut Session, i64) -> i32
            ),
            report: get!(
                c"APerformanceHint_reportActualWorkDuration",
                unsafe extern "C" fn(*mut Session, i64) -> i32
            ),
            close: get!(
                c"APerformanceHint_closeSession",
                unsafe extern "C" fn(*mut Session)
            ),
        };
        core::mem::forget(guard);
        Some(result)
    })
    .as_ref()
    .ok_or(PerformanceHintError::DeviceUnsupported { requires: "APerformanceHint (Android 12, API 31)" })
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PerformanceHintError {
    Unavailable,
    DeviceUnsupported { requires: &'static str },
    InvalidDuration,
    InvalidWorkerGroup,
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for PerformanceHintError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unavailable => f.write_str("This device's power HAL offers no performance hint sessions; run without hints"),
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::InvalidDuration => f.write_str("Pass a work duration greater than zero that fits in i64 nanoseconds"),
            Self::InvalidWorkerGroup => f.write_str("Pass 1 to 8 workers and no worker twice"),
            Self::Native { operation, code } => write!(f, "{operation} failed with code {code}; keep using the session without this report, or recreate it"),
        }
    }
}
impl std::error::Error for PerformanceHintError {}
fn nanos(duration: Duration) -> Result<i64, PerformanceHintError> {
    let value =
        i64::try_from(duration.as_nanos()).map_err(|_| PerformanceHintError::InvalidDuration)?;
    if value <= 0 {
        Err(PerformanceHintError::InvalidDuration)
    } else {
        Ok(value)
    }
}
fn check(operation: &'static str, code: i32) -> Result<(), PerformanceHintError> {
    if code == 0 {
        Ok(())
    } else {
        Err(PerformanceHintError::Native { operation, code })
    }
}
/// A live app-thread token, with no public numeric thread ID.
#[derive(Clone, Copy)]
pub struct AppHintWorker<'worker> {
    thread: i32,
    _lifetime: &'worker (),
}

/// Supply a live token only while this caller is on the current app thread.
/// A nested scoped child can receive it; it cannot be saved to use after
/// this closure returns or sent to a detached worker.
pub fn with_current_hint_worker<R>(
    run: impl for<'worker> FnOnce(AppHintWorker<'worker>) -> R,
) -> Result<R, PerformanceHintError> {
    let thread = unsafe { gettid() };
    if thread <= 0 {
        return Err(PerformanceHintError::Unavailable);
    }
    let alive = ();
    Ok(run(AppHintWorker {
        thread,
        _lifetime: &alive,
    }))
}

/// An app-owned, native multi-thread hint session. The worker lifetimes
/// outlast this handle. This owner is not exported as a mutable single-thread
/// session, which would lose that lifetime guarantee.
pub struct AppHintWorkerGroup<'workers> {
    session: PerformanceHintSession,
    count: usize,
    _workers: PhantomData<&'workers ()>,
}

fn distinct_worker_ids(workers: &[AppHintWorker<'_>]) -> Result<[i32; 8], PerformanceHintError> {
    let mut ids = [0; 8];
    if workers.is_empty() || workers.len() > ids.len() {
        return Err(PerformanceHintError::InvalidWorkerGroup);
    }
    for (i, worker) in workers.iter().enumerate() {
        if ids[..i].contains(&worker.thread) {
            return Err(PerformanceHintError::InvalidWorkerGroup);
        }
        ids[i] = worker.thread;
    }
    Ok(ids)
}

impl<'workers> AppHintWorkerGroup<'workers> {
    /// Create a fixed group of 1–8 currently scoped app workers. Duplicates
    /// fail before reaching Android. The caller controls the measured work;
    /// the platform owns all scheduling decisions and can refuse the session.
    pub fn new(
        workers: &[AppHintWorker<'workers>],
        target: Duration,
    ) -> Result<Self, PerformanceHintError> {
        let ids = distinct_worker_ids(workers)?;
        Ok(Self {
            session: PerformanceHintSession::create_for_owned_workers(
                &ids[..workers.len()],
                target,
            )?,
            count: workers.len(),
            _workers: PhantomData,
        })
    }

    /// Move an existing app-owned native session to a new scoped worker
    /// set. On success its target, report record and preference
    /// stay with the same native owner. Any error closes this consumed
    /// group rather than exposing a session with uncertain worker identity.
    pub fn replace_workers<'replacement>(
        self,
        workers: &[AppHintWorker<'replacement>],
    ) -> Result<AppHintWorkerGroup<'replacement>, PerformanceHintError> {
        let ids = distinct_worker_ids(workers)?;
        let set = set_owned_workers_api().ok_or(PerformanceHintError::DeviceUnsupported { requires: "APerformanceHint_setThreads (Android 14, API 34)" })?;
        // SAFETY: both old and replacement workers are still live. Only the
        // new lifetime is attached to a session after confirmed native success.
        check("APerformanceHint_setThreads", unsafe {
            set(self.session.raw.as_ptr(), ids.as_ptr(), workers.len())
        })?;
        Ok(AppHintWorkerGroup {
            session: self.session,
            count: workers.len(),
            _workers: PhantomData,
        })
    }

    pub fn worker_count(&self) -> usize {
        self.count
    }
    pub fn target_duration(&self) -> Duration {
        self.session.target_duration()
    }
    pub fn preferred_update_interval(&self) -> Option<Duration> {
        self.session.preferred_update_interval()
    }

    pub fn update_target(&mut self, target: Duration) -> Result<(), PerformanceHintError> {
        self.session.update_target(target)
    }
    pub fn report_actual(&mut self, actual: Duration) -> Result<(), PerformanceHintError> {
        self.session.report_actual(actual)
    }
    pub fn report_breakdown(
        &mut self,
        completed: NativeWorkBreakdown,
    ) -> Result<(), PerformanceHintError> {
        self.session.report_breakdown(completed)
    }
    pub fn set_power_preference(
        &mut self,
        preference: HintPowerPreference,
    ) -> Result<(), PerformanceHintError> {
        self.session.set_power_preference(preference)
    }
}

/// Old name of [`PerformanceHintSession`].
#[deprecated(note = "renamed to PerformanceHintSession")]
pub type AppPerformanceHintSession = PerformanceHintSession;

/// Explicit scoped hints for the current application rendering/work thread.
/// No foreign thread IDs are accepted. No automatic update loop or claim
/// of actual CPU/GPU performance. The caller supplies measured durations.
#[doc(alias = "APerformanceHintSession")]
#[doc(alias = "AppPerformanceHintSession")]
pub struct PerformanceHintSession {
    api: &'static Api,
    raw: NonNull<Session>,
    target_ns: i64,
    preferred: Option<Duration>,
    structured: Option<WorkSlot>,
    power_preference: Option<HintPowerPreference>,
    _thread: PhantomData<Rc<()>>,
}
impl PerformanceHintSession {
    pub fn for_current_thread(target: Duration) -> Result<Self, PerformanceHintError> {
        let thread = unsafe { gettid() };
        if thread <= 0 {
            return Err(PerformanceHintError::Unavailable);
        }
        Self::create_for_owned_workers(&[thread], target)
    }

    fn create_for_owned_workers(
        workers: &[i32],
        target: Duration,
    ) -> Result<Self, PerformanceHintError> {
        let target_ns = nanos(target)?;
        let api = api()?;
        let manager =
            NonNull::new(unsafe { (api.manager)() }).ok_or(PerformanceHintError::Unavailable)?;
        // Only private callers can provide IDs; all come from a live Rust
        // caller or scoped app worker token, never an external target.
        let raw = NonNull::new(unsafe {
            (api.create)(manager.as_ptr(), workers.as_ptr(), workers.len(), target_ns)
        })
        .ok_or(PerformanceHintError::Unavailable)?;
        let preferred = unsafe { (api.preferred)(manager.as_ptr()) };
        let preferred = u64::try_from(preferred)
            .ok()
            .filter(|value| *value > 0)
            .map(Duration::from_nanos);
        Ok(Self {
            api,
            raw,
            target_ns,
            preferred,
            structured: None,
            power_preference: None,
            _thread: PhantomData,
        })
    }
    pub fn preferred_update_interval(&self) -> Option<Duration> {
        self.preferred
    }
    /// Skip unchanged targets; commit the new local target only after the
    /// platform succeeds. Does not force a CPU operating point.
    pub fn update_target(&mut self, target: Duration) -> Result<(), PerformanceHintError> {
        let value = nanos(target)?;
        if value != self.target_ns {
            check("APerformanceHint_updateTargetWorkDuration", unsafe {
                (self.api.target)(self.raw.as_ptr(), value)
            })?;
            self.target_ns = value;
        }
        Ok(())
    }
    /// Report an actual previously completed cycle. The platform retains
    /// control of scheduling; no synthetic feedback or artificial load.
    pub fn report_actual(&mut self, actual: Duration) -> Result<(), PerformanceHintError> {
        let value = nanos(actual)?;
        check("APerformanceHint_reportActualWorkDuration", unsafe {
            (self.api.report)(self.raw.as_ptr(), value)
        })
    }
    /// Submit already measured timing to the existing app-owned session
    /// through API 35's structured NDK report. One native record is reused
    /// per session; unmeasured components stay zero. This does not request
    /// CPU boosts or infer a GPU duration from a wall-clock sample.
    pub fn report_breakdown(
        &mut self,
        completed: NativeWorkBreakdown,
    ) -> Result<(), PerformanceHintError> {
        if self.structured.is_none() {
            let api = structured_api().ok_or(PerformanceHintError::DeviceUnsupported { requires: "AWorkDuration (Android 15, API 35)" })?;
            let raw = NonNull::new(unsafe { (api.create)() })
                .ok_or(PerformanceHintError::Native { operation: "AWorkDuration_create", code: 0 })?;
            self.structured = Some(WorkSlot { raw, api });
        }
        let slot = self
            .structured
            .as_mut()
            .ok_or(PerformanceHintError::DeviceUnsupported { requires: "AWorkDuration (Android 15, API 35)" })?;
        // SAFETY: the session owns its sole private work record. All fields
        // are rewritten from a checked completed sample before reporting.
        let result = unsafe {
            (slot.api.start)(slot.raw.as_ptr(), completed.start_ns);
            (slot.api.elapsed)(slot.raw.as_ptr(), completed.elapsed_ns);
            (slot.api.cpu)(slot.raw.as_ptr(), completed.cpu_ns);
            (slot.api.gpu)(slot.raw.as_ptr(), completed.gpu_ns);
            (slot.api.report)(self.raw.as_ptr(), slot.raw.as_ptr())
        };
        check("APerformanceHint_reportActualWorkDuration2", result)
    }

    /// The last preference accepted by Android for this session. Before a
    /// successful call this is unknown; it is never a read of CPU policy.
    pub fn last_power_preference(&self) -> Option<HintPowerPreference> {
        self.power_preference
    }

    /// Explicit native API-35 advisory mode for this app session. A same
    /// accepted request is idempotent. Platform failure preserves the last
    /// acknowledged value; no other app or CPU frequency is controlled.
    pub fn set_power_preference(
        &mut self,
        preference: HintPowerPreference,
    ) -> Result<(), PerformanceHintError> {
        if self.power_preference == Some(preference) {
            return Ok(());
        }
        let set = power_preference_api().ok_or(PerformanceHintError::DeviceUnsupported { requires: "APerformanceHint_setPreferPowerEfficiency (Android 15, API 35)" })?;
        // SAFETY: live owned session, caller chose the current app's mode.
        check("APerformanceHint_setPreferPowerEfficiency", unsafe {
            set(
                self.raw.as_ptr(),
                preference == HintPowerPreference::PreferEfficiency,
            )
        })?;
        self.power_preference = Some(preference);
        Ok(())
    }

    pub fn target_duration(&self) -> Duration {
        Duration::from_nanos(self.target_ns as u64)
    }
}
impl Drop for PerformanceHintSession {
    fn drop(&mut self) {
        unsafe {
            (self.api.close)(self.raw.as_ptr());
        }
    }
}
