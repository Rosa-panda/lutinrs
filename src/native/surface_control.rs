//! Direct public NDK app-owned child SurfaceControl transactions.
//! Only this application's NativeWindow and HardwareBuffer are accepted;
//! no display capture, external layers, or access to system compositor state.
use super::surface_commit_state::State;
use super::{HardwareBuffer, NativeWindow, SurfaceCommitStatus};
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::{self, NonNull},
    sync::atomic::{AtomicUsize, Ordering},
};
use std::{
    collections::HashMap,
    os::fd::{IntoRawFd, OwnedFd},
    sync::{Arc, Mutex, OnceLock, Weak},
};
#[repr(C)]
struct Control {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Transaction {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Stats {
    _opaque: [u8; 0],
}
type Complete = unsafe extern "C" fn(*mut c_void, *mut Stats);
struct Api {
    create_layer: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut Control,
    release_layer: unsafe extern "C" fn(*mut Control),
    create_transaction: unsafe extern "C" fn() -> *mut Transaction,
    delete_transaction: unsafe extern "C" fn(*mut Transaction),
    apply: unsafe extern "C" fn(*mut Transaction),
    reparent: unsafe extern "C" fn(*mut Transaction, *mut Control, *mut Control),
    visibility: unsafe extern "C" fn(*mut Transaction, *mut Control, i8),
    buffer: unsafe extern "C" fn(*mut Transaction, *mut Control, *mut c_void, i32),
    complete: unsafe extern "C" fn(*mut Transaction, *mut c_void, Complete),
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
static API: OnceLock<Option<Api>> = OnceLock::new();
fn api() -> Result<&'static Api, SurfaceLayerError> {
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
            ($name:expr,$kind:ty) => {{
                let symbol = NonNull::new(unsafe { dlsym(handle.as_ptr(), $name.as_ptr()) })?;
                unsafe { core::mem::transmute::<*mut c_void, $kind>(symbol.as_ptr()) }
            }};
        }
        let result = Api {
            create_layer: get!(
                c"ASurfaceControl_createFromWindow",
                unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut Control
            ),
            release_layer: get!(
                c"ASurfaceControl_release",
                unsafe extern "C" fn(*mut Control)
            ),
            create_transaction: get!(
                c"ASurfaceTransaction_create",
                unsafe extern "C" fn() -> *mut Transaction
            ),
            delete_transaction: get!(
                c"ASurfaceTransaction_delete",
                unsafe extern "C" fn(*mut Transaction)
            ),
            apply: get!(
                c"ASurfaceTransaction_apply",
                unsafe extern "C" fn(*mut Transaction)
            ),
            reparent: get!(
                c"ASurfaceTransaction_reparent",
                unsafe extern "C" fn(*mut Transaction, *mut Control, *mut Control)
            ),
            visibility: get!(
                c"ASurfaceTransaction_setVisibility",
                unsafe extern "C" fn(*mut Transaction, *mut Control, i8)
            ),
            buffer: get!(
                c"ASurfaceTransaction_setBuffer",
                unsafe extern "C" fn(*mut Transaction, *mut Control, *mut c_void, i32)
            ),
            complete: get!(
                c"ASurfaceTransaction_setOnComplete",
                unsafe extern "C" fn(*mut Transaction, *mut c_void, Complete)
            ),
        };
        core::mem::forget(guard);
        Some(result)
    })
    .as_ref()
    .ok_or(SurfaceLayerError::Unavailable)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceLayerError {
    Unavailable,
    Closed,
    Pending,
    InvalidBuffer,
    AllocationFailed,
    TokenExhausted,
    RegistryUnavailable,
}
impl core::fmt::Display for SurfaceLayerError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SurfaceLayerError {}
static NEXT: AtomicUsize = AtomicUsize::new(1);
static CALLBACKS: OnceLock<Mutex<HashMap<usize, Weak<State>>>> = OnceLock::new();
fn callbacks() -> &'static Mutex<HashMap<usize, Weak<State>>> {
    CALLBACKS.get_or_init(|| Mutex::new(HashMap::new()))
}
unsafe extern "C" fn complete(data: *mut c_void, _stats: *mut Stats) {
    // Completion may run on any framework thread. The opaque token is
    // never dereferenced. The stats pointer never leaves the callback.
    let state = callbacks()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&data.addr()))
        .and_then(|state| state.upgrade());
    if let Some(state) = state {
        state.transition(1);
    }
}
/// A read-only status handle, independent of the native layer lifetime.
/// Completion is for the transaction, NOT permission to reuse the current
/// displayed buffer; previous release-fence handling is a later API.
#[derive(Clone)]
pub struct SurfaceCommit(Arc<State>);
impl SurfaceCommit {
    pub fn status(&self) -> SurfaceCommitStatus {
        self.0.status()
    }
}
struct Tx<'a> {
    api: &'a Api,
    raw: NonNull<Transaction>,
}
impl<'a> Tx<'a> {
    fn new(api: &'a Api) -> Result<Self, SurfaceLayerError> {
        Ok(Self {
            api,
            raw: NonNull::new(unsafe { (api.create_transaction)() })
                .ok_or(SurfaceLayerError::AllocationFailed)?,
        })
    }
}
impl Drop for Tx<'_> {
    fn drop(&mut self) {
        unsafe {
            (self.api.delete_transaction)(self.raw.as_ptr());
        }
    }
}
/// Before a transaction is applied, a failure returns the original buffer
/// and fence unchanged rather than dropping an expensive allocation.
pub struct SurfaceSubmitError {
    pub error: SurfaceLayerError,
    pub buffer: HardwareBuffer,
    pub acquire_fence: Option<OwnedFd>,
}
impl core::fmt::Debug for SurfaceSubmitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SurfaceSubmitError")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}
impl core::fmt::Display for SurfaceSubmitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.error.fmt(f)
    }
}
impl std::error::Error for SurfaceSubmitError {}
/// A child layer of this app's own live producer window. Holds the parent
/// exclusively, and owns one pending transaction and its current immutable
/// buffer. Replaced buffers are not returned for reuse without a release fence.
pub struct AppSurfaceLayer<'window> {
    api: &'static Api,
    control: Option<NonNull<Control>>,
    pending: Option<(usize, Arc<State>)>,
    current: Option<HardwareBuffer>,
    _parent: PhantomData<&'window mut NativeWindow>,
    _owned_parent: Option<NativeWindow>,
}
impl<'window> AppSurfaceLayer<'window> {
    pub fn new(parent: &'window mut NativeWindow) -> Result<Self, SurfaceLayerError> {
        Self::create(parent)
    }
    fn create(parent: &NativeWindow) -> Result<Self, SurfaceLayerError> {
        let api = api()?;
        let raw =
            unsafe { (api.create_layer)(parent.as_raw().as_ptr(), c"LutinRS own child".as_ptr()) };
        Ok(Self {
            api,
            control: Some(NonNull::new(raw).ok_or(SurfaceLayerError::Unavailable)?),
            pending: None,
            current: None,
            _parent: PhantomData,
            _owned_parent: None,
        })
    }
    /// Submit a private immutable app buffer for this child layer.
    /// # Safety
    /// The buffer is app-owned and has no unsynchronized CPU/GPU writer.
    /// If an acquire fence is supplied it is an owned native sync fence
    /// for that exact buffer's pending writes; -1 otherwise means already
    /// synchronized. The caller cannot keep or reuse an alias for writing
    /// until the compositor releases it. The fence is transferred once.
    pub unsafe fn submit(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        let prepared = (|| {
            let control = self.control.ok_or(SurfaceLayerError::Closed)?;
            if self
                .pending
                .as_ref()
                .is_some_and(|(_, state)| state.status() == SurfaceCommitStatus::Pending)
            {
                return Err(SurfaceLayerError::Pending);
            }
            if !buffer.gpu_importable() {
                return Err(SurfaceLayerError::InvalidBuffer);
            }
            let tx = Tx::new(self.api)?;
            let token = NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| SurfaceLayerError::TokenExhausted)?;
            let state = Arc::new(State::new());
            callbacks()
                .lock()
                .map_err(|_| SurfaceLayerError::RegistryUnavailable)?
                .insert(token, Arc::downgrade(&state));
            Ok((control, tx, token, state))
        })();
        let (control, tx, token, state) = match prepared {
            Ok(value) => value,
            Err(error) => {
                return Err(SurfaceSubmitError {
                    error,
                    buffer,
                    acquire_fence,
                })
            }
        };
        let fence = acquire_fence.map(IntoRawFd::into_raw_fd).unwrap_or(-1);
        // Public setBuffer transfers fence ownership and apply takes its
        // own hardware-buffer reference; we retain only our app reference.
        unsafe {
            (self.api.buffer)(
                tx.raw.as_ptr(),
                control.as_ptr(),
                buffer.as_raw().as_ptr(),
                fence,
            );
            (self.api.visibility)(tx.raw.as_ptr(), control.as_ptr(), 1);
            (self.api.complete)(
                tx.raw.as_ptr(),
                core::ptr::without_provenance_mut(token),
                complete,
            );
            (self.api.apply)(tx.raw.as_ptr());
        }
        self.pending = Some((token, state.clone()));
        self.current = Some(buffer);
        Ok(SurfaceCommit(state))
    }
    fn cancel_pending(&mut self) {
        if let Some((token, state)) = self.pending.take() {
            state.transition(2);
            if let Ok(mut map) = callbacks().lock() {
                map.remove(&token);
            }
        }
    }
    /// Explicitly detach only this child, then release our own reference.
    /// Detach is asynchronous; no claim that the compositor has retired all
    /// buffers or that the buffer can immediately be rewritten.
    pub fn close(&mut self) -> Result<(), SurfaceLayerError> {
        let Some(control) = self.control else {
            return Ok(());
        };
        let tx = Tx::new(self.api)?;
        unsafe {
            (self.api.visibility)(tx.raw.as_ptr(), control.as_ptr(), 0);
            (self.api.reparent)(tx.raw.as_ptr(), control.as_ptr(), ptr::null_mut());
            (self.api.apply)(tx.raw.as_ptr());
            (self.api.release_layer)(control.as_ptr());
        }
        self.control = None;
        self.cancel_pending();
        self.current.take();
        Ok(())
    }
}
impl AppSurfaceLayer<'static> {
    /// Retain the supplied producer across Activity callbacks by moving its
    /// existing owned reference into the layer. This does not extend the
    /// Android surface lifecycle: close/drop before returning from the
    /// matching surface-destroyed callback. On failure the window is returned.
    pub fn from_owned_window(
        parent: NativeWindow,
    ) -> Result<Self, (SurfaceLayerError, NativeWindow)> {
        match Self::create(&parent) {
            Ok(mut child) => {
                child._owned_parent = Some(parent);
                Ok(child)
            }
            Err(error) => Err((error, parent)),
        }
    }
}
impl Drop for AppSurfaceLayer<'_> {
    fn drop(&mut self) {
        if self.close().is_err() {
            // Best effort: no dangling callback storage even if native
            // transaction allocation fails while the app's layer is ending.
            self.cancel_pending();
            if let Some(control) = self.control.take() {
                unsafe {
                    (self.api.release_layer)(control.as_ptr());
                }
            }
        }
    }
}
