//! Direct ANativeActivity ABI and Rust-owned main-thread lifecycle state.
//! The application chooses its rendering/input/audio worker ownership.
use super::{InputQueue, BorrowedInputEvent, InputError, NativeSavedState, NextInput};
use crate::raw::{Env, Vm};
use core::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::{self, NonNull},
    sync::atomic::{AtomicUsize, Ordering},
};
use std::{
    collections::HashMap,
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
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
        match self {
            Self::NullActivity => f.write_str("Android passed no ANativeActivity; call this only from the generated ANativeActivity_onCreate entry"),
            Self::NullCallbacks => f.write_str("Android passed no callback table; the Activity was finished, so declare it as android.app.NativeActivity in the manifest and start it again"),
            Self::NullAssetManager => f.write_str("This Activity has no AssetManager; use it only while the Activity is alive"),
            Self::AlreadyInstalled => f.write_str("This Activity already has a handler; export only one rust_native_activity! per library"),
            Self::InvalidSavedState => f.write_str("Android passed a saved-state length with no data; the Activity was finished, so start it again"),
            Self::AppRejected => f.write_str("The app's create callback refused to start; see the reason the app logged"),
            Self::Panicked => f.write_str("The app callback panicked and the Activity was finished; fix the panic shown in the log"),
            Self::Destroyed => f.write_str("The Activity was destroyed during this call; wait for the next create"),
            Self::Jni(error) => core::fmt::Display::fmt(error, f),
        }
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
/// renderer before returning from the Destroyed window event. Window and
/// input-queue Destroyed events are delivered even after an earlier handler
/// panic quarantined the app (other events are not), so that cleanup runs.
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
    managed: bool,
    _scope: PhantomData<&'frame ()>,
}
impl ActivityInputQueue<'_> {
    /// Borrow the callback's input queue identity. Do not attach or consume
    /// it yourself while the library owns dispatch for this queue.
    pub fn as_raw(&self) -> NonNull<c_void> {
        self.raw
    }

    /// True if this queue was attached through the library's Activity dispatch.
    pub fn is_managed(&self) -> bool {
        self.managed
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
/// Old name of [`NativeActivity`].
#[deprecated(note = "renamed to NativeActivity")]
pub type NativeActivityContext<'frame> = NativeActivity<'frame>;

#[doc(alias = "ANativeActivity")]
#[doc(alias = "NativeActivityContext")]
pub struct NativeActivity<'frame> {
    raw: NonNull<RawActivity>,
    alive: &'frame Cell<bool>,
    _thread: PhantomData<Rc<()>>,
}
impl NativeActivity<'_> {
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
    /// Refresh live Activity resources from its current Context asset manager.
    /// Android can replace the Context's resource backing during a
    /// configuration change. This leaves the original native asset accessor
    /// available for reading packaged files without JNI.
    pub fn refresh_resource_configuration(
        &self,
        tracker: &mut crate::raw::android::NativeConfigurationTracker,
    ) -> Result<crate::raw::android::ConfigurationChanges, NativeActivityError> {
        let env = self.env()?;
        let activity = self.activity()?;
        // SAFETY: this frame owns the live app Activity, a Context in this VM.
        let assets = unsafe { env.app_assets(activity) }?;
        Ok(assets.refresh_configuration_tracker(tracker))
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
    /// Bounded app-owned input delivery on this Activity's main Looper, on
    /// by default: Android hands NativeActivity's queue to native code, and
    /// a queue nobody drains is an ANR five seconds after the first touch or
    /// key. Set this to false only when the app attaches its own consumer;
    /// never attach a second consumer to a managed input queue.
    const MANAGE_INPUT: bool = true;
    fn create(
        context: &NativeActivity<'_>,
        saved_state: &[u8],
    ) -> Result<Self, NativeActivityError>;
    fn event(&mut self, context: &NativeActivity<'_>, event: ActivityEvent<'_>);
    /// Handle a borrowed native event, returning true only if consumed.
    /// The framework pre-dispatch path is handled by the library; never
    /// finish an event yourself. Keep this main-thread hook short.
    fn input(
        &mut self,
        _context: &NativeActivity<'_>,
        _event: BorrowedInputEvent<'_>,
    ) -> bool {
        false
    }

    /// Report an unexpected managed queue read failure without exposing
    /// input contents. Repeated errors in the same bounded callback can
    /// retire the Activity rather than leaving an unresponsive window.
    fn input_error(&mut self, _context: &NativeActivity<'_>, _error: InputError) {}

    /// Persist bytes only, never pointers or file descriptors. Existing
    /// implementations remain supported; the default native path copies
    /// their returned Vec into a C allocator buffer.
    fn save_state(&mut self, _context: &NativeActivity<'_>) -> Option<Vec<u8>> {
        None
    }

    /// Override this to encode directly into the buffer Android will take
    /// ownership of. The Android framework can still copy that buffer.
    fn save_native_state(&mut self, context: &NativeActivity<'_>) -> Option<NativeSavedState> {
        self.save_state(context)
            .and_then(|bytes| NativeSavedState::copy_from(&bytes))
    }
}
struct State<A> {
    alive: Cell<bool>,
    poisoned: Cell<bool>,
    finish_requested: Cell<bool>,
    app: RefCell<Option<A>>,
    input: RefCell<Option<MainInputBinding>>,
}
impl<A> State<A> {
    fn request_finish_once(&self, raw: NonNull<RawActivity>) {
        if self.alive.get() && !self.finish_requested.replace(true) {
            // Android queues finish work; Rust keeps its input registration
            // live until the ordinary destruction callbacks run.
            let _ = self.context(raw).finish();
        }
    }

    fn quarantine_and_finish(&self, raw: NonNull<RawActivity>) {
        self.poisoned.set(true);
        self.request_finish_once(raw);
    }

    fn context(&self, raw: NonNull<RawActivity>) -> NativeActivity<'_> {
        NativeActivity {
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
    dispatch_with::<A>(raw, false, make);
}
/// Resource-teardown events (window destroyed, input queue destroyed) are
/// still offered once to an app quarantined by an earlier panic: a render
/// thread holding the window must learn that the Surface is gone instead of
/// drawing into it until onDestroy. A further panic stays contained.
fn dispatch_teardown<A: NativeActivityHandler>(
    raw: *mut RawActivity,
    make: impl for<'a> FnOnce(&'a State<A>) -> ActivityEvent<'a>,
) {
    dispatch_with::<A>(raw, true, make);
}
fn dispatch_with<A: NativeActivityHandler>(
    raw: *mut RawActivity,
    even_if_poisoned: bool,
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
        if !state.alive.get() || (state.poisoned.get() && !even_if_poisoned) {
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
            state.quarantine_and_finish(raw);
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
        surface!($name, $variant, dispatch);
    };
    ($name:ident,$variant:ident,$dispatch:ident) => {
        unsafe extern "C" fn $name<A: NativeActivityHandler>(
            raw: *mut RawActivity,
            window: *mut c_void,
        ) {
            if let Some(raw_window) = NonNull::new(window) {
                $dispatch::<A>(raw, |_| {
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
surface!(window_destroyed, Destroyed, dispatch_teardown);
// Opaque per-attachment token, never a dereferenceable callback argument.
static NEXT_INPUT: AtomicUsize = AtomicUsize::new(1);
thread_local! {
    static MAIN_INPUT: RefCell<HashMap<usize, InputIdentity>> = RefCell::new(HashMap::new());
}
#[derive(Clone, Copy)]
struct InputIdentity {
    activity: NonNull<RawActivity>,
    queue: NonNull<c_void>,
}
struct MainInputBinding {
    token: usize,
    queue: NonNull<c_void>,
}
impl Drop for MainInputBinding {
    fn drop(&mut self) {
        // Invalidate before native detach, including any late callbacks.
        let _ = MAIN_INPUT.try_with(|entries| entries.borrow_mut().remove(&self.token));
        unsafe {
            super::input::detach_activity_callback(self.queue);
        }
    }
}

unsafe fn bind_input<A: NativeActivityHandler>(
    identity: InputIdentity,
) -> Option<MainInputBinding> {
    let token = NEXT_INPUT
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .ok()?;
    MAIN_INPUT.with(|entries| entries.borrow_mut().insert(token, identity));
    let data = ptr::without_provenance_mut(token);
    if !unsafe { super::input::attach_activity_callback(identity.queue, input_ready::<A>, data) } {
        MAIN_INPUT.with(|entries| entries.borrow_mut().remove(&token));
        return None;
    }
    Some(MainInputBinding {
        token,
        queue: identity.queue,
    })
}

unsafe extern "C" fn input_ready<A: NativeActivityHandler>(
    _fd: i32,
    events: i32,
    data: *mut c_void,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let token = data.addr();
        let Some(identity) = MAIN_INPUT
            .try_with(|entries| entries.try_borrow().ok()?.get(&token).copied())
            .ok()
            .flatten()
        else {
            return 0;
        };
        let Some(state) = (unsafe { state::<A>(identity.activity) }) else {
            return 0;
        };
        let current = || {
            state.alive.get()
                && state
                    .input
                    .try_borrow()
                    .is_ok_and(|input| input.as_ref().is_some_and(|binding| binding.token == token))
        };
        if !current() {
            return 0;
        }
        let context = state.context(identity.activity);
        let finish_once = || {
            if current() {
                state.request_finish_once(identity.activity);
            }
        };
        let readiness = super::ReadyFlags(events);
        if readiness.invalid() || readiness.error() || readiness.hangup() {
            finish_once();
            return 0;
        }
        let mut app = if state.poisoned.get() {
            // An earlier create, lifecycle or save failure can retire the
            // Activity even without an app object available for borrowing.
            finish_once();
            None
        } else {
            let Ok(app) = state.app.try_borrow_mut() else {
                return 1;
            };
            if app.is_none() {
                return 1;
            }
            Some(app)
        };
        let mut scope = ();
        // App-only, exclusive queue, with cancellation before destruction.
        let mut queue = unsafe { InputQueue::from_raw(identity.queue, &mut scope) };
        let mut failures = super::input_types::ManagedInputReadFailures::default();
        for _ in 0..32 {
            if !current() {
                return 0;
            }
            match queue.next_event() {
                Ok(NextInput::Ready(event)) => {
                    failures.reset();
                    if state.poisoned.get() {
                        event.finish(false);
                        continue;
                    }
                    let Some(app) = app.as_deref_mut().and_then(Option::as_mut) else {
                        event.finish(false);
                        continue;
                    };
                    let handled =
                        catch_unwind(AssertUnwindSafe(|| app.input(&context, event.event())));
                    if !current() {
                        // Reentrant lifecycle destruction returns the event
                        // to Android: do not touch the old queue in Drop.
                        core::mem::forget(event);
                        return 0;
                    }
                    match handled {
                        Ok(handled) => event.finish(handled),
                        Err(_) => {
                            event.finish(false);
                            // Never call a partially mutated handler again.
                            // The managed queue can still acknowledge valid
                            // events while Android processes the finish.
                            state.quarantine_and_finish(identity.activity);
                        }
                    }
                }
                Ok(NextInput::PreDispatched) => failures.reset(),
                Ok(NextInput::Empty) => break,
                Err(error) => {
                    let (report, exhausted) = failures.record();
                    if report && !state.poisoned.get() {
                        if let Some(app) = app.as_deref_mut().and_then(Option::as_mut) {
                            if catch_unwind(AssertUnwindSafe(|| app.input_error(&context, error))).is_err() {
                                state.quarantine_and_finish(identity.activity);
                            }
                        }
                    }
                    if exhausted {
                        // Repeated fatal native errors must not spin on a
                        // readable FD or leave a foreground window without
                        // a consumer. Android owns the normal teardown.
                        finish_once();
                        return 0;
                    }
                }
            }
        }
        1
    }))
    .unwrap_or(0)
}

unsafe extern "C" fn input_created<A: NativeActivityHandler>(
    raw: *mut RawActivity,
    queue: *mut c_void,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let (Some(activity), Some(queue)) = (NonNull::new(raw), NonNull::new(queue)) else {
            return;
        };
        let Some(state) = (unsafe { state::<A>(activity) }) else {
            return;
        };
        if !state.alive.get() {
            return;
        }
        let managed = if A::MANAGE_INPUT {
            state.input.borrow_mut().take();
            let binding = unsafe { bind_input::<A>(InputIdentity { activity, queue }) };
            let managed = binding.is_some();
            *state.input.borrow_mut() = binding;
            managed
        } else {
            false
        };
        dispatch::<A>(raw, |_| {
            ActivityEvent::InputQueue(
                InputQueueEvent::Created,
                ActivityInputQueue {
                    raw: queue,
                    managed,
                    _scope: PhantomData,
                },
            )
        });
    }));
}

unsafe extern "C" fn input_destroyed<A: NativeActivityHandler>(
    raw: *mut RawActivity,
    queue: *mut c_void,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let (Some(activity), Some(queue)) = (NonNull::new(raw), NonNull::new(queue)) else {
            return;
        };
        let Some(state) = (unsafe { state::<A>(activity) }) else {
            return;
        };
        let managed = {
            let mut binding = state.input.borrow_mut();
            if binding.as_ref().is_some_and(|entry| entry.queue == queue) {
                binding.take();
                true
            } else {
                false
            }
        };
        dispatch_teardown::<A>(raw, |_| {
            ActivityEvent::InputQueue(
                InputQueueEvent::Destroyed,
                ActivityInputQueue {
                    raw: queue,
                    managed,
                    _scope: PhantomData,
                },
            )
        });
    }));
}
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
        let owned = match catch_unwind(AssertUnwindSafe(|| app.save_native_state(&ctx))) {
            Ok(value) => value?,
            Err(_) => {
                state.quarantine_and_finish(raw);
                return None;
            }
        };
        if !state.alive.get() {
            return None;
        }
        // From this point the live C allocation is returned to Android.
        let (allocation, len) = owned.into_platform_parts();
        // SAFETY: same framework-owned writable slot cleared at entry.
        unsafe { out.write(len) };
        Some(allocation)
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
        state.input.borrow_mut().take();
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
/// `activity` is the exact live NDK Activity argument, unclaimed by another
/// bootstrap. A non-null `saved_state` whose positive size is within
/// `NativeSavedState::MAX_RESTORE_BYTES` must be readable for that many bytes until
/// the call returns. A null buffer with positive size, or a size above the
/// ceiling, is rejected without reading the buffer.
/// If an unclaimed Activity cannot be installed, the bridge requests its
/// normal Android finish rather than leaving an Activity without callbacks.
pub unsafe fn install_native_activity<A: NativeActivityHandler>(
    activity: *mut c_void,
    saved_state: *mut c_void,
    size: usize,
) -> Result<(), NativeActivityError> {
    let mut raw =
        NonNull::new(activity.cast::<RawActivity>()).ok_or(NativeActivityError::NullActivity)?;
    use super::activity_bootstrap::{BootstrapDisposition, disposition};

    // SAFETY: the platform owns a live RawActivity for this entry call.
    // Read ownership first: an existing instance is not ours to retire.
    let unclaimed = unsafe { raw.as_ref() };
    let callbacks = NonNull::new(unclaimed.callbacks);
    let rejection = match disposition(
        !unclaimed.instance.is_null(),
        callbacks.is_some(),
        size,
        !saved_state.is_null(),
    ) {
        BootstrapDisposition::Install => None,
        BootstrapDisposition::AlreadyOwned => return Err(NativeActivityError::AlreadyInstalled),
        BootstrapDisposition::RejectSavedState => Some(NativeActivityError::InvalidSavedState),
        BootstrapDisposition::RejectCallbacks => Some(NativeActivityError::NullCallbacks),
    };
    if let Some(error) = rejection {
        // SAFETY: this is still the unclaimed live framework Activity.
        // Finishing posts to its main thread; no callback table has been installed.
        unsafe { ANativeActivity_finish(raw.as_ptr()) };
        return Err(error);
    }
    let mut table = callbacks.ok_or(NativeActivityError::NullCallbacks)?;
    // SAFETY: unclaimed Activity and writable callback table on its main thread.
    let value = unsafe { raw.as_mut() };
    let state = Rc::new(State::<A> {
        alive: Cell::new(true),
        poisoned: Cell::new(false),
        finish_requested: Cell::new(false),
        app: RefCell::new(None),
        input: RefCell::new(None),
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
    let result = catch_unwind(AssertUnwindSafe(|| {
        #[cfg(any(feature = "ui", feature = "network"))]
        {
            use crate::raw::android::PROCESS_VM;
            // SAFETY: ANativeActivity supplies the process JavaVM. Unlike its
            // Activity and JNIEnv, it outlives every callback and worker.
            if PROCESS_VM.get().is_none() {
                let _ = PROCESS_VM.set(unsafe { Vm::from_raw(raw.as_ref().vm) }?);
            }
        }
        A::create(&state.context(raw), saved)
    }))
        .map_err(|_| NativeActivityError::Panicked)
        .and_then(|value| value);
    match result {
        Ok(app) if state.alive.get() => {
            *state.app.borrow_mut() = Some(app);
            Ok(())
        }
        Ok(_) => Err(NativeActivityError::Destroyed),
        Err(error) => {
            state.quarantine_and_finish(raw);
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
