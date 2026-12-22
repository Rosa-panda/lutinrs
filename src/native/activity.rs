//! Direct ANativeActivity ABI and Rust-owned main-thread lifecycle state.
//! The application chooses its rendering/input/audio worker ownership.
use crate::raw::{Env, Vm};
use core::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::{self, NonNull},
};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
};

#[repr(C)]
struct RawActivity {
    callbacks: *mut CallbackTable,
    vm: *mut c_void,
    env: *mut c_void,
    clazz: *mut c_void,
    internal_data_path: *const c_char,
    external_data_path: *const c_char,
    sdk_version: i32,
    instance: *mut c_void,
    asset_manager: *mut c_void,
    obb_path: *const c_char,
}
type ActivityCb = unsafe extern "C" fn(*mut RawActivity);
type WindowCb = unsafe extern "C" fn(*mut RawActivity, *mut c_void);
type QueueCb = unsafe extern "C" fn(*mut RawActivity, *mut c_void);
#[repr(C)]
struct RawRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
struct CallbackTable {
    on_start: Option<ActivityCb>,
    on_resume: Option<ActivityCb>,
    on_save_instance_state:
        Option<unsafe extern "C" fn(*mut RawActivity, *mut usize) -> *mut c_void>,
    on_pause: Option<ActivityCb>,
    on_stop: Option<ActivityCb>,
    on_destroy: Option<ActivityCb>,
    on_window_focus: Option<unsafe extern "C" fn(*mut RawActivity, i32)>,
    on_window_created: Option<WindowCb>,
    on_window_resized: Option<WindowCb>,
    on_window_redraw: Option<WindowCb>,
    on_window_destroyed: Option<WindowCb>,
    on_input_created: Option<QueueCb>,
    on_input_destroyed: Option<QueueCb>,
    on_content_rect: Option<unsafe extern "C" fn(*mut RawActivity, *const RawRect)>,
    on_config_changed: Option<ActivityCb>,
    on_low_memory: Option<ActivityCb>,
}
const _: () = {
    assert!(core::mem::size_of::<CallbackTable>() == 16 * core::mem::size_of::<usize>());
    assert!(core::mem::offset_of!(RawActivity, instance) == 7 * core::mem::size_of::<usize>());
    assert!(core::mem::size_of::<RawActivity>() == 10 * core::mem::size_of::<usize>());
};
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeActivity_finish(activity: *mut RawActivity);
}
#[link(name = "c")]
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
}
const MAX_SAVED: usize = 1 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeActivityError {
    NullActivity,
    NullCallbacks,
    NullAssetManager,
    AlreadyInstalled,
    InvalidSavedState,
    AppRejected,
    Panicked,
    Destroyed,
    Jni(crate::raw::Error),
}
impl core::fmt::Display for NativeActivityError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for NativeActivityError {}
impl From<crate::raw::Error> for NativeActivityError {
    fn from(e: crate::raw::Error) -> Self {
        Self::Jni(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceEvent {
    Created,
    Resized,
    RedrawNeeded,
    Destroyed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputQueueEvent {
    Created,
    Destroyed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
/// Raw platform-provided window input, scoped to the app's native callback.
/// To retain beyond the callback see NativeWindow::retain_raw and stop every
/// renderer before returning from the Destroyed window event.
pub struct ActivityWindow<'frame> {
    raw: NonNull<c_void>,
    _scope: PhantomData<&'frame ()>,
}
impl ActivityWindow<'_> {
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.raw
    }
}
pub struct ActivityInputQueue<'frame> {
    raw: NonNull<c_void>,
    _scope: PhantomData<&'frame ()>,
}
impl ActivityInputQueue<'_> {
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.raw
    }
}
/// Each callback is scoped to this app's live main-thread NativeActivity.
/// No callback observes another application's state.
pub enum ActivityEvent<'frame> {
    Start,
    Resume,
    Pause,
    Stop,
    Destroy,
    WindowFocus(bool),
    ConfigurationChanged,
    LowMemory,
    Surface(SurfaceEvent, ActivityWindow<'frame>),
    InputQueue(InputQueueEvent, ActivityInputQueue<'frame>),
    ContentRect(ContentRect),
}
pub struct NativeActivityContext<'frame> {
    raw: NonNull<RawActivity>,
    alive: &'frame Cell<bool>,
    _thread: PhantomData<Rc<()>>,
}
impl NativeActivityContext<'_> {
    fn check(&self) -> Result<&RawActivity, NativeActivityError> {
        if !self.alive.get() {
            return Err(NativeActivityError::Destroyed);
        }
        // SAFETY: this callback frame owns a live platform Activity, and
        // Destroy marks alive false before handing ownership back.
        Ok(unsafe { self.raw.as_ref() })
    }
    pub fn sdk_version(&self) -> Result<i32, NativeActivityError> {
        Ok(self.check()?.sdk_version)
    }
    /// Borrow the Activity's own public native asset manager directly.
    /// No JVM lookup or reference creation is required.
    pub fn assets(&self) -> Result<crate::raw::android::NativeAssets<'_>, NativeActivityError> {
        let manager = NonNull::new(self.check()?.asset_manager)
            .ok_or(NativeActivityError::NullAssetManager)?;
        // SAFETY: ANativeActivity owns assetManager throughout this live callback.
        Ok(unsafe { crate::raw::android::NativeAssets::from_activity(manager) })
    }
    /// Scoped JNI main-thread environment. Never store it across callbacks.
    pub fn env(&self) -> Result<Env<'_>, NativeActivityError> {
        let raw = self.check()?.env;
        Ok(unsafe { Env::from_raw(raw) }?)
    }
    /// Borrow this callback's app Activity object reference.
    pub fn activity(&self) -> Result<NonNull<c_void>, NativeActivityError> {
        NonNull::new(self.check()?.clazz).ok_or(NativeActivityError::NullActivity)
    }
    /// Scoped handle to the same live VM. Use explicit attachment APIs for
    /// app-owned worker threads. This borrow cannot outlive the callback.
    pub fn vm(&self) -> Result<Vm<'_>, NativeActivityError> {
        Ok(unsafe { Vm::from_raw(self.check()?.vm) }?)
    }
    /// Request that Android finish this app Activity normally.
    pub fn finish(&self) -> Result<(), NativeActivityError> {
        self.check()?;
        unsafe { ANativeActivity_finish(self.raw.as_ptr()) };
        Ok(())
    }
}

/// Application-defined Rust state, with no UI toolkit requirement.
/// Lifecycle handlers run on Android's main thread. Long-lived work should
/// be assigned to app-owned workers; window/input destruction must be
/// synchronized before returning from their destruction callbacks.
pub trait NativeActivityHandler: Sized + 'static {
    fn create(
        context: &NativeActivityContext<'_>,
        saved_state: &[u8],
    ) -> Result<Self, NativeActivityError>;
    fn event(&mut self, context: &NativeActivityContext<'_>, event: ActivityEvent<'_>);
    /// Persist bytes only, never pointers/file descriptors. The framework
    /// receives a separate C malloc allocation (bounded to MAX_SAVED).
    fn save_state(&mut self, _context: &NativeActivityContext<'_>) -> Option<Vec<u8>> {
        None
    }
}
struct State<A> {
    alive: Cell<bool>,
    poisoned: Cell<bool>,
    app: RefCell<Option<A>>,
}
impl<A> State<A> {
    fn context(&self, raw: NonNull<RawActivity>) -> NativeActivityContext<'_> {
        NativeActivityContext {
            raw,
            alive: &self.alive,
            _thread: PhantomData,
        }
    }
}
unsafe fn state<A>(raw: NonNull<RawActivity>) -> Option<Rc<State<A>>> {
    // SAFETY: platform main-thread callback while instance slot belongs
    // to our install. Increment count before making a temporary Rc.
    let instance = unsafe { raw.as_ref().instance.cast::<State<A>>() };
    if instance.is_null() {
        return None;
    }
    unsafe { Rc::increment_strong_count(instance) };
    Some(unsafe { Rc::from_raw(instance) })
}
fn dispatch<A: NativeActivityHandler>(
    raw: *mut RawActivity,
    make: impl for<'a> FnOnce(&'a State<A>) -> ActivityEvent<'a>,
) {
    // This boundary catches Rust panics before they can cross the C ABI,
    // including a user destructor reached after a reentrant destroy.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(raw) = NonNull::new(raw) else {
            return;
        };
        let Some(state) = (unsafe { state::<A>(raw) }) else {
            return;
        };
        if !state.alive.get() || state.poisoned.get() {
            return;
        }
        let Ok(mut app) = state.app.try_borrow_mut() else {
            // Reentrant callback cannot obtain a second mutable App borrow.
            return;
        };
        let Some(app) = app.as_mut() else {
            return;
        };
        let context = state.context(raw);
        if catch_unwind(AssertUnwindSafe(|| app.event(&context, make(&state)))).is_err() {
            state.poisoned.set(true);
        }
    }));
}
macro_rules! simple {
    ($name:ident,$variant:ident) => {
        unsafe extern "C" fn $name<A: NativeActivityHandler>(activity: *mut RawActivity) {
            dispatch::<A>(activity, |_| ActivityEvent::$variant);
        }
    };
}
simple!(start, Start);
simple!(resume, Resume);
simple!(pause, Pause);
simple!(stop, Stop);
simple!(config, ConfigurationChanged);
simple!(low_memory, LowMemory);
unsafe extern "C" fn focus<A: NativeActivityHandler>(raw: *mut RawActivity, value: i32) {
    dispatch::<A>(raw, |_| ActivityEvent::WindowFocus(value != 0));
}
macro_rules! surface {
    ($name:ident,$variant:ident) => {
        unsafe extern "C" fn $name<A: NativeActivityHandler>(
            raw: *mut RawActivity,
            window: *mut c_void,
        ) {
            if let Some(raw_window) = NonNull::new(window) {
                dispatch::<A>(raw, |_| {
                    ActivityEvent::Surface(
                        SurfaceEvent::$variant,
                        ActivityWindow {
                            raw: raw_window,
                            _scope: PhantomData,
                        },
                    )
                });
            }
        }
    };
}
surface!(window_created, Created);
surface!(window_resized, Resized);
surface!(window_redraw, RedrawNeeded);
surface!(window_destroyed, Destroyed);
macro_rules! queue {
    ($name:ident,$variant:ident) => {
        unsafe extern "C" fn $name<A: NativeActivityHandler>(
            raw: *mut RawActivity,
            queue: *mut c_void,
        ) {
            if let Some(raw_queue) = NonNull::new(queue) {
                dispatch::<A>(raw, |_| {
                    ActivityEvent::InputQueue(
                        InputQueueEvent::$variant,
                        ActivityInputQueue {
                            raw: raw_queue,
                            _scope: PhantomData,
                        },
                    )
                });
            }
        }
    };
}
queue!(input_created, Created);
queue!(input_destroyed, Destroyed);
unsafe extern "C" fn content_rect<A: NativeActivityHandler>(
    raw: *mut RawActivity,
    rect: *const RawRect,
) {
    if rect.is_null() {
        return;
    }
    // SAFETY: Android passes a live const rect for this callback.
    let rect = unsafe { &*rect };
    let value = ContentRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    };
    dispatch::<A>(raw, |_| ActivityEvent::ContentRect(value));
}
unsafe extern "C" fn save<A: NativeActivityHandler>(
    raw: *mut RawActivity,
    out: *mut usize,
) -> *mut c_void {
    if out.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: documented writable outSize from framework.
    unsafe { out.write(0) };
    catch_unwind(AssertUnwindSafe(|| {
        let raw = NonNull::new(raw)?;
        let state = unsafe { state::<A>(raw) }?;
        if !state.alive.get() || state.poisoned.get() {
            return None;
        }
        let mut app = state.app.try_borrow_mut().ok()?;
        let app = app.as_mut()?;
        let ctx = state.context(raw);
        let bytes = match catch_unwind(AssertUnwindSafe(|| app.save_state(&ctx))) {
            Ok(value) => value?,
            Err(_) => {
                state.poisoned.set(true);
                return None;
            }
        };
        if bytes.is_empty() || bytes.len() > MAX_SAVED {
            return None;
        }
        // SAFETY: NDK transfers this C malloc allocation to framework free().
        let allocation = NonNull::new(unsafe { malloc(bytes.len()) })?;
        unsafe {
            ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                allocation.as_ptr().cast::<u8>(),
                bytes.len(),
            );
            out.write(bytes.len());
        }
        Some(allocation.as_ptr())
    }))
    .ok()
    .flatten()
    .unwrap_or(ptr::null_mut())
}
unsafe extern "C" fn destroy<A: NativeActivityHandler>(raw: *mut RawActivity) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(mut raw) = NonNull::new(raw) else {
            return;
        };
        // SAFETY: retrieve and remove our sole framework-slot owner. A
        // temporary Rc held by any reentrant outer callback keeps state live.
        let instance = unsafe { raw.as_ref().instance.cast::<State<A>>() };
        if instance.is_null() {
            return;
        }
        unsafe { raw.as_mut().instance = ptr::null_mut() };
        let state = unsafe { Rc::from_raw(instance) };
        if !state.poisoned.get() {
            if let Ok(mut app) = state.app.try_borrow_mut() {
                if let Some(app) = app.as_mut() {
                    let ctx = state.context(raw);
                    if catch_unwind(AssertUnwindSafe(|| app.event(&ctx, ActivityEvent::Destroy)))
                        .is_err()
                    {
                        state.poisoned.set(true);
                    }
                }
            }
        }
        state.alive.set(false);
        // State's destructor, if any, is within the panic boundary.
        drop(state);
    }));
}
/// Install the app's Rust-owned native Activity callbacks. Called exactly
/// once from Android's ANativeActivity_onCreate entry and main thread.
/// # Safety
/// activity, saved_state and size must be the exact NDK arguments for this
/// unclaimed app NativeActivity. No other bootstrap may own its instance.
pub unsafe fn install_native_activity<A: NativeActivityHandler>(
    activity: *mut c_void,
    saved_state: *mut c_void,
    size: usize,
) -> Result<(), NativeActivityError> {
    let mut raw =
        NonNull::new(activity.cast::<RawActivity>()).ok_or(NativeActivityError::NullActivity)?;
    if size > MAX_SAVED || (size != 0 && saved_state.is_null()) {
        return Err(NativeActivityError::InvalidSavedState);
    }
    // SAFETY: framework-owned live Activity and writable callback table.
    let value = unsafe { raw.as_mut() };
    if !value.instance.is_null() {
        return Err(NativeActivityError::AlreadyInstalled);
    }
    let mut table = NonNull::new(value.callbacks).ok_or(NativeActivityError::NullCallbacks)?;
    let state = Rc::new(State::<A> {
        alive: Cell::new(true),
        poisoned: Cell::new(false),
        app: RefCell::new(None),
    });
    value.instance = Rc::into_raw(Rc::clone(&state)).cast_mut().cast();
    unsafe {
        table.as_mut().on_start = Some(start::<A>);
        table.as_mut().on_resume = Some(resume::<A>);
        table.as_mut().on_save_instance_state = Some(save::<A>);
        table.as_mut().on_pause = Some(pause::<A>);
        table.as_mut().on_stop = Some(stop::<A>);
        table.as_mut().on_destroy = Some(destroy::<A>);
        table.as_mut().on_window_focus = Some(focus::<A>);
        table.as_mut().on_window_created = Some(window_created::<A>);
        table.as_mut().on_window_resized = Some(window_resized::<A>);
        table.as_mut().on_window_redraw = Some(window_redraw::<A>);
        table.as_mut().on_window_destroyed = Some(window_destroyed::<A>);
        table.as_mut().on_input_created = Some(input_created::<A>);
        table.as_mut().on_input_destroyed = Some(input_destroyed::<A>);
        table.as_mut().on_content_rect = Some(content_rect::<A>);
        table.as_mut().on_config_changed = Some(config::<A>);
        table.as_mut().on_low_memory = Some(low_memory::<A>);
    }
    let saved = if size == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(saved_state.cast::<u8>(), size) }
    };
    let result = catch_unwind(AssertUnwindSafe(|| A::create(&state.context(raw), saved)))
        .map_err(|_| NativeActivityError::Panicked)
        .and_then(|value| value);
    match result {
        Ok(app) if state.alive.get() => {
            *state.app.borrow_mut() = Some(app);
            Ok(())
        }
        Ok(_) => Err(NativeActivityError::Destroyed),
        Err(error) => {
            state.poisoned.set(true);
            if state.alive.get() {
                unsafe { ANativeActivity_finish(raw.as_ptr()) };
            }
            Err(error)
        }
    }
}
/// Export a pure Rust ANativeActivity_onCreate entry for the user's cdylib.
/// The application supplies its own lifecycle state type and platform
/// handles, without a Java source or third-party Activity bootstrap.
#[macro_export]
macro_rules! rust_native_activity {
    ($app:ty) => {
        #[no_mangle]
        pub unsafe extern "C" fn ANativeActivity_onCreate(
            activity: *mut core::ffi::c_void,
            saved_state: *mut core::ffi::c_void,
            size: usize,
        ) {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // SAFETY: Android invokes this symbol with the native Activity ABI.
                let _ = unsafe {
                    $crate::native::install_native_activity::<$app>(activity, saved_state, size)
                };
            }));
        }
    };
}
