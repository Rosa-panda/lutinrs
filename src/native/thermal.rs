//! Public NDK thermal observation, for app-owned workload adaptation.
//! No heating, power setting changes, background polling or private sensor access.
use super::thermal_state::{NativeThermalSnapshot, NativeThermalStatus, ThermalState};
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::NonNull,
    sync::atomic::{AtomicUsize, Ordering},
};
use std::{
    collections::HashMap,
    rc::Rc,
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};
#[repr(C)]
struct Manager {
    _opaque: [u8; 0],
}
#[repr(C)]
struct ThresholdAbi {
    headroom: f32,
    status: i32,
}
const _: () = {
    assert!(core::mem::size_of::<ThresholdAbi>() == 8);
    assert!(core::mem::offset_of!(ThresholdAbi, status) == 4);
};

type Thresholds = unsafe extern "C" fn(*mut Manager, *mut *const ThresholdAbi, *mut usize) -> i32;
type DeviceApi = unsafe extern "C" fn() -> i32;

fn threshold_api() -> Option<Thresholds> {
    static API: OnceLock<Option<Thresholds>> = OnceLock::new();
    *API.get_or_init(|| {
        super::image_reader::lookup_optional(
            c"libandroid.so",
            c"AThermal_getThermalHeadroomThresholds",
        )
        // SAFETY: exact public NDK API 35 threshold signature.
        .map(|p| unsafe { core::mem::transmute::<*mut c_void, Thresholds>(p.as_ptr()) })
    })
}
fn actual_device_api() -> Option<i32> {
    static API: OnceLock<Option<i32>> = OnceLock::new();
    *API.get_or_init(|| {
        let symbol =
            super::image_reader::lookup_optional(c"libc.so", c"android_get_device_api_level")?;
        // SAFETY: public Bionic runtime SDK query, not the app's target SDK.
        let query = unsafe { core::mem::transmute::<*mut c_void, DeviceApi>(symbol.as_ptr()) };
        let level = unsafe { query() };
        (level > 0).then_some(level)
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NativeThermalThresholdReport {
    ApiUnavailable,
    /// Newer NDK versions can change returned ownership. This API-35
    /// borrowed-array path is not used on those systems.
    DifferentArrayOwnership,
    DeviceUnavailable,
    Available(super::NativeThermalThresholds),
}
type Callback = unsafe extern "C" fn(*mut c_void, i32);
type Headroom = unsafe extern "C" fn(*mut Manager, i32) -> f32;
struct Api {
    acquire: unsafe extern "C" fn() -> *mut Manager,
    current: unsafe extern "C" fn(*mut Manager) -> i32,
    register: unsafe extern "C" fn(*mut Manager, Callback, *mut c_void) -> i32,
    headroom: Option<Headroom>,
}
#[repr(C)]
struct DlInfo {
    filename: *const c_char,
    base: *mut c_void,
    symbol_name: *const c_char,
    symbol_address: *mut c_void,
}
const RTLD_NOW: i32 = if cfg!(target_pointer_width = "64") {
    2
} else {
    0
};
const RTLD_NOLOAD: i32 = 4;
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
    fn dladdr(address: *const c_void, info: *mut DlInfo) -> i32;
}
static API: OnceLock<Option<Api>> = OnceLock::new();
static NEXT_TOKEN: AtomicUsize = AtomicUsize::new(1);
#[derive(Default)]
struct ListenerRegistry {
    latest: Option<i32>,
    observers: HashMap<usize, Weak<ThermalState>>,
}
static LISTENERS: OnceLock<Mutex<ListenerRegistry>> = OnceLock::new();
static HEADROOM_LAST: Mutex<Option<Instant>> = Mutex::new(None);
fn listeners() -> &'static Mutex<ListenerRegistry> {
    LISTENERS.get_or_init(|| Mutex::new(ListenerRegistry::default()))
}

struct ManagerHandle(NonNull<Manager>);
// SAFETY: the process owns one permanent handle. All explicit calls on it
// after construction take the mutex. Its native callback never uses it.
unsafe impl Send for ManagerHandle {}
struct ProcessThermal {
    api: &'static Api,
    manager: Mutex<ManagerHandle>,
}
static PROCESS: OnceLock<Result<ProcessThermal, NativeThermalError>> = OnceLock::new();
fn process() -> Result<&'static ProcessThermal, NativeThermalError> {
    PROCESS
        .get_or_init(|| {
            let api = api()?;
            // Hold an extra reference to the module containing our callback,
            // even if the embedding app unloads its own explicit reference.
            let pin = pin_callback_module()?;
            let Some(manager) = NonNull::new(unsafe { (api.acquire)() }) else {
                unsafe {
                    dlclose(pin.as_ptr());
                }
                return Err(NativeThermalError::Unavailable);
            };
            // Keep exactly one process-lifetime manager after attempting
            // registration. Activity teardown must not tear down Android's
            // shared native callback infrastructure.
            check("AThermal_registerThermalStatusListener", unsafe {
                (api.register)(manager.as_ptr(), changed, core::ptr::null_mut())
            })?;
            Ok(ProcessThermal {
                api,
                manager: Mutex::new(ManagerHandle(manager)),
            })
        })
        .as_ref()
        .map_err(|error| *error)
}
impl ProcessThermal {
    fn with_manager<T>(
        &self,
        call: impl FnOnce(*mut Manager) -> T,
    ) -> Result<T, NativeThermalError> {
        let manager = self
            .manager
            .lock()
            .map_err(|_| NativeThermalError::RegistryUnavailable)?;
        Ok(call(manager.0.as_ptr()))
    }
}
fn pin_callback_module() -> Result<NonNull<c_void>, NativeThermalError> {
    let mut info = core::mem::MaybeUninit::<DlInfo>::uninit();
    let found = unsafe { dladdr(changed as Callback as *const c_void, info.as_mut_ptr()) };
    if found == 0 {
        return Err(NativeThermalError::CallbackModuleUnavailable);
    }
    let info = unsafe { info.assume_init() };
    if info.filename.is_null() || info.base.is_null() {
        return Err(NativeThermalError::CallbackModuleUnavailable);
    }
    // No user-supplied path, no loading a new object. The returned reference
    // is intentionally held until process exit after registration is attempted.
    NonNull::new(unsafe { dlopen(info.filename, RTLD_NOW | RTLD_NOLOAD) })
        .ok_or(NativeThermalError::CallbackModuleUnavailable)
}
fn api() -> Result<&'static Api, NativeThermalError> {
    API.get_or_init(|| {
        let handle = NonNull::new(unsafe { dlopen(c"libandroid.so".as_ptr(), RTLD_NOW) })?;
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
        let headroom = NonNull::new(unsafe {
            dlsym(handle.as_ptr(), c"AThermal_getThermalHeadroom".as_ptr())
        })
        .map(|p| unsafe { core::mem::transmute::<*mut c_void, Headroom>(p.as_ptr()) });
        let result = Api {
            acquire: get!(
                c"AThermal_acquireManager",
                unsafe extern "C" fn() -> *mut Manager
            ),
            current: get!(
                c"AThermal_getCurrentThermalStatus",
                unsafe extern "C" fn(*mut Manager) -> i32
            ),
            register: get!(
                c"AThermal_registerThermalStatusListener",
                unsafe extern "C" fn(*mut Manager, Callback, *mut c_void) -> i32
            ),
            headroom,
        };
        core::mem::forget(guard);
        Some(result)
    })
    .as_ref()
    .ok_or(NativeThermalError::DeviceUnsupported { requires: "AThermal (Android 11, API 30)" })
}
unsafe extern "C" fn changed(_data: *mut c_void, status: i32) {
    // Static callback storage and only weak Rust observers. No app code,
    // manager call or native deregistration occurs on this callback thread.
    if let Ok(mut registry) = listeners().lock() {
        registry.latest = Some(status);
        registry.observers.retain(|_, weak| {
            if let Some(observer) = weak.upgrade() {
                observer.update(status);
                true
            } else {
                false
            }
        });
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum NativeThermalError {
    Unavailable,
    DeviceUnsupported { requires: &'static str },
    CallbackModuleUnavailable,
    Closed,
    RegistryUnavailable,
    TokenExhausted,
    NotificationIo { errno: Option<i32> },
    InvalidForecast,
    InvalidThresholdBuffer,
    InvalidThresholds(super::ThermalThresholdError),
    RateLimited,
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for NativeThermalError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unavailable => f.write_str("This device's thermal HAL gave no thermal manager or no valid headroom; run without thermal data"),
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::CallbackModuleUnavailable => f.write_str("The library could not pin its own module for the thermal callback; load lutinrs as a normal shared library"),
            Self::Closed => f.write_str("This thermal monitor was closed; open a new one"),
            Self::RegistryUnavailable => f.write_str("The thermal registry is unusable because a thread panicked while holding it; restart the process"),
            Self::TokenExhausted => f.write_str("The process used up its thermal monitor IDs; restart the process"),
            Self::NotificationIo { errno: Some(code) } => write!(f, "Creating the thermal notification fd failed (errno {code}); close unused fds and retry"),
            Self::NotificationIo { errno: None } => f.write_str("Creating the thermal notification fd failed; close unused fds and retry"),
            Self::InvalidForecast => f.write_str("Pass a headroom forecast of 0 to 60 seconds"),
            Self::InvalidThresholdBuffer => f.write_str("Android returned a malformed headroom threshold list; treat thresholds as unreported"),
            Self::InvalidThresholds(error) => core::fmt::Display::fmt(error, f),
            Self::RateLimited => f.write_str("Android allows one headroom read per 10 seconds; reuse the last value until then"),
            Self::Native { operation, code } => write!(f, "{operation} failed with code {code}; keep the last known thermal status"),
        }
    }
}
impl std::error::Error for NativeThermalError {}
fn check(operation: &'static str, code: i32) -> Result<(), NativeThermalError> {
    if code == 0 {
        Ok(())
    } else {
        Err(NativeThermalError::Native { operation, code })
    }
}
/// Read-only app-owned snapshot handle; does not retain the native manager.
#[derive(Clone)]
pub struct ThermalObserver(Arc<ThermalState>);
impl ThermalObserver {
    pub fn snapshot(&self) -> NativeThermalSnapshot {
        self.0.snapshot()
    }
}
/// Result of a bounded wait on one app-owned thermal subscription.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThermalNotificationWait {
    Updated(NativeThermalSnapshot),
    Cancelled,
    TimedOut,
}

/// Single read-side readiness owner for a thermal monitor. Readiness
/// coalesces changes: consume the latest snapshot, not an event per level.
pub struct ThermalNotifications {
    state: Arc<ThermalState>,
    counter: super::NativeEventCounter,
}
impl ThermalNotifications {
    /// Register the clone for read readiness. Drain only through this
    /// object; repeated registration of clones is not another subscriber.
    pub fn try_clone_poll_fd(&self) -> std::io::Result<std::os::fd::OwnedFd> {
        self.counter.try_clone_poll_fd()
    }

    /// Drain readiness, then read the latest snapshot. A status arriving
    /// concurrently can leave another hint for the same snapshot. If wake
    /// signalling fails, the usual read-only observer remains usable.
    pub fn try_take_latest(&mut self) -> std::io::Result<Option<NativeThermalSnapshot>> {
        if let Some(error) = self.state.notification_error() {
            return Err(error);
        }
        let pending = self.counter.try_take()?.is_some();
        if let Some(error) = self.state.notification_error() {
            return Err(error);
        }
        Ok(pending.then(|| self.state.snapshot()))
    }

    /// Block only the calling app worker until the budget expires. If both
    /// signals are ready in the same native observation, cancellation wins
    /// and neither signal is consumed. Drain cancellation explicitly before
    /// waiting again. A concurrent status update can produce another hint
    /// for the latest snapshot; this is not a history of status events.
    pub fn wait_latest_cancellable(
        &mut self,
        timeout: Duration,
        cancellation: &super::NativeEventCounter,
    ) -> std::io::Result<ThermalNotificationWait> {
        use super::NativeCounterWait;
        if let Some(error) = self.state.notification_error() {
            return Err(error);
        }
        let outcome = self.counter.wait_take_cancellable(timeout, cancellation)?;
        if let Some(error) = self.state.notification_error() {
            return Err(error);
        }
        Ok(match outcome {
            NativeCounterWait::Count(_) => ThermalNotificationWait::Updated(self.state.snapshot()),
            NativeCounterWait::Cancelled => ThermalNotificationWait::Cancelled,
            NativeCounterWait::TimedOut => ThermalNotificationWait::TimedOut,
        })
    }
}

/// An app-owned subscription to one process-lifetime public NDK listener.
/// Closing a monitor stops its Rust delivery, not the global service callback.
pub struct NativeThermalMonitor {
    process: &'static ProcessThermal,
    running: bool,
    token: usize,
    state: Arc<ThermalState>,
    _thread: PhantomData<Rc<()>>,
}
impl NativeThermalMonitor {
    pub fn open() -> Result<Self, NativeThermalError> {
        Self::open_state(Arc::new(ThermalState::new()))
    }

    /// Opt into an app-owned nonblocking readiness descriptor. The seeded
    /// snapshot (if available), subsequent distinct states, and the first
    /// close can make it readable; no polling thread is created.
    pub fn open_with_notifications() -> Result<(Self, ThermalNotifications), NativeThermalError> {
        let (state, counter) = ThermalState::new_notifying()
            .map_err(|error| NativeThermalError::NotificationIo { errno: error.raw_os_error() })?;
        let state = Arc::new(state);
        let monitor = Self::open_state(state.clone())?;
        Ok((monitor, ThermalNotifications { state, counter }))
    }

    fn open_state(state: Arc<ThermalState>) -> Result<Self, NativeThermalError> {
        let process = process()?;
        let token = NEXT_TOKEN
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| NativeThermalError::TokenExhausted)?;
        let initial = process.with_manager(|manager| unsafe { (process.api.current)(manager) })?;
        let mut registry = listeners()
            .lock()
            .map_err(|_| NativeThermalError::RegistryUnavailable)?;
        // Serialize seeded state with publication. An already delivered
        // event takes precedence over the query performed before this lock.
        if let Some(status) = registry
            .latest
            .or_else(|| (initial != -1).then_some(initial))
        {
            state.update(status);
        }
        registry.observers.insert(token, Arc::downgrade(&state));
        Ok(Self {
            process,
            running: true,
            token,
            state,
            _thread: PhantomData,
        })
    }
    pub fn observer(&self) -> ThermalObserver {
        ThermalObserver(self.state.clone())
    }
    /// Explicit coarse device status query. Does not replace callback data.
    pub fn current_status(&self) -> Result<NativeThermalStatus, NativeThermalError> {
        if !self.running {
            return Err(NativeThermalError::Closed);
        }
        self.process
            .with_manager(|manager| unsafe { (self.process.api.current)(manager).into() })
    }
    /// Optional API31 estimate, rate limited per process (10 seconds).
    /// Does not automatically schedule polling. Values >1 are valid.
    pub fn headroom(&mut self, forecast_seconds: u8) -> Result<f32, NativeThermalError> {
        if !self.running {
            return Err(NativeThermalError::Closed);
        }
        if forecast_seconds > 60 {
            return Err(NativeThermalError::InvalidForecast);
        }
        let headroom = self
            .process
            .api
            .headroom
            .ok_or(NativeThermalError::DeviceUnsupported {
                requires: "AThermal_getThermalHeadroom (Android 12, API 31)",
            })?;
        {
            let mut last = HEADROOM_LAST
                .lock()
                .map_err(|_| NativeThermalError::RegistryUnavailable)?;
            let now = Instant::now();
            if last.is_some_and(|previous| now.duration_since(previous) < Duration::from_secs(10)) {
                return Err(NativeThermalError::RateLimited);
            }
            *last = Some(now);
        }
        let value = self
            .process
            .with_manager(|manager| unsafe { headroom(manager, i32::from(forecast_seconds)) })?;
        if !value.is_finite() || value < 0.0 {
            Err(NativeThermalError::Unavailable)
        } else {
            Ok(value)
        }
    }
    /// Read a checked snapshot through the Android 15 (API 35) manager-
    /// owned array contract. No pointer escapes the manager lock and the
    /// cached platform array is never freed by Rust. Android 16 or later
    /// can return caller-owned arrays and uses a separate contract.
    pub fn thresholds(&self) -> Result<NativeThermalThresholdReport, NativeThermalError> {
        use NativeThermalThresholdReport as Report;
        if !self.running {
            return Err(NativeThermalError::Closed);
        }
        match actual_device_api() {
            Some(35) => {}
            Some(36..) => return Ok(Report::DifferentArrayOwnership),
            _ => return Ok(Report::ApiUnavailable),
        }
        let Some(get) = threshold_api() else {
            return Ok(Report::ApiUnavailable);
        };
        self.process.with_manager(|manager| {
            let mut values = core::ptr::null();
            let mut count = 0usize;
            // SAFETY: actual SDK is 35, native process manager held through
            // the call, with writable exact output pointers.
            let code = unsafe { get(manager, &mut values, &mut count) };
            if code == 38 || code == -38 {
                // ENOSYS: current system does not provide thresholds.
                return Ok(Report::DeviceUnavailable);
            }
            check("AThermal_getThermalHeadroomThresholds", code)?;
            if count == 0 {
                return Ok(Report::DeviceUnavailable);
            }
            if count > 7 || values.is_null() || !values.is_aligned() {
                return Err(NativeThermalError::InvalidThresholdBuffer);
            }
            // SAFETY: API 35 owns the published immutable threshold array,
            // count is bounded and alive under the manager. Copy the values.
            let rows = unsafe { core::slice::from_raw_parts(values, count) };
            let table = super::NativeThermalThresholds::from_android_15_rows(
                rows.iter().map(|row| (row.status.into(), row.headroom)),
            )
            .map_err(NativeThermalError::InvalidThresholds)?;
            Ok(table.map_or(Report::DeviceUnavailable, Report::Available))
        })?
    }

    /// Stop delivering status to this observer and freeze its snapshot.
    /// The one native process listener is intentionally kept alive.
    pub fn stop(&mut self) -> Result<(), NativeThermalError> {
        if self.running {
            self.running = false;
            // Serialize close delivery with the process listener so nothing
            // can publish another notification after this closed hint.
            if let Ok(mut registry) = listeners().lock() {
                self.state.close();
                registry.observers.remove(&self.token);
            } else {
                self.state.close();
            }
        }
        Ok(())
    }
}
impl Drop for NativeThermalMonitor {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
