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
type Callback = unsafe extern "C" fn(*mut c_void, i32);
type Headroom = unsafe extern "C" fn(*mut Manager, i32) -> f32;
struct Api {
    acquire: unsafe extern "C" fn() -> *mut Manager,
    release: unsafe extern "C" fn(*mut Manager),
    current: unsafe extern "C" fn(*mut Manager) -> i32,
    register: unsafe extern "C" fn(*mut Manager, Callback, *mut c_void) -> i32,
    unregister: unsafe extern "C" fn(*mut Manager, Callback, *mut c_void) -> i32,
    headroom: Option<Headroom>,
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
static API: OnceLock<Option<Api>> = OnceLock::new();
static NEXT_TOKEN: AtomicUsize = AtomicUsize::new(1);
static LISTENERS: OnceLock<Mutex<HashMap<usize, Weak<ThermalState>>>> = OnceLock::new();
static HEADROOM_LAST: Mutex<Option<Instant>> = Mutex::new(None);
fn listeners() -> &'static Mutex<HashMap<usize, Weak<ThermalState>>> {
    LISTENERS.get_or_init(|| Mutex::new(HashMap::new()))
}
fn api() -> Result<&'static Api, NativeThermalError> {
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
        let headroom = NonNull::new(unsafe {
            dlsym(handle.as_ptr(), c"AThermal_getThermalHeadroom".as_ptr())
        })
        .map(|p| unsafe { core::mem::transmute::<*mut c_void, Headroom>(p.as_ptr()) });
        let result = Api {
            acquire: get!(
                c"AThermal_acquireManager",
                unsafe extern "C" fn() -> *mut Manager
            ),
            release: get!(
                c"AThermal_releaseManager",
                unsafe extern "C" fn(*mut Manager)
            ),
            current: get!(
                c"AThermal_getCurrentThermalStatus",
                unsafe extern "C" fn(*mut Manager) -> i32
            ),
            register: get!(
                c"AThermal_registerThermalStatusListener",
                unsafe extern "C" fn(*mut Manager, Callback, *mut c_void) -> i32
            ),
            unregister: get!(
                c"AThermal_unregisterThermalStatusListener",
                unsafe extern "C" fn(*mut Manager, Callback, *mut c_void) -> i32
            ),
            headroom,
        };
        core::mem::forget(guard);
        Some(result)
    })
    .as_ref()
    .ok_or(NativeThermalError::Unavailable)
}
unsafe extern "C" fn changed(data: *mut c_void, status: i32) {
    // Opaque never-reused token, not a dereferenceable pointer. Removal
    // precedes final cleanup; an in-flight callback's upgraded Arc has a
    // packed closed bit that prevents late publication.
    let observer = listeners()
        .lock()
        .ok()
        .and_then(|map| map.get(&data.addr()).and_then(Weak::upgrade));
    if let Some(observer) = observer {
        observer.update(status);
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeThermalError {
    Unavailable,
    Closed,
    RegistryUnavailable,
    TokenExhausted,
    InvalidForecast,
    RateLimited,
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for NativeThermalError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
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
/// Native listener registration with exact callback/token identity and
/// explicit retryable removal. The app decides if/how to adapt workloads.
pub struct NativeThermalMonitor {
    api: &'static Api,
    manager: Option<NonNull<Manager>>,
    token: usize,
    attempted: bool,
    state: Arc<ThermalState>,
    _thread: PhantomData<Rc<()>>,
}
impl NativeThermalMonitor {
    pub fn open() -> Result<Self, NativeThermalError> {
        let api = api()?;
        let token = NEXT_TOKEN
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| NativeThermalError::TokenExhausted)?;
        let manager =
            NonNull::new(unsafe { (api.acquire)() }).ok_or(NativeThermalError::Unavailable)?;
        let state = Arc::new(ThermalState::new());
        let mut monitor = Self {
            api,
            manager: Some(manager),
            token,
            attempted: false,
            state,
            _thread: PhantomData,
        };
        // Initial query precedes listener registration, so it cannot
        // overwrite an already delivered newer event.
        let initial = unsafe { (api.current)(manager.as_ptr()) };
        if initial != -1 {
            monitor.state.update(initial);
        }
        listeners()
            .lock()
            .map_err(|_| NativeThermalError::RegistryUnavailable)?
            .insert(token, Arc::downgrade(&monitor.state));
        monitor.attempted = true;
        check("AThermal_registerThermalStatusListener", unsafe {
            (api.register)(manager.as_ptr(), changed, monitor.data())
        })?;
        Ok(monitor)
    }
    fn data(&self) -> *mut c_void {
        core::ptr::without_provenance_mut(self.token)
    }
    pub fn observer(&self) -> ThermalObserver {
        ThermalObserver(self.state.clone())
    }
    /// Explicit coarse device status query. Does not replace callback data.
    pub fn current_status(&self) -> Result<NativeThermalStatus, NativeThermalError> {
        let manager = self.manager.ok_or(NativeThermalError::Closed)?;
        Ok(unsafe { (self.api.current)(manager.as_ptr()) }.into())
    }
    /// Optional API31 estimate, rate limited per process (10 seconds).
    /// Does not automatically schedule polling. Values >1 are valid.
    pub fn headroom(&mut self, forecast_seconds: u8) -> Result<f32, NativeThermalError> {
        let manager = self.manager.ok_or(NativeThermalError::Closed)?;
        if forecast_seconds > 60 {
            return Err(NativeThermalError::InvalidForecast);
        }
        let headroom = self.api.headroom.ok_or(NativeThermalError::Unavailable)?;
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
        let value = unsafe { headroom(manager.as_ptr(), i32::from(forecast_seconds)) };
        if !value.is_finite() || value < 0.0 {
            Err(NativeThermalError::Unavailable)
        } else {
            Ok(value)
        }
    }
    fn disable_publication(&self) {
        self.state.close();
        if let Ok(mut map) = listeners().lock() {
            map.remove(&self.token);
        }
    }
    /// Explicitly remove the listener. Failure is reported and the same
    /// manager/callback remains available for a retry. Drop closes locally
    /// even if the platform returns an error.
    pub fn stop(&mut self) -> Result<(), NativeThermalError> {
        let Some(manager) = self.manager else {
            return Ok(());
        };
        if self.attempted {
            check("AThermal_unregisterThermalStatusListener", unsafe {
                (self.api.unregister)(manager.as_ptr(), changed, self.data())
            })?;
        }
        self.disable_publication();
        self.attempted = false;
        self.manager = None;
        unsafe {
            (self.api.release)(manager.as_ptr());
        }
        Ok(())
    }
}
impl Drop for NativeThermalMonitor {
    fn drop(&mut self) {
        self.disable_publication();
        if let Some(manager) = self.manager.take() {
            if self.attempted {
                unsafe {
                    (self.api.unregister)(manager.as_ptr(), changed, self.data());
                }
            }
            unsafe {
                (self.api.release)(manager.as_ptr());
            }
        }
    }
}
