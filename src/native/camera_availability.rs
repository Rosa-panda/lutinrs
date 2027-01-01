//! Latest app-selected camera readiness, not a device-use monitor.
use core::{
    ffi::CStr,
    sync::atomic::{AtomicU8, Ordering},
};
use std::ffi::CString;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CameraAvailabilityStatus {
    Unknown = 0,
    Available = 1,
    Unavailable = 2,
}

const READY: u8 = 1;
const PRIORITY: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraAvailabilityChanges {
    /// The latest matching readiness, if it changed in this batch.
    pub readiness: Option<CameraAvailabilityStatus>,
    /// Android's unscoped access-priority hint. It identifies no camera or app.
    pub access_priorities_changed: bool,
}
fn decode_changes(bits: u8, readiness: CameraAvailabilityStatus) -> Option<CameraAvailabilityChanges> {
    (bits != 0).then_some(CameraAvailabilityChanges {
        readiness: (bits & READY != 0).then_some(readiness),
        access_priorities_changed: bits & PRIORITY != 0,
    })
}

#[cfg(test)]
#[test]
fn priority_hint_never_fabricates_selected_camera_readiness() {
    use CameraAvailabilityStatus as Status;
    assert_eq!(decode_changes(0, Status::Available), None);
    let state = decode_changes(PRIORITY, Status::Unavailable).unwrap();
    assert_eq!(state.readiness, None);
    assert!(state.access_priorities_changed);
    let state = decode_changes(READY | PRIORITY, Status::Available).unwrap();
    assert_eq!(state.readiness, Some(Status::Available));
    assert!(state.access_priorities_changed);
}

struct SelectedState {
    id: CString,
    status: AtomicU8,
}
impl SelectedState {
    fn new(id: &CStr) -> Self {
        Self { id: id.to_owned(), status: AtomicU8::new(CameraAvailabilityStatus::Unknown as u8) }
    }
    fn publish(&self, id: &CStr, value: CameraAvailabilityStatus) -> bool {
        self.id.as_c_str() == id
            && self.status.swap(value as u8, Ordering::AcqRel) != value as u8
    }
    fn latest(&self) -> CameraAvailabilityStatus {
        match self.status.load(Ordering::Acquire) {
            1 => CameraAvailabilityStatus::Available,
            2 => CameraAvailabilityStatus::Unavailable,
            _ => CameraAvailabilityStatus::Unknown,
        }
    }
}

#[cfg(test)]
#[test]
fn camera_readiness_coalesces_only_the_selected_identity() {
    let state = SelectedState::new(c"selected");
    assert_eq!(state.latest(), CameraAvailabilityStatus::Unknown);
    assert!(!state.publish(c"another", CameraAvailabilityStatus::Available));
    assert_eq!(state.latest(), CameraAvailabilityStatus::Unknown);
    assert!(state.publish(c"selected", CameraAvailabilityStatus::Available));
    assert!(!state.publish(c"selected", CameraAvailabilityStatus::Available));
    assert!(!state.publish(c"another", CameraAvailabilityStatus::Unavailable));
    assert_eq!(state.latest(), CameraAvailabilityStatus::Available);
    assert!(state.publish(c"selected", CameraAvailabilityStatus::Unavailable));
    assert_eq!(state.latest(), CameraAvailabilityStatus::Unavailable);
}

#[cfg(target_os = "android")]
mod platform {
    use super::*;
    use crate::native::{CameraCharacteristicsSource, NativeEventCounter, NativeEventSender};
    use core::{ffi::{c_char, c_void}, num::NonZeroU64, ptr::NonNull, sync::atomic::AtomicUsize};
    use std::{collections::HashMap, io, os::fd::OwnedFd, sync::{Arc, Mutex, OnceLock, Weak}};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[non_exhaustive]
    pub enum CameraAvailabilityError {
        InvalidCameraId,
        CallbackTokenExhausted,
        WakeChannel(Option<i32>),
        Platform(i32),
    }

    impl core::fmt::Display for CameraAvailabilityError {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            match self {
                Self::InvalidCameraId => f.write_str("expected a selected camera ID"),
                Self::CallbackTokenExhausted => f.write_str("camera availability registration keys exhausted"),
                Self::WakeChannel(code) => write!(f, "could not create camera readiness counter: {code:?}"),
                Self::Platform(status) => write!(f, "Android camera availability returned status {status}"),
            }
        }
    }
    impl std::error::Error for CameraAvailabilityError {}

    type Hook = unsafe extern "C" fn(*mut c_void, *const c_char);
    #[repr(C)]
    struct Callbacks {
        context: *mut c_void,
        available: Option<Hook>,
        unavailable: Option<Hook>,
    }

    type PriorityHook = unsafe extern "C" fn(*mut c_void);
    type PhysicalHook = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char);

    // API 29 reserved six trailing pointer slots. API 30 assigned the
    // first two to optional physical callbacks without changing the size.
    #[repr(C)]
    struct ExtendedCallbacks {
        availability: Callbacks,
        priorities: Option<PriorityHook>,
        physical_available: Option<PhysicalHook>,
        physical_unavailable: Option<PhysicalHook>,
        reserved: [*mut c_void; 4],
    }

    type ExtendedFn = unsafe extern "C" fn(*mut c_void, *const ExtendedCallbacks) -> i32;
    #[derive(Clone, Copy)]
    struct ExtendedApi {
        register: ExtendedFn,
        unregister: ExtendedFn,
    }
    fn extended_api() -> Option<ExtendedApi> {
        static API: OnceLock<Option<ExtendedApi>> = OnceLock::new();
        *API.get_or_init(|| super::super::ndk_symbols::resolve_ndk_table(c"libcamera2ndk.so", |resolve| {
            let register = resolve(c"ACameraManager_registerExtendedAvailabilityCallback")?;
            let unregister = resolve(c"ACameraManager_unregisterExtendedAvailabilityCallback")?;
            // SAFETY: exact API 29 public functions, matched as a pair.
            Some(unsafe { ExtendedApi {
                register: core::mem::transmute::<*mut c_void, ExtendedFn>(register.as_ptr()),
                unregister: core::mem::transmute::<*mut c_void, ExtendedFn>(unregister.as_ptr()),
            } })
        }))
    }
    const _: () = {
        use core::mem::{offset_of, size_of};
        assert!(size_of::<ExtendedCallbacks>() == size_of::<usize>() * 10);
        assert!(offset_of!(ExtendedCallbacks, priorities) == size_of::<usize>() * 3);
        assert!(offset_of!(ExtendedCallbacks, physical_available) == size_of::<usize>() * 4);
        assert!(offset_of!(ExtendedCallbacks, reserved) == size_of::<usize>() * 6);
    };

    enum Registration {
        Basic(Box<Callbacks>),
        Extended(Box<ExtendedCallbacks>, ExtendedApi),
    }
    impl Registration {
        fn token(&self) -> usize {
            let callbacks = match self {
                Self::Basic(cb) => &**cb,
                Self::Extended(cb, _) => &cb.availability,
            };
            callbacks.context as usize
        }

        // SAFETY: same live manager and the exact original owned table.
        unsafe fn set_registered(&self, manager: NonNull<c_void>, enabled: bool) -> i32 {
            match self {
                Self::Basic(callback) => unsafe {
                    if enabled {
                        ACameraManager_registerAvailabilityCallback(manager.as_ptr(), &**callback)
                    } else {
                        ACameraManager_unregisterAvailabilityCallback(manager.as_ptr(), &**callback)
                    }
                },
                Self::Extended(callback, api) => unsafe {
                    let function = if enabled { api.register } else { api.unregister };
                    function(manager.as_ptr(), &**callback)
                },
            }
        }
    }

    #[link(name = "camera2ndk")]
    unsafe extern "C" {
        fn ACameraManager_registerAvailabilityCallback(manager: *mut c_void, callbacks: *const Callbacks) -> i32;
        fn ACameraManager_unregisterAvailabilityCallback(manager: *mut c_void, callbacks: *const Callbacks) -> i32;
    }

    struct ListenerState {
        selected: SelectedState,
        sender: Option<NativeEventSender>,
        pending: AtomicU8,
    }
    impl ListenerState {
        fn signal(&self, bits: u8) {
            if let Some(sender) = &self.sender {
                self.pending.fetch_or(bits, Ordering::AcqRel);
                // Never wait for the consumer. A full eventfd is already
                // readable. A later hint still retries if this wake fails.
                for _ in 0..2 {
                    match sender.notify(NonZeroU64::MIN) {
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        _ => break,
                    }
                }
            }
        }
    }
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    static LIVE: OnceLock<Mutex<HashMap<usize, Weak<ListenerState>>>> = OnceLock::new();

    fn registry() -> &'static Mutex<HashMap<usize, Weak<ListenerState>>> {
        LIVE.get_or_init(|| Mutex::new(HashMap::new()))
    }

    unsafe extern "C" fn available(context: *mut c_void, id: *const c_char) {
        // SAFETY: called by Android with a live, NUL-terminated camera id.
        unsafe { notify(context, id, CameraAvailabilityStatus::Available) }
    }

    unsafe extern "C" fn unavailable(context: *mut c_void, id: *const c_char) {
        // SAFETY: called by Android with a live, NUL-terminated camera id.
        unsafe { notify(context, id, CameraAvailabilityStatus::Unavailable) }
    }

    unsafe extern "C" fn priority_changed(context: *mut c_void) {
        // This public callback deliberately has no camera identifier.
        if let Some(state) = lookup(context) {
            state.signal(PRIORITY);
        }
    }

    fn lookup(context: *mut c_void) -> Option<Arc<ListenerState>> {
        registry().lock().unwrap_or_else(|e| e.into_inner())
            .get(&(context as usize)).and_then(Weak::upgrade)
    }

    unsafe fn notify(context: *mut c_void, id: *const c_char, value: CameraAvailabilityStatus) {
        if id.is_null() {
            return;
        }
        // Tokens are only matched, never interpreted as pointers into Rust.
        // Release the registry lock before reading and publishing state.
        if let Some(state) = lookup(context) {
            // SAFETY: Android owns the ID through this callback.
            if state.selected.publish(unsafe { CStr::from_ptr(id) }, value) {
                state.signal(READY);
            }
        }
    }

    /// Readiness of a single caller-selected ID. Coalesces changes; no
    /// opener, enumeration, occupancy source or event history is returned.
    pub struct CameraAvailability<'manager> {
        _owner: &'manager CameraCharacteristicsSource,
        manager: NonNull<c_void>,
        state: Arc<ListenerState>,
        wake: Option<NativeEventCounter>,
        callback: Registration,
        active: bool,
    }

    impl<'manager> CameraAvailability<'manager> {
        // SAFETY: manager is the public NDK handle owned by owner.
        pub(crate) unsafe fn register(
            owner: &'manager CameraCharacteristicsSource,
            manager: NonNull<c_void>,
            id: &CStr,
            with_events: bool,
        ) -> Result<Self, CameraAvailabilityError> {
            unsafe { Self::register_inner(owner, manager, id, with_events, None) }
        }

        // SAFETY: same sole app-owned manager as the ordinary registration.
        pub(crate) unsafe fn register_with_priorities(
            owner: &'manager CameraCharacteristicsSource,
            manager: NonNull<c_void>,
            id: &CStr,
        ) -> Result<Option<Self>, CameraAvailabilityError> {
            if id.is_empty() {
                return Err(CameraAvailabilityError::InvalidCameraId);
            }
            let Some(api) = extended_api() else { return Ok(None) };
            unsafe { Self::register_inner(owner, manager, id, true, Some(api)) }.map(Some)
        }

        unsafe fn register_inner(
            owner: &'manager CameraCharacteristicsSource,
            manager: NonNull<c_void>,
            id: &CStr,
            with_events: bool,
            extended: Option<ExtendedApi>,
        ) -> Result<Self, CameraAvailabilityError> {
            if id.is_empty() {
                return Err(CameraAvailabilityError::InvalidCameraId);
            }
            let token = NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |next| next.checked_add(1))
                .map_err(|_| CameraAvailabilityError::CallbackTokenExhausted)?;
            let (wake, sender) = if with_events {
                let counter = NativeEventCounter::new()
                    .map_err(|error| CameraAvailabilityError::WakeChannel(error.raw_os_error()))?;
                let sender = counter.sender()
                    .map_err(|error| CameraAvailabilityError::WakeChannel(error.raw_os_error()))?;
                (Some(counter), Some(sender))
            } else {
                (None, None)
            };
            let state = Arc::new(ListenerState {
                selected: SelectedState::new(id),
                sender,
                pending: AtomicU8::new(0),
            });
            let callbacks = Callbacks {
                context: token as *mut c_void,
                available: Some(available),
                unavailable: Some(unavailable),
            };
            let callback = match extended {
                None => Registration::Basic(Box::new(callbacks)),
                Some(api) => Registration::Extended(Box::new(ExtendedCallbacks {
                    availability: callbacks,
                    priorities: Some(priority_changed),
                    physical_available: None,
                    physical_unavailable: None,
                    reserved: [core::ptr::null_mut(); 4],
                }), api),
            };
            registry().lock().unwrap_or_else(|e| e.into_inner()).insert(token, Arc::downgrade(&state));
            // SAFETY: callback table is backed by this scope, and context is
            // an opaque integer key. Registration may post initial events.
            let status = unsafe { callback.set_registered(manager, true) };
            if status != 0 {
                registry().lock().unwrap_or_else(|e| e.into_inner()).remove(&token);
                return Err(CameraAvailabilityError::Platform(status));
            }
            Ok(Self { _owner: owner, manager, state, wake, callback, active: true })
        }

        /// Latest Android readiness hint; Unknown means no matching delivery yet.
        pub fn latest(&self) -> CameraAvailabilityStatus { self.state.selected.latest() }

        /// Duplicate the private readiness FD for polling. None means this
        /// subscription did not request a channel. Unregister the duplicate
        /// before closing; an eventfd does not generate EOF at shutdown.
        pub fn try_clone_poll_fd(&self) -> io::Result<Option<OwnedFd>> {
            self.wake.as_ref().map(NativeEventCounter::try_clone_poll_fd).transpose()
        }

        /// Drain the wake counter once, reading the newest snapshot if any.
        /// Neither the counter nor the snapshot is a history of transitions.
        pub fn take_status_change(&mut self) -> io::Result<Option<CameraAvailabilityStatus>> {
            Ok(self.take_changes()?.and_then(|changes| changes.readiness))
        }

        /// Drain the private wake counter and return coalesced reasons.
        /// Extended callers should use this instead of take_status_change.
        /// A wake can be stale if a racing callback's flag was already read.
        pub fn take_changes(&mut self) -> io::Result<Option<CameraAvailabilityChanges>> {
            let Some(counter) = self.wake.as_mut() else { return Ok(None) };
            if counter.try_take()?.is_none() { return Ok(None); }
            let bits = self.state.pending.swap(0, Ordering::AcqRel);
            Ok(decode_changes(bits, self.latest()))
        }

        /// Unregister and consume the subscription; not a camera operation.
        pub fn close(mut self) -> Result<(), CameraAvailabilityError> { self.stop() }

        fn stop(&mut self) -> Result<(), CameraAvailabilityError> {
            if !core::mem::replace(&mut self.active, false) {
                return Ok(());
            }
            // Invalidate the registry entry before unregister. Android may
            // already have queued callbacks. They see an inert token, not a
            // dereferenceable pointer to a dropped Rust value.
            registry().lock().unwrap_or_else(|e| e.into_inner())
                .remove(&self.callback.token());
            // SAFETY: same live manager, exact same callback table and key.
            let status = unsafe { self.callback.set_registered(self.manager, false) };
            if status == 0 { Ok(()) } else { Err(CameraAvailabilityError::Platform(status)) }
        }
    }

    impl Drop for CameraAvailability<'_> {
        fn drop(&mut self) { let _ = self.stop(); }
    }
}
#[cfg(target_os = "android")]
pub use platform::{CameraAvailability, CameraAvailabilityError};
