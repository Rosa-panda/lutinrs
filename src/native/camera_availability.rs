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

    #[link(name = "camera2ndk")]
    unsafe extern "C" {
        fn ACameraManager_registerAvailabilityCallback(manager: *mut c_void, callbacks: *const Callbacks) -> i32;
        fn ACameraManager_unregisterAvailabilityCallback(manager: *mut c_void, callbacks: *const Callbacks) -> i32;
    }

    struct ListenerState {
        selected: SelectedState,
        sender: Option<NativeEventSender>,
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

    unsafe fn notify(context: *mut c_void, id: *const c_char, value: CameraAvailabilityStatus) {
        if id.is_null() {
            return;
        }
        // Tokens are only matched, never interpreted as pointers into Rust.
        // Release the registry lock before reading and publishing state.
        let state = registry().lock().unwrap_or_else(|e| e.into_inner())
            .get(&(context as usize)).and_then(Weak::upgrade);
        if let Some(state) = state {
            // SAFETY: Android owns the ID through this callback.
            if state.selected.publish(unsafe { CStr::from_ptr(id) }, value) {
                if let Some(sender) = &state.sender {
                    // No callback thread waits for the consumer. A full
                    // counter is already readable; a bounded EINTR retry
                    // doesn't turn a hint into an unbounded operation.
                    for _ in 0..2 {
                        match sender.notify(NonZeroU64::MIN) {
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                            _ => break,
                        }
                    }
                }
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
        callback: Box<Callbacks>,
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
            let state = Arc::new(ListenerState { selected: SelectedState::new(id), sender });
            let callback = Box::new(Callbacks {
                context: token as *mut c_void,
                available: Some(available),
                unavailable: Some(unavailable),
            });
            registry().lock().unwrap_or_else(|e| e.into_inner()).insert(token, Arc::downgrade(&state));
            // SAFETY: callback table is backed by this scope, and context is
            // an opaque integer key. Registration may post initial events.
            let status = unsafe { ACameraManager_registerAvailabilityCallback(manager.as_ptr(), &*callback) };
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
            let Some(counter) = self.wake.as_mut() else { return Ok(None) };
            let changed = counter.try_take()?.is_some();
            Ok(changed.then(|| self.latest()))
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
                .remove(&(self.callback.context as usize));
            // SAFETY: same live manager, exact same callback table and key.
            let status = unsafe {
                ACameraManager_unregisterAvailabilityCallback(self.manager.as_ptr(), &*self.callback)
            };
            if status == 0 { Ok(()) } else { Err(CameraAvailabilityError::Platform(status)) }
        }
    }

    impl Drop for CameraAvailability<'_> {
        fn drop(&mut self) { let _ = self.stop(); }
    }
}
#[cfg(target_os = "android")]
pub use platform::{CameraAvailability, CameraAvailabilityError};
