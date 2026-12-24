//! Dedicated native Android ALooper with owned file descriptors and a
//! cross-thread wake handle. No polling of application's Java/UI looper.
use super::event::{
    native_poll_timeout, FdInterest, FdToken, LoopError, PollEvent, PollOutcome, ReadyFlags,
};
use core::{
    ffi::c_void,
    marker::PhantomData,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Duration,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
    rc::Rc,
    sync::Arc,
};
#[repr(C)]
struct ALooper {
    _opaque: [u8; 0],
}
type Callback = unsafe extern "C" fn(i32, i32, *mut c_void) -> i32;
#[link(name = "android")]
unsafe extern "C" {
    fn ALooper_forThread() -> *mut ALooper;
    fn ALooper_prepare(opts: i32) -> *mut ALooper;
    fn ALooper_acquire(looper: *mut ALooper);
    fn ALooper_release(looper: *mut ALooper);
    fn ALooper_wake(looper: *mut ALooper);
    fn ALooper_pollOnce(
        timeout_millis: i32,
        out_fd: *mut i32,
        out_events: *mut i32,
        out_data: *mut *mut c_void,
    ) -> i32;
    fn ALooper_addFd(
        looper: *mut ALooper,
        fd: i32,
        ident: i32,
        events: i32,
        callback: Option<Callback>,
        data: *mut c_void,
    ) -> i32;
    fn ALooper_removeFd(looper: *mut ALooper, fd: i32) -> i32;
}
static NEXT_OWNER: AtomicUsize = AtomicUsize::new(0);
struct WakeState {
    looper: NonNull<ALooper>,
    generation: AtomicUsize,
    active: AtomicBool,
}
// SAFETY: this object only supports thread-safe NDK acquire/release/wake;
// poll and registration remain confined to the NativeLooper owner thread.
unsafe impl Send for WakeState {}
unsafe impl Sync for WakeState {}
impl Drop for WakeState {
    fn drop(&mut self) {
        unsafe { ALooper_release(self.looper.as_ptr()) }
    }
}
#[derive(Clone)]
pub struct WakeHandle(Arc<WakeState>);
impl WakeHandle {
    /// Signal the owning loop. Marks a separate generation because native
    /// poll may return a descriptor or timeout at the same time as a wake.
    pub fn wake(&self) -> bool {
        if !self.0.active.load(Ordering::Acquire) {
            return false;
        }
        self.0.generation.fetch_add(1, Ordering::Release);
        // SAFETY: own acquired reference retained by this Arc.
        unsafe { ALooper_wake(self.0.looper.as_ptr()) };
        true
    }
}
/// A failed registration gives the caller back its original descriptor.
#[derive(Debug)]
pub struct RegisterError {
    pub error: LoopError,
    pub fd: OwnedFd,
}
impl core::fmt::Display for RegisterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.error.fmt(f)
    }
}
impl std::error::Error for RegisterError {}
/// Failure of an interest change, with explicit FD ownership.
#[derive(Debug)]
pub enum RearmError {
    /// Rust still owns the old descriptor and token. If Android returned
    /// a removal error, this is not a guarantee of native membership.
    OwnerRetained(LoopError),
    /// Compatibility variant for a failed removal-and-registration path.
    Returned(RegisterError),
}
impl core::fmt::Display for RearmError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::OwnerRetained(error) => write!(f, "descriptor retained: {error}"),
            Self::Returned(error) => write!(f, "descriptor returned: {error}"),
        }
    }
}
impl std::error::Error for RearmError {}
/// Own a dedicated native thread's ALooper reference, with a bounded
/// poll-once API and explicitly owned descriptors. Not Send or Sync.
pub struct NativeLooper {
    wake: Arc<WakeState>,
    registrations: BTreeMap<FdToken, OwnedFd>,
    input_tokens: BTreeSet<FdToken>,
    sensor_tokens: BTreeSet<FdToken>,
    next_token: Option<i32>,
    owner_id: usize,
    observed_wake: usize,
    _owner: PhantomData<Rc<()>>,
}
impl NativeLooper {
    /// Create once on a **fresh app-owned native worker**. Refuses any
    /// previously prepared Looper to avoid stealing Activity/framework
    /// events. Android's thread-associated reference remains until thread
    /// exit; this guard holds only its own extra reference.
    pub fn prepare() -> Result<Self, LoopError> {
        if !unsafe { ALooper_forThread() }.is_null() {
            return Err(LoopError::ExistingThreadLooper);
        }
        let owner_id = NEXT_OWNER
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
            .map_err(|_| LoopError::TokenExhausted)?
            + 1;
        let looper = NonNull::new(unsafe { ALooper_prepare(1) }).ok_or(LoopError::NullLooper)?;
        // SAFETY: prepare returned live thread Looper; acquire an additional ref.
        unsafe { ALooper_acquire(looper.as_ptr()) };
        Ok(Self {
            wake: Arc::new(WakeState {
                looper,
                generation: AtomicUsize::new(0),
                active: AtomicBool::new(true),
            }),
            registrations: BTreeMap::new(),
            input_tokens: BTreeSet::new(),
            sensor_tokens: BTreeSet::new(),
            next_token: Some(1),
            owner_id,
            observed_wake: 0,
            _owner: PhantomData,
        })
    }
    pub(super) fn add_input_token(&mut self) -> Result<FdToken, LoopError> {
        let id = self.next_token.ok_or(LoopError::TokenExhausted)?;
        self.next_token = id.checked_add(1);
        let token = FdToken {
            owner: self.owner_id,
            ident: id,
        };
        self.input_tokens.insert(token);
        Ok(token)
    }
    pub(super) fn remove_input_token(&mut self, token: FdToken) {
        self.input_tokens.remove(&token);
    }
    pub(super) fn add_sensor_token(&mut self) -> Result<FdToken, LoopError> {
        let id = self.next_token.ok_or(LoopError::TokenExhausted)?;
        self.next_token = id.checked_add(1);
        let token = FdToken {
            owner: self.owner_id,
            ident: id,
        };
        self.sensor_tokens.insert(token);
        Ok(token)
    }
    pub(super) fn remove_sensor_token(&mut self, token: FdToken) {
        self.sensor_tokens.remove(&token);
    }
    pub(super) fn raw_for_input(&self) -> *mut c_void {
        self.wake.looper.as_ptr().cast()
    }
    pub fn wake_handle(&self) -> WakeHandle {
        WakeHandle(self.wake.clone())
    }
    /// Take ownership of an app-owned fd. A fresh nonnegative native ident
    /// is allocated exactly once; never reuse an old readiness token.
    /// The caller is responsible for appropriate nonblocking descriptor mode.
    pub fn register(
        &mut self,
        fd: OwnedFd,
        interest: FdInterest,
    ) -> Result<FdToken, RegisterError> {
        let Some(id) = self.next_token else {
            return Err(RegisterError {
                error: LoopError::TokenExhausted,
                fd,
            });
        };
        self.next_token = id.checked_add(1);
        let token = FdToken {
            owner: self.owner_id,
            ident: id,
        };
        if let Err(error) = self.set_native_interest(fd.as_raw_fd(), id, interest) {
            return Err(RegisterError { error, fd });
        }
        self.registrations.insert(token, fd);
        Ok(token)
    }
    fn set_native_interest(&self, raw: i32, id: i32, interest: FdInterest) -> Result<(), LoopError> {
        // SAFETY: owner-thread Looper and live app-owned descriptor.
        // Non-callback mode keeps no Rust user pointer in Android.
        let code = unsafe {
            ALooper_addFd(self.wake.looper.as_ptr(), raw, id, interest.raw(), None, ptr::null_mut())
        };
        if code != 1 {
            return Err(LoopError::Native { operation: "ALooper_addFd", code });
        }
        Ok(())
    }

    /// Borrow only a currently registered descriptor. Old tokens cannot
    /// resolve to a new registration even when Linux reuses an fd number.
    pub fn descriptor(&self, token: FdToken) -> Option<BorrowedFd<'_>> {
        self.registrations.get(&token).map(AsFd::as_fd)
    }
    /// Unregister and return ownership. On error retain the fd and token in
    /// Rust for explicit recovery; native membership can be uncertain. No
    /// app descriptor is closed under an uncertain native registration.
    pub fn remove(&mut self, token: FdToken) -> Result<Option<OwnedFd>, LoopError> {
        let Some(fd) = self.registrations.get(&token) else {
            return Ok(None);
        };
        let code = unsafe { ALooper_removeFd(self.wake.looper.as_ptr(), fd.as_raw_fd()) };
        if code < 0 {
            return Err(LoopError::Native {
                operation: "ALooper_removeFd",
                code,
            });
        }
        Ok(self.registrations.remove(&token))
    }
    /// Replace interest on an owned registered descriptor, with a fresh
    /// readiness token. Uses ALooper_addFd on the same FD, not a preceding
    /// remove, so there is no caller-created interval without registration.
    /// On error this Looper retains the old Rust token and descriptor;
    /// Android may not guarantee native membership. A queued old readiness
    /// can only be classified stale, never attributed to the new token.
    /// Old, foreign, input and sensor tokens return None without a syscall.
    pub fn rearm(
        &mut self,
        current: FdToken,
        interest: FdInterest,
    ) -> Result<Option<FdToken>, RearmError> {
        let Some(raw) = self.registrations.get(&current).map(AsRawFd::as_raw_fd) else {
            return Ok(None);
        };
        let id = self.next_token.ok_or(RearmError::OwnerRetained(LoopError::TokenExhausted))?;
        self.next_token = id.checked_add(1);
        let replacement = FdToken { owner: self.owner_id, ident: id };
        // Public NDK rule: adding the same fd replaces its registration.
        // AOSP libutils/Looper.cpp normally uses EPOLL_CTL_MOD for this.
        self.set_native_interest(raw, id, interest).map_err(RearmError::OwnerRetained)?;
        let fd = self.registrations.remove(&current).expect("rearm retained original descriptor");
        self.registrations.insert(replacement, fd);
        Ok(Some(replacement))
    }

    /// Poll one bounded event on this dedicated owning thread. Wakes are
    /// observed independently of native event code. A stale event is never
    /// dispatched to a newly registered descriptor. No autonomous loop.
    /// Zero is nonblocking; positive waits round up to the NDK's whole
    /// milliseconds and fail if the rounded duration cannot fit. A pending
    /// explicit wake still makes the native poll nonblocking.
    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        let timeout = native_poll_timeout(timeout)?;
        let before = self.wake.generation.load(Ordering::Acquire);
        let millis = if before != self.observed_wake {
            0
        } else {
            timeout
        };
        let mut fd = -1;
        let mut events = 0;
        let mut data = ptr::null_mut();
        // SAFETY: this thread's Looper is the dedicated one prepared above;
        // output variables are writable and do not escape this call.
        let code = unsafe { ALooper_pollOnce(millis, &mut fd, &mut events, &mut data) };
        let after = self.wake.generation.load(Ordering::Acquire);
        let wake_observed = after != self.observed_wake || before != self.observed_wake;
        self.observed_wake = after;
        let event = match code {
            -1 => PollEvent::Woken,
            -2 => PollEvent::NativeCallback,
            -3 => PollEvent::Timeout,
            -4 => {
                return Err(LoopError::Native {
                    operation: "ALooper_pollOnce",
                    code,
                })
            }
            id if id >= 0 => {
                let token = FdToken {
                    owner: self.owner_id,
                    ident: id,
                };
                if self.input_tokens.contains(&token) {
                    PollEvent::InputQueue { token }
                } else if self.sensor_tokens.contains(&token) {
                    PollEvent::SensorQueue { token }
                } else if self
                    .registrations
                    .get(&token)
                    .is_some_and(|registered| registered.as_raw_fd() == fd)
                    && data.is_null()
                {
                    PollEvent::Ready {
                        token,
                        events: ReadyFlags(events),
                    }
                } else {
                    PollEvent::Stale
                }
            }
            _ => {
                return Err(LoopError::Native {
                    operation: "ALooper_pollOnce",
                    code,
                })
            }
        };
        Ok(PollOutcome {
            event,
            wake_observed,
        })
    }
}
impl Drop for NativeLooper {
    fn drop(&mut self) {
        self.wake.active.store(false, Ordering::Release);
        // Registration may use the fd number; remove before closing each fd.
        // On native removal failure, keep the fd alive rather than close and
        // risk reuse while the Looper still holds its registration.
        for (_, fd) in core::mem::take(&mut self.registrations) {
            let code = unsafe { ALooper_removeFd(self.wake.looper.as_ptr(), fd.as_raw_fd()) };
            if code < 0 {
                core::mem::forget(fd);
            }
        }
    }
}

/// The thread has a platform Looper; does not acquire or create one.
pub(super) fn has_thread_looper() -> bool {
    !unsafe { ALooper_forThread() }.is_null()
}

// App-owned NativeActivity callback mode shares the current main Looper.
pub(super) fn current_activity_looper() -> Option<NonNull<c_void>> {
    NonNull::new(unsafe { ALooper_forThread() }.cast())
}
