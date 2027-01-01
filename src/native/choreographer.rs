//! Public NDK display frame and refresh timing for the application's rendering
//! thread. No rendering scheduler, perpetual loop, display capture or JNI.
use super::frame_ticket::{
    choose_timeline, timeline_values, FrameError, FrameSlot, FrameTiming, NativePresentationTarget,
};
use super::refresh_slot::{register_if_clean, NativeRefreshPeriod, RefreshSlot};
use crate::raw::Env;
use core::{
    cell::Cell,
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::NonNull,
};
use std::{rc::Rc, sync::OnceLock};
type FrameCallback = unsafe extern "C" fn(i64, *mut c_void);
type Post64 = unsafe extern "C" fn(*mut c_void, FrameCallback, *mut c_void);
type PostDelayed64 = unsafe extern "C" fn(*mut c_void, FrameCallback, *mut c_void, u32);
type VsyncCallback = unsafe extern "C" fn(*const c_void, *mut c_void);
type PostVsync = unsafe extern "C" fn(*mut c_void, VsyncCallback, *mut c_void);
type FrameTime = unsafe extern "C" fn(*const c_void) -> i64;
type FrameIndex = unsafe extern "C" fn(*const c_void) -> usize;
type TimelineValue = unsafe extern "C" fn(*const c_void, usize) -> i64;
struct VsyncApi {
    post: PostVsync,
    time: FrameTime,
    count: FrameIndex,
    preferred: FrameIndex,
    id: TimelineValue,
    expected: TimelineValue,
    deadline: TimelineValue,
}
static VSYNC: OnceLock<Option<VsyncApi>> = OnceLock::new();
#[link(name = "android")]
unsafe extern "C" {
    fn AChoreographer_getInstance() -> *mut c_void;
    #[cfg(target_pointer_width = "64")]
    fn AChoreographer_postFrameCallback(
        instance: *mut c_void,
        callback: FrameCallback,
        data: *mut c_void,
    );
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
static POST: OnceLock<Option<Post64>> = OnceLock::new();
static POST_DELAYED: OnceLock<Option<PostDelayed64>> = OnceLock::new();
thread_local! {
    static SLOT: Cell<FrameSlot> = const { Cell::new(FrameSlot::new()) };
    static DELAYED_SLOT: Cell<FrameSlot> = const { Cell::new(FrameSlot::new()) };
}

fn post64() -> Option<Post64> {
    *POST.get_or_init(|| {
        let library = NonNull::new(unsafe { dlopen(c"libandroid.so".as_ptr(), 2) })?;
        let symbol = NonNull::new(unsafe {
            dlsym(
                library.as_ptr(),
                c"AChoreographer_postFrameCallback64".as_ptr(),
            )
        });
        if symbol.is_none() {
            unsafe {
                dlclose(library.as_ptr());
            }
        }
        // Keep one process-lifetime reference when symbol is available. The
        // exact public NDK prototype is checked, not an arbitrary invocation.
        symbol.map(|p| unsafe { core::mem::transmute::<*mut c_void, Post64>(p.as_ptr()) })
    })
}
unsafe extern "C" fn deliver(nanos: i64, data: *mut c_void) {
    // The opaque user-data value is a thread-local token, not a dereferenceable
    // pointer. No application closure or Rust panic crosses this callback.
    let id = data.addr();
    let _ = SLOT.try_with(|cell| {
        let mut slot = cell.get();
        slot.deliver(id, FrameTiming::legacy(nanos));
        cell.set(slot);
    });
}

fn post_delayed64() -> Option<PostDelayed64> {
    *POST_DELAYED.get_or_init(|| {
        super::ndk_symbols::resolve_ndk_table(c"libandroid.so", |lookup| {
            let symbol = lookup(c"AChoreographer_postFrameCallbackDelayed64")?;
            // SAFETY: exact public API 29 NDK prototype, checked on all four ABIs.
            Some(unsafe { core::mem::transmute::<*mut c_void, PostDelayed64>(symbol.as_ptr()) })
        })
    })
}

unsafe extern "C" fn deliver_delayed(nanos: i64, data: *mut c_void) {
    let id = data.addr();
    let _ = DELAYED_SLOT.try_with(|cell| {
        let mut slot = cell.get();
        slot.deliver(id, FrameTiming::legacy(nanos));
        cell.set(slot);
    });
}

/// A one-shot frame notification following an explicit millisecond
/// delay. This does not schedule rendering work or guarantee presentation.
/// Each Looper thread may have only one outstanding delayed notification,
/// independently of immediate frame or timeline requests.
pub struct NativeDelayedFrameTicket {
    id: usize,
    _thread: PhantomData<Rc<()>>,
}

impl NativeDelayedFrameTicket {
    /// Post to the current thread's native Choreographer. Zero requests the
    /// next frame on the delayed lane. The exact u32 delay is passed to the
    /// NDK. Returns Busy while the delayed lane has an outstanding ticket.
    pub fn request(delay_millis: u32) -> Result<Self, FrameError> {
        if !super::looper::has_thread_looper() {
            return Err(FrameError::NoLooper);
        }
        let post = post_delayed64().ok_or(FrameError::DeviceUnsupported {
            requires: "AChoreographer_postFrameCallbackDelayed64 (Android 10, API 29)",
        })?;
        let instance =
            NonNull::new(unsafe { AChoreographer_getInstance() }).ok_or(FrameError::Unavailable)?;
        let id = DELAYED_SLOT.try_with(|cell| {
            let mut slot = cell.get();
            let id = slot.reserve()?;
            cell.set(slot);
            Ok::<_, FrameError>(id)
        }).map_err(|_| FrameError::Unavailable)??;
        // SAFETY: this thread owns the instance; data is the opaque bounded
        // mailbox token, never a pointer to borrowed Rust application state.
        unsafe {
            post(
                instance.as_ptr(),
                deliver_delayed,
                core::ptr::without_provenance_mut::<c_void>(id),
                delay_millis,
            )
        };
        Ok(Self { id, _thread: PhantomData })
    }

    /// Take the copied frame timestamp once after native dispatch.
    pub fn try_take(&mut self) -> Result<Option<u64>, FrameError> {
        DELAYED_SLOT.try_with(|cell| {
            let mut slot = cell.get();
            let result = slot.take(self.id);
            cell.set(slot);
            result.map(|timing| timing.map(|value| value.frame_time_ns))
        }).map_err(|_| FrameError::Unavailable)?
    }
}

impl Drop for NativeDelayedFrameTicket {
    fn drop(&mut self) {
        // No public NDK removal API. Cancel Rust observation but keep the
        // lane busy until the platform drains this exact token.
        let _ = DELAYED_SLOT.try_with(|cell| {
            let mut slot = cell.get();
            slot.cancel(self.id);
            cell.set(slot);
        });
    }
}

fn vsync_api() -> Option<&'static VsyncApi> {
    VSYNC.get_or_init(|| {
        let handle = NonNull::new(unsafe { dlopen(c"libandroid.so".as_ptr(), 2) })?;
        struct Guard(NonNull<c_void>);
        impl Drop for Guard { fn drop(&mut self) { unsafe { dlclose(self.0.as_ptr()); } } }
        let guard = Guard(handle);
        macro_rules! get {
            ($name:expr, $kind:ty) => {{
                let symbol = NonNull::new(unsafe { dlsym(handle.as_ptr(), $name.as_ptr()) })?;
                unsafe { core::mem::transmute::<*mut c_void, $kind>(symbol.as_ptr()) }
            }};
        }
        let api = VsyncApi {
            post: get!(c"AChoreographer_postVsyncCallback", PostVsync),
            time: get!(c"AChoreographerFrameCallbackData_getFrameTimeNanos", FrameTime),
            count: get!(c"AChoreographerFrameCallbackData_getFrameTimelinesLength", FrameIndex),
            preferred: get!(c"AChoreographerFrameCallbackData_getPreferredFrameTimelineIndex", FrameIndex),
            id: get!(c"AChoreographerFrameCallbackData_getFrameTimelineVsyncId", TimelineValue),
            expected: get!(c"AChoreographerFrameCallbackData_getFrameTimelineExpectedPresentationTimeNanos", TimelineValue),
            deadline: get!(c"AChoreographerFrameCallbackData_getFrameTimelineDeadlineNanos", TimelineValue),
        };
        core::mem::forget(guard);
        Some(api)
    }).as_ref()
}
unsafe extern "C" fn deliver_timeline(native: *const c_void, data: *mut c_void) {
    let id = data.addr();
    let _ = SLOT.try_with(|cell| {
        let mut slot = cell.get();
        let result = (|| {
            let mode = slot.waiting_minimum(id).ok_or(FrameError::Stale)?;
            if native.is_null() {
                return Err(FrameError::InvalidTimeline);
            }
            let api = vsync_api().ok_or(FrameError::DeviceUnsupported {
                requires: "AChoreographer_postVsyncCallback (Android 13, API 33)",
            })?;
            // SAFETY: native owns these records until this callback returns.
            let count = unsafe { (api.count)(native) };
            let preferred = unsafe { (api.preferred)(native) };
            if preferred >= count {
                return Err(FrameError::InvalidTimeline);
            }
            let nanos = unsafe { (api.time)(native) };
            let candidate = |index| unsafe {
                (
                    (api.id)(native, index),
                    (api.expected)(native, index),
                    (api.deadline)(native, index),
                )
            };
            if let Some(minimum) = mode {
                // Current platform lists only several candidates. Bound the
                // Rust callback work without silently truncating native data.
                if count > 64 {
                    return Err(FrameError::InvalidTimeline);
                }
                let mut timing = FrameTiming::legacy(nanos)?;
                timing.preferred = choose_timeline(
                    minimum,
                    preferred,
                    (0..count).map(|index| {
                        let (vsync, expected, deadline) = candidate(index);
                        timeline_values(vsync, expected, deadline)
                    }),
                )?;
                Ok(timing)
            } else {
                let (vsync, expected, deadline) = candidate(preferred);
                FrameTiming::timeline(nanos, vsync, expected, deadline)
            }
        })();
        slot.deliver(id, result);
        cell.set(slot);
    });
}
fn reserve(minimum_deadline_ns: Option<u64>) -> Result<usize, FrameError> {
    SLOT.try_with(|cell| {
        let mut slot = cell.get();
        let id = match minimum_deadline_ns {
            Some(minimum) => slot.reserve_with_minimum(Some(minimum)),
            None => slot.reserve(),
        }?;
        cell.set(slot);
        Ok(id)
    })
    .map_err(|_| FrameError::Unavailable)?
}
/// One native frame callback on the current Looper thread; no allocation
/// per frame in Rust. On 32-bit systems before API29, the legacy 32-bit
/// timestamp is not exposed as a misleading 64-bit value.
pub struct NativeFrameTicket {
    id: usize,
    _thread: PhantomData<Rc<()>>,
}
impl NativeFrameTicket {
    pub fn request() -> Result<Self, FrameError> {
        if !super::looper::has_thread_looper() {
            return Err(FrameError::NoLooper);
        }
        let instance =
            NonNull::new(unsafe { AChoreographer_getInstance() }).ok_or(FrameError::Unavailable)?;
        let post = post64();
        #[cfg(target_pointer_width = "32")]
        if post.is_none() {
            return Err(FrameError::DeviceUnsupported {
                requires: "AChoreographer_postFrameCallback64 (Android 10, API 29)",
            });
        }
        let id = reserve(None)?;
        let data = core::ptr::without_provenance_mut::<c_void>(id);
        if let Some(post) = post {
            unsafe {
                post(instance.as_ptr(), deliver, data);
            }
        } else {
            // Legacy long equals i64 on LP64 Android only.
            #[cfg(target_pointer_width = "64")]
            unsafe {
                AChoreographer_postFrameCallback(instance.as_ptr(), deliver, data);
            }
        }
        Ok(Self {
            id,
            _thread: PhantomData,
        })
    }
    /// Observe one platform frame timestamp after the application's own
    /// event loop dispatches it. Nonblocking, no implicit repost.
    pub fn try_take(&mut self) -> Result<Option<u64>, FrameError> {
        self.try_take_timing()
            .map(|value| value.map(|x| x.frame_time_ns))
    }
    /// Request API33's preferred frame timeline (deadline, expected present
    /// and vsync identity). No raw callback data escapes the native stack.
    /// On older devices call request() for timestamp-only behavior.
    pub fn request_preferred_timeline() -> Result<Self, FrameError> {
        Self::post_timeline(None)
    }

    fn post_timeline(minimum_deadline_ns: Option<u64>) -> Result<Self, FrameError> {
        if !super::looper::has_thread_looper() {
            return Err(FrameError::NoLooper);
        }
        let api = vsync_api().ok_or(FrameError::DeviceUnsupported {
                requires: "AChoreographer_postVsyncCallback (Android 13, API 33)",
            })?;
        let instance =
            NonNull::new(unsafe { AChoreographer_getInstance() }).ok_or(FrameError::Unavailable)?;
        let id = reserve(minimum_deadline_ns)?;
        unsafe {
            (api.post)(
                instance.as_ptr(),
                deliver_timeline,
                core::ptr::without_provenance_mut::<c_void>(id),
            );
        }
        Ok(Self {
            id,
            _thread: PhantomData,
        })
    }
    /// Consume the preferred native callback as a one-transaction SurfaceControl target.
    /// A timestamp-only ticket has no vsync ID and returns InvalidTimeline.
    pub fn try_take_presentation_target(
        &mut self,
    ) -> Result<Option<NativePresentationTarget>, FrameError> {
        self.try_take_timing()?
            .map(|timing| {
                timing
                    .preferred
                    .map(NativePresentationTarget::from_platform)
                    .ok_or(FrameError::InvalidTimeline)
            })
            .transpose()
    }

    /// Consume the copied frame timing once; nonblocking.
    pub fn try_take_timing(&mut self) -> Result<Option<FrameTiming>, FrameError> {
        SLOT.try_with(|cell| {
            let mut slot = cell.get();
            let result = slot.take(self.id);
            cell.set(slot);
            result
        })
        .map_err(|_| FrameError::Unavailable)?
    }
}
impl Drop for NativeFrameTicket {
    fn drop(&mut self) {
        // NDK has no cancellation API for this callback. Keep the bounded slot
        // reserved until late delivery; prevents a queue of abandoned posts.
        let _ = SLOT.try_with(|cell| {
            let mut slot = cell.get();
            slot.cancel(self.id);
            cell.set(slot);
        });
    }
}

/// Result of checking a rendering deadline ticket. A callback with no
/// suitable timeline is complete, not an instruction to keep polling.
pub enum NativeFrameBudgetResult {
    Waiting,
    NoFeasibleTimeline,
    Target(NativePresentationTarget),
}

/// Choose a platform-provided presentation target for app-owned rendering.
/// Shares the ordinary ticket's single in-flight slot on its Looper thread.
pub struct NativeFrameBudgetTicket(NativeFrameTicket);

impl NativeFrameBudgetTicket {
    /// Choose the earliest predicted presentation whose native
    /// deadline is at or after the given CLOCK_MONOTONIC nanosecond value.
    /// Prefer Android's own preferred timeline when predictions tie. This
    /// does not move a deadline or guarantee Android will present on time.
    pub fn request(minimum_deadline_ns: u64) -> Result<Self, FrameError> {
        NativeFrameTicket::post_timeline(Some(minimum_deadline_ns)).map(Self)
    }

    /// Once a callback is consumed, another read returns FrameError::Stale.
    pub fn try_take(&mut self) -> Result<NativeFrameBudgetResult, FrameError> {
        Ok(match self.0.try_take_timing()? {
            None => NativeFrameBudgetResult::Waiting,
            Some(FrameTiming {
                preferred: None, ..
            }) => NativeFrameBudgetResult::NoFeasibleTimeline,
            Some(FrameTiming {
                preferred: Some(timing),
                ..
            }) => NativeFrameBudgetResult::Target(NativePresentationTarget::from_platform(timing)),
        })
    }
}

type RateRegistration = unsafe extern "C" fn(*mut c_void, FrameCallback, *mut c_void);

#[derive(Clone, Copy)]
struct RefreshApi {
    register: RateRegistration,
    unregister: RateRegistration,
}

fn refresh_api() -> Option<RefreshApi> {
    static API: OnceLock<Option<RefreshApi>> = OnceLock::new();
    *API.get_or_init(|| {
        let lib = NonNull::new(unsafe { dlopen(c"libandroid.so".as_ptr(), 2) })?;
        let register = unsafe {
            dlsym(
                lib.as_ptr(),
                c"AChoreographer_registerRefreshRateCallback".as_ptr(),
            )
        };
        let unregister = unsafe {
            dlsym(
                lib.as_ptr(),
                c"AChoreographer_unregisterRefreshRateCallback".as_ptr(),
            )
        };
        if register.is_null() || unregister.is_null() {
            unsafe { dlclose(lib.as_ptr()) };
            return None;
        }
        // Retain the successful loader reference for process lifetime.
        Some(RefreshApi {
            register: unsafe { core::mem::transmute::<*mut c_void, RateRegistration>(register) },
            unregister: unsafe {
                core::mem::transmute::<*mut c_void, RateRegistration>(unregister)
            },
        })
    })
}

thread_local! { static REFRESH: Cell<RefreshSlot> = const { Cell::new(RefreshSlot::new()) }; }

unsafe extern "C" fn deliver_refresh(period_ns: i64, data: *mut c_void) {
    // Opaque owner-Looper token, never a dereferenceable Rust pointer.
    let _ = REFRESH.try_with(|cell| {
        let mut slot = cell.get();
        slot.deliver(data.addr(), period_ns);
        cell.set(slot);
    });
}

/// Bounded API30 subscription for the display's native vsync period.
/// This is the current Looper's Choreographer, not a mode-switch control.
/// It coalesces callbacks into the latest value and runs no user code at
/// callback time. Thread-affine, one active subscription per Looper thread.
pub struct NativeRefreshSubscription<'env, 'thread> {
    instance: NonNull<c_void>,
    id: usize,
    unregister: RateRegistration,
    env: &'env Env<'thread>,
}

impl<'env, 'thread> NativeRefreshSubscription<'env, 'thread> {
    /// Keep the caller-owned ART attachment alive: Android's implementation
    /// can otherwise attach a native worker as a daemon while registering.
    /// Registration can internally call Java. Unavailable is returned if
    /// an exception is already pending, checking it fails, or registration
    /// leaves one pending. The caller's Java throwable is not consumed.
    /// The NDK call returns void; no exception is not proof of delivery.
    pub fn subscribe(env: &'env Env<'thread>) -> Result<Self, FrameError> {
        if !super::looper::has_thread_looper() {
            return Err(FrameError::NoLooper);
        }
        register_if_clean(|| env.exception_pending(), || {
            let api = refresh_api().ok_or(FrameError::DeviceUnsupported {
                requires: "AChoreographer_registerRefreshRateCallback (Android 11, API 30)",
            })?;
            let instance =
                NonNull::new(unsafe { AChoreographer_getInstance() }).ok_or(FrameError::Unavailable)?;
            let id = REFRESH
                .try_with(|cell| {
                    let mut slot = cell.get();
                    let id = slot.reserve()?;
                    cell.set(slot);
                    Ok(id)
                })
                .map_err(|_| FrameError::Unavailable)??;
            unsafe {
                (api.register)(
                    instance.as_ptr(),
                    deliver_refresh,
                    core::ptr::without_provenance_mut(id),
                );
            }
            // A post-registration exception must drop this exact guard:
            // unregister its native pair and retire the mailbox token.
            Ok(Self {
                instance,
                id,
                unregister: api.unregister,
                env,
            })
        })
    }

    /// Return the latest observed value, or None before the initial dispatch.
    pub fn latest(&self) -> Result<Option<NativeRefreshPeriod>, FrameError> {
        REFRESH
            .try_with(|cell| cell.get().latest(self.id))
            .map_err(|_| FrameError::Unavailable)?
    }

    /// Return one coalesced new period, consumed until a different value
    /// is delivered. The app still drives its own Looper.
    pub fn try_take_change(&mut self) -> Result<Option<NativeRefreshPeriod>, FrameError> {
        REFRESH
            .try_with(|cell| {
                let mut slot = cell.get();
                let result = slot.take(self.id);
                cell.set(slot);
                result
            })
            .map_err(|_| FrameError::Unavailable)?
    }
}

impl Drop for NativeRefreshSubscription<'_, '_> {
    fn drop(&mut self) {
        // Invalidate first so an already queued callback cannot populate a
        // future subscription. Native unregister targets the exact pair.
        let _ = REFRESH.try_with(|cell| {
            let mut slot = cell.get();
            slot.cancel(self.id);
            cell.set(slot);
        });
        // AOSP unregister currently only erases the native pair, but keep
        // cleanup safe if a platform implementation internally enters JNI.
        // Save/restore the original pending throwable, including rollback
        // after a failed registration. Rust delivery stays retired even if
        // JNI cleanup cannot be entered.
        let _ = self.env.with_preserved_drop_exception(|| unsafe {
            (self.unregister)(
                self.instance.as_ptr(),
                deliver_refresh,
                core::ptr::without_provenance_mut(self.id),
            );
        });
    }
}
