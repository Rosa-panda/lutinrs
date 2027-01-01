//! Direct public NDK app-owned child SurfaceControl transactions.
//! Only this application's NativeWindow and HardwareBuffer are accepted;
//! no display capture, external layers, or access to system compositor state.
use super::surface_commit_state::State;
use super::{
    BufferRotation, HardwareBuffer, LayerColorSpace, NativePresentationTarget, SyncFence,
    NativeWindow, PixelRect, SurfaceBufferStyle, SurfaceCommitStatus, SurfaceReleaseStatus,
};
use super::{LayerPlacement, SurfaceComposition};
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::{self, NonNull},
    sync::atomic::{AtomicUsize, Ordering},
};
use std::{
    collections::HashMap,
    os::fd::{AsFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd},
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
type FrameTimelineSetter = unsafe extern "C" fn(*mut Transaction, i64);
type AlphaSetter = unsafe extern "C" fn(*mut Transaction, *mut Control, f32);
type PositionSetter = unsafe extern "C" fn(*mut Transaction, *mut Control, i32, i32);
type ScaleSetter = unsafe extern "C" fn(*mut Transaction, *mut Control, f32, f32);
type ColorSetter = unsafe extern "C" fn(*mut Transaction, *mut Control, u32);
type TransformSetter = unsafe extern "C" fn(*mut Transaction, *mut Control, i32);
type DamageSetter = unsafe extern "C" fn(*mut Transaction, *mut Control, *const PixelRect, u32);
type LatchGetter = unsafe extern "C" fn(*mut Stats) -> i64;
type PresentFenceGetter = unsafe extern "C" fn(*mut Stats) -> i32;
struct Api {
    create_layer: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut Control,
    release_layer: unsafe extern "C" fn(*mut Control),
    create_transaction: unsafe extern "C" fn() -> *mut Transaction,
    delete_transaction: unsafe extern "C" fn(*mut Transaction),
    apply: unsafe extern "C" fn(*mut Transaction),
    timeline: Option<FrameTimelineSetter>,
    damage: Option<DamageSetter>,
    transform: Option<TransformSetter>,
    color: Option<ColorSetter>,
    position: Option<PositionSetter>,
    scale: Option<ScaleSetter>,
    alpha: Option<AlphaSetter>,
    presentation: Option<(LatchGetter, PresentFenceGetter)>,
    reparent: unsafe extern "C" fn(*mut Transaction, *mut Control, *mut Control),
    visibility: unsafe extern "C" fn(*mut Transaction, *mut Control, i8),
    buffer: unsafe extern "C" fn(*mut Transaction, *mut Control, *mut c_void, i32),
    complete: unsafe extern "C" fn(*mut Transaction, *mut c_void, Complete),
    stats_layers: unsafe extern "C" fn(*mut Stats, *mut *mut *mut Control, *mut usize),
    release_stats_layers: unsafe extern "C" fn(*mut *mut Control),
    previous_fence: unsafe extern "C" fn(*mut Stats, *mut Control) -> i32,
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
        let latch = NonNull::new(unsafe {
            dlsym(
                handle.as_ptr(),
                c"ASurfaceTransactionStats_getLatchTime".as_ptr(),
            )
        });
        let present_fence = NonNull::new(unsafe {
            dlsym(
                handle.as_ptr(),
                c"ASurfaceTransactionStats_getPresentFenceFd".as_ptr(),
            )
        });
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
            timeline: NonNull::new(unsafe {
                dlsym(
                    handle.as_ptr(),
                    c"ASurfaceTransaction_setFrameTimeline".as_ptr(),
                )
            })
            .map(|ptr| unsafe {
                core::mem::transmute::<*mut c_void, FrameTimelineSetter>(ptr.as_ptr())
            }),
            alpha: NonNull::new(unsafe {
                dlsym(
                    handle.as_ptr(),
                    c"ASurfaceTransaction_setBufferAlpha".as_ptr(),
                )
            })
            .map(|ptr| unsafe { core::mem::transmute::<*mut c_void, AlphaSetter>(ptr.as_ptr()) }),
            position: NonNull::new(unsafe {
                dlsym(handle.as_ptr(), c"ASurfaceTransaction_setPosition".as_ptr())
            })
            .map(|ptr| unsafe {
                core::mem::transmute::<*mut c_void, PositionSetter>(ptr.as_ptr())
            }),
            scale: NonNull::new(unsafe {
                dlsym(handle.as_ptr(), c"ASurfaceTransaction_setScale".as_ptr())
            })
            .map(|ptr| unsafe { core::mem::transmute::<*mut c_void, ScaleSetter>(ptr.as_ptr()) }),
            color: NonNull::new(unsafe {
                dlsym(
                    handle.as_ptr(),
                    c"ASurfaceTransaction_setBufferDataSpace".as_ptr(),
                )
            })
            .map(|ptr| unsafe { core::mem::transmute::<*mut c_void, ColorSetter>(ptr.as_ptr()) }),
            transform: NonNull::new(unsafe {
                dlsym(
                    handle.as_ptr(),
                    c"ASurfaceTransaction_setBufferTransform".as_ptr(),
                )
            })
            .map(|ptr| unsafe {
                core::mem::transmute::<*mut c_void, TransformSetter>(ptr.as_ptr())
            }),
            damage: NonNull::new(unsafe {
                dlsym(
                    handle.as_ptr(),
                    c"ASurfaceTransaction_setDamageRegion".as_ptr(),
                )
            })
            .map(|ptr| unsafe { core::mem::transmute::<*mut c_void, DamageSetter>(ptr.as_ptr()) }),
            presentation: latch
                .zip(present_fence)
                .map(|(latch, present_fence)| unsafe {
                    (
                        core::mem::transmute::<*mut c_void, LatchGetter>(latch.as_ptr()),
                        core::mem::transmute::<*mut c_void, PresentFenceGetter>(
                            present_fence.as_ptr(),
                        ),
                    )
                }),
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
            stats_layers: get!(
                c"ASurfaceTransactionStats_getASurfaceControls",
                unsafe extern "C" fn(*mut Stats, *mut *mut *mut Control, *mut usize)
            ),
            release_stats_layers: get!(
                c"ASurfaceTransactionStats_releaseASurfaceControls",
                unsafe extern "C" fn(*mut *mut Control)
            ),
            previous_fence: get!(
                c"ASurfaceTransactionStats_getPreviousReleaseFenceFd",
                unsafe extern "C" fn(*mut Stats, *mut Control) -> i32
            ),
        };
        core::mem::forget(guard);
        Some(result)
    })
    .as_ref()
    .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceControl (Android 10, API 29)" })
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SurfaceLayerError {
    Unavailable,
    DeviceUnsupported { requires: &'static str },
    Closed,
    Pending,
    InvalidBuffer,
    NoCurrentBuffer,
    InvalidDamage,
    AllocationFailed,
    TokenExhausted,
    RegistryUnavailable,
}
impl core::fmt::Display for SurfaceLayerError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unavailable => f.write_str("Android could not create a surface layer for this window; wait for the next surface-created callback and retry"),
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::Closed => f.write_str("This surface layer was closed; create a new layer"),
            Self::Pending => f.write_str("The previous commit is still pending; wait for its completion before committing again"),
            Self::InvalidBuffer => f.write_str("Pass a buffer that is neither on screen now nor still held by the pending commit; rotate between at least three buffers"),
            Self::NoCurrentBuffer => f.write_str("Set a buffer on this layer before changing only its damage or properties"),
            Self::InvalidDamage => f.write_str("Pass damage rectangles inside the buffer with positive width and height"),
            Self::AllocationFailed => f.write_str("Android could not allocate a surface transaction; free memory and retry"),
            Self::TokenExhausted => f.write_str("The process used up its surface commit IDs; restart the process"),
            Self::RegistryUnavailable => f.write_str("The commit registry is unusable because a thread panicked while holding it; restart the process"),
        }
    }
}
impl std::error::Error for SurfaceLayerError {}
static NEXT: AtomicUsize = AtomicUsize::new(1);
struct ReleaseSlot {
    expected_layer: usize,
    fence: Mutex<Option<OwnedFd>>,
}
struct Callback {
    state: Weak<State>,
    release: Option<Weak<ReleaseSlot>>,
    presentation: Option<Weak<PresentationSlot>>,
}
static CALLBACKS: OnceLock<Mutex<HashMap<usize, Callback>>> = OnceLock::new();
fn callbacks() -> &'static Mutex<HashMap<usize, Callback>> {
    CALLBACKS.get_or_init(|| Mutex::new(HashMap::new()))
}
unsafe extern "C" fn complete(data: *mut c_void, stats: *mut Stats) {
    // Completion may run on any framework thread. The opaque token is
    // never dereferenced. The stats pointer never leaves the callback.
    let entry = callbacks()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&data.addr()));
    if let Some(entry) = entry {
        if let Some(state) = entry.state.upgrade() {
            if let Some(release) = entry.release.and_then(|slot| slot.upgrade()) {
                record_release(stats, &release);
            }
            if let Some(report) = entry.presentation.and_then(|slot| slot.upgrade()) {
                record_presentation(stats, &report);
            }
            state.transition(1);
        }
    }
}

fn record_release(stats: *mut Stats, release: &ReleaseSlot) {
    let Ok(api) = api() else { return };
    if stats.is_null() {
        return;
    }
    let (mut layers, mut count) = (ptr::null_mut(), 0);
    // SAFETY: completion scope owns valid stats and exact out pointer layout.
    unsafe { (api.stats_layers)(stats, &mut layers, &mut count) };
    if layers.is_null() {
        return;
    }
    // This transaction touches exactly one private child. The list and its
    // entries live within this callback; never use a cached control pointer
    // or ask Android for stats of a control not present (it can fatally abort).
    let fd = if count == 1 {
        let child = unsafe { *layers };
        if !child.is_null() && child.addr() == release.expected_layer {
            unsafe { (api.previous_fence)(stats, child) }
        } else {
            -1
        }
    } else {
        -1
    };
    unsafe { (api.release_stats_layers)(layers) };
    // AOSP can also return -1 on a failed dup. No independently held
    // descriptor means no return of a mutable buffer to the caller.
    if fd >= 0 {
        let fence = unsafe { OwnedFd::from_raw_fd(fd) };
        if let Ok(mut slot) = release.fence.lock() {
            *slot = Some(fence);
        }
    }
}

type PresentationSlot = Mutex<Option<SurfacePresentationReport>>;

/// Native evidence associated with exactly one completed transaction.
/// A latch timestamp is not presentation timing. A missing fence is not
/// proof of presentation and never permits reusing a displayed buffer.
pub struct SurfacePresentationReport {
    pub latch_time_ns: Option<u64>,
    pub present_fence: Option<SyncFence>,
}

fn record_presentation(stats: *mut Stats, slot: &PresentationSlot) {
    if stats.is_null() {
        return;
    }
    let Some((latch, fence)) = api().ok().and_then(|api| api.presentation) else {
        return;
    };
    // SAFETY: completion stats are live in this callback only; nonnegative
    // FDs are independently owned by the recipient, including descriptor 0.
    let timestamp = unsafe { latch(stats) };
    let fd = unsafe { fence(stats) };
    let latch_time_ns = u64::try_from(timestamp).ok().filter(|time| *time != 0);
    let present_fence =
        (fd >= 0).then(|| SyncFence::from_native_owned(unsafe { OwnedFd::from_raw_fd(fd) }));
    if let Ok(mut slot) = slot.lock() {
        *slot = Some(SurfacePresentationReport {
            latch_time_ns,
            present_fence,
        });
    }
}

/// A read-only status handle, independent of the native layer lifetime.
/// Completion is for the transaction, NOT permission to reuse the current
/// displayed buffer. A separate release token is required for the previous buffer.
#[derive(Clone)]
pub struct SurfaceCommit {
    state: Arc<State>,
    presentation: Option<Arc<PresentationSlot>>,
}
impl SurfaceCommit {
    pub fn status(&self) -> SurfaceCommitStatus {
        self.state.status()
    }

    /// Take the optional report once across all ticket clones, after completion.
    pub fn take_presentation_report(&self) -> Option<SurfacePresentationReport> {
        if self.status() != SurfaceCommitStatus::Completed {
            return None;
        }
        self.presentation.as_ref()?.lock().ok()?.take()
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
/// A previous app buffer paired with the compositor's separately owned
/// release fence. It is not the buffer displayed by the current transaction.
pub struct RetiredSurfaceBuffer {
    buffer: HardwareBuffer,
    release_fence: SyncFence,
}
/// Result of checking a retired buffer without waiting. A non-successful
/// result preserves the exact old buffer and fence together.
pub enum SurfaceReclaim {
    Released(HardwareBuffer),
    Unreleased {
        retired: RetiredSurfaceBuffer,
        status: std::io::Result<SurfaceReleaseStatus>,
    },
}
impl RetiredSurfaceBuffer {
    /// The fence may still be unsignaled. Borrow it to establish completion.
    pub fn release_fence(&self) -> BorrowedFd<'_> {
        self.release_fence.as_fd()
    }
    /// Inspect the aggregate NDK sync-file status without waiting. For
    /// recurring work, wait on FD readiness first; this diagnostic query
    /// can allocate native metadata. Only Signaled indicates success.
    pub fn release_status(&self) -> std::io::Result<SurfaceReleaseStatus> {
        self.release_fence.status()
    }
    /// Check the exact release fence and return the old buffer only after
    /// libsync confirms a successful signal. No fence wait is performed.
    ///
    /// # Safety
    /// The caller must ensure no other native consumer retains access to
    /// this allocation, apart from the app child tracked by this token.
    pub unsafe fn try_reclaim(self) -> SurfaceReclaim {
        let status = self.release_status();
        if matches!(status, Ok(SurfaceReleaseStatus::Signaled)) {
            SurfaceReclaim::Released(self.buffer)
        } else {
            SurfaceReclaim::Unreleased {
                retired: self,
                status,
            }
        }
    }

    /// # Safety
    /// The caller must have verified successful release-fence completion
    /// and ensured no other native consumer retains access to this buffer.
    pub unsafe fn into_released_buffer(self) -> HardwareBuffer {
        self.buffer
    }
}
struct Pending {
    token: usize,
    state: Arc<State>,
    previous: Option<(HardwareBuffer, Arc<ReleaseSlot>)>,
}
/// An explicit visibility request for an app-owned child layer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SurfaceLayerVisibility {
    Hidden,
    Shown,
}

/// Old name of [`SurfaceControl`].
#[deprecated(note = "renamed to SurfaceControl")]
pub type AppSurfaceLayer<'window> = SurfaceControl<'window>;

/// A child layer of this app's own live producer window. Holds the parent
/// exclusively, and owns one pending transaction and its current immutable
/// buffer. An optional previous release token never exposes the current buffer.
#[doc(alias = "ASurfaceControl")]
#[doc(alias = "AppSurfaceLayer")]
pub struct SurfaceControl<'window> {
    api: &'static Api,
    control: Option<NonNull<Control>>,
    pending: Option<Pending>,
    current: Option<HardwareBuffer>,
    requires_explicit_full_damage: bool,
    current_composition: SurfaceComposition,
    _parent: PhantomData<&'window mut NativeWindow>,
    _owned_parent: Option<NativeWindow>,
}
impl<'window> SurfaceControl<'window> {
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
            requires_explicit_full_damage: false,
            current_composition: SurfaceComposition::default(),
            _parent: PhantomData,
            _owned_parent: None,
        })
    }
    /// Change visibility of this child without submitting another buffer or
    /// taking ownership of any fence. Showing requires an existing buffer;
    /// a buffer transaction still pending rejects the request. No previous
    /// release receipt is consumed, and the next buffer submission shows
    /// the layer as usual. Success means submitted, not displayed.
    pub fn request_visibility(
        &mut self,
        visibility: SurfaceLayerVisibility,
    ) -> Result<(), SurfaceLayerError> {
        let control = self.control.ok_or(SurfaceLayerError::Closed)?;
        if self.pending.as_ref().is_some_and(|p| p.state.status() == SurfaceCommitStatus::Pending) {
            return Err(SurfaceLayerError::Pending);
        }
        let state = match visibility {
            SurfaceLayerVisibility::Hidden => 0,
            SurfaceLayerVisibility::Shown if self.current.is_some() => 1,
            SurfaceLayerVisibility::Shown => return Err(SurfaceLayerError::NoCurrentBuffer),
        };
        let tx = Tx::new(self.api)?;
        // SAFETY: both handles belong to this app's child and live through
        // submission. These are property-only transactions on its owner thread.
        unsafe {
            (self.api.visibility)(tx.raw.as_ptr(), control.as_ptr(), state);
            (self.api.apply)(tx.raw.as_ptr());
        }
        Ok(())
    }

    /// Submit a private immutable app buffer for this child layer.
    /// # Safety
    /// The buffer is app-owned and has no unsynchronized CPU/GPU writer.
    /// If an acquire fence is supplied it is an owned native sync fence
    /// for that exact buffer's pending writes; -1 otherwise means already
    /// synchronized. The caller cannot keep or reuse an alias for writing
    /// until the compositor releases it. The buffer must not be in use by
    /// another presentation or native consumer when asking for reuse.
    /// The fence is transferred once.
    pub unsafe fn submit(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        unsafe {
            self.submit_inner(
                buffer,
                acquire_fence,
                None,
                false,
                None,
                SurfaceComposition::default(),
            )
        }
    }

    /// Submit with a fresh API33 Choreographer frame-timeline target.
    /// The target is consumed even on failure; retry with a fresh callback.
    /// Android can ignore a stale target and does not report when it did.
    /// The completion/release contract is the same as for submit.
    ///
    /// # Safety
    /// The same buffer ownership, producer synchronization and exact
    /// acquire-fence requirements as `submit` apply.
    pub unsafe fn submit_for_timeline(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
        target: NativePresentationTarget,
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        unsafe {
            self.submit_inner(
                buffer,
                acquire_fence,
                Some(target),
                false,
                None,
                SurfaceComposition::default(),
            )
        }
    }

    /// Submit and opt in to completion-time latch and presentation evidence.
    /// The optional timeline target is consumed as in submit_for_timeline.
    /// The bridge does not acquire a presentation descriptor for ordinary submit.
    ///
    /// # Safety
    /// The buffer ownership and producer-fence requirements of submit apply.
    pub unsafe fn submit_observed(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
        target: Option<NativePresentationTarget>,
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        unsafe {
            self.submit_inner(
                buffer,
                acquire_fence,
                target,
                true,
                None,
                SurfaceComposition::default(),
            )
        }
    }

    /// Submit a replacement with an explicit compositor damage hint.
    /// Rectangles use incoming buffer coordinates (right/bottom exclusive).
    /// Requires 1–8 in-bounds rectangles and a completed previous buffer with
    /// the same dimensions and pixel format. Use ordinary submit for the first
    /// frame, a layout change, or if the changed pixels are not known.
    /// Latch/present observation and the optional timeline target work as in
    /// submit_observed. Damage is a hint, not evidence of reduced work.
    ///
    /// # Safety
    /// The buffer ownership and producer-fence requirements of submit apply.
    /// Initialize the entire buffer; all differences from the last submitted
    /// frame must be covered even when reusing an older allocation.
    pub unsafe fn submit_damaged(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
        target: Option<NativePresentationTarget>,
        observe: bool,
        rectangles: &[PixelRect],
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        unsafe {
            self.submit_inner(
                buffer,
                acquire_fence,
                target,
                observe,
                Some(rectangles),
                SurfaceComposition::default(),
            )
        }
    }

    /// Whether this runtime exports the optional API-31 transform setter.
    pub fn supports_rotation(&self) -> bool {
        self.api.transform.is_some()
    }

    /// Submit a complete app buffer with a SurfaceControl rotation.
    /// The transform is set in the same transaction as the buffer. A later
    /// ordinary full submit restores identity, not the old transform.
    /// Rotate a layer, not CPU memory, other apps, or the physical display.
    ///
    /// # Safety
    /// The same ownership and producer-fence requirements as submit apply.
    /// Provide a fully initialized image. A timeline target is consumed on
    /// failure just as in submit_for_timeline.
    pub unsafe fn submit_rotated(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
        rotation: BufferRotation,
        target: Option<NativePresentationTarget>,
        observe: bool,
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        unsafe {
            self.submit_styled(
                buffer,
                acquire_fence,
                SurfaceBufferStyle {
                    rotation,
                    color_space: LayerColorSpace::Srgb,
                },
                target,
                observe,
            )
        }
    }

    /// Submit complete initialized pixels, tagging their rotation and color
    /// space in the same app-owned layer transaction. Android interprets the
    /// tag; it is not a Rust pixel conversion or a wide-gamut display guarantee.
    /// Ordinary full submissions restore identity and the NDK's sRGB default.
    ///
    /// # Safety
    /// Buffer, and any acquire fence, must satisfy the ownership and producer
    /// synchronization requirements of submit. Color selection must describe
    /// the caller's actual pixel encoding.
    pub unsafe fn submit_styled(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
        style: SurfaceBufferStyle,
        target: Option<NativePresentationTarget>,
        observe: bool,
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        unsafe {
            self.submit_inner(
                buffer,
                acquire_fence,
                target,
                observe,
                None,
                SurfaceComposition {
                    style,
                    ..SurfaceComposition::default()
                },
            )
        }
    }

    /// Apply a finite position and scale in the same transaction as the
    /// app buffer, color and rotation. A normal full submit restores the
    /// identity placement; no CPU resize or physical display change occurs.
    ///
    /// # Safety
    /// The same ownership and producer fence requirements as submit apply.
    /// The complete buffer must contain pixels in the stated color space.
    pub unsafe fn submit_placed(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
        style: SurfaceBufferStyle,
        placement: LayerPlacement,
        target: Option<NativePresentationTarget>,
        observe: bool,
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        unsafe {
            self.submit_inner(
                buffer,
                acquire_fence,
                target,
                observe,
                None,
                SurfaceComposition {
                    style,
                    placement,
                    ..SurfaceComposition::default()
                },
            )
        }
    }

    /// Whether both optional API-31 placement operations resolve.
    pub fn supports_placement(&self) -> bool {
        self.api.position.is_some() && self.api.scale.is_some()
    }

    /// Atomically submit an app buffer and its public composition metadata,
    /// including optional layer-wide alpha. Alpha scales the
    /// premultiplied contribution; it is not a CPU pixel operation.
    ///
    /// # Safety
    /// The acquire fence and owned buffer follow the same contract as submit.
    /// Pixels and color space must agree and their alpha must be premultiplied.
    pub unsafe fn submit_composition(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
        composition: SurfaceComposition,
        target: Option<NativePresentationTarget>,
        observe: bool,
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        unsafe { self.submit_inner(buffer, acquire_fence, target, observe, None, composition) }
    }

    /// Whether the optional native layer alpha setter is available.
    pub fn supports_opacity(&self) -> bool {
        self.api.alpha.is_some()
    }

    unsafe fn submit_inner(
        &mut self,
        buffer: HardwareBuffer,
        acquire_fence: Option<OwnedFd>,
        target: Option<NativePresentationTarget>,
        observe: bool,
        damage: Option<&[PixelRect]>,
        composition: SurfaceComposition,
    ) -> Result<SurfaceCommit, SurfaceSubmitError> {
        let full_damage = if damage.is_none() && self.requires_explicit_full_damage {
            let layout = buffer.layout();
            // Width and height originate as validated positive i32 values.
            PixelRect::new(0, 0, layout.width() as i32, layout.height() as i32)
        } else {
            None
        };
        let prepared = (|| {
            let control = self.control.ok_or(SurfaceLayerError::Closed)?;
            if self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.state.status() == SurfaceCommitStatus::Pending)
            {
                return Err(SurfaceLayerError::Pending);
            }
            if !buffer.gpu_importable()
                || self
                    .current
                    .as_ref()
                    .is_some_and(|current| current.as_raw() == buffer.as_raw())
                || self
                    .pending
                    .as_ref()
                    .and_then(|pending| pending.previous.as_ref())
                    .is_some_and(|(previous, _)| previous.as_raw() == buffer.as_raw())
            {
                return Err(SurfaceLayerError::InvalidBuffer);
            }
            let alpha = super::surface_layout::layer_opacity_update(
                self.current_composition.opacity,
                composition.opacity,
                damage.is_some(),
            )
            .map_err(|()| SurfaceLayerError::InvalidDamage)?
            .map(|opacity| {
                self.api
                    .alpha
                    .map(|set| (set, opacity.value()))
                    .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceTransaction_setBufferAlpha (Android 10, API 29)" })
            })
            .transpose()?;
            let placement_update = super::surface_layout::layer_placement_update(
                self.current_composition.placement,
                composition.placement,
                damage.is_some(),
            )
            .map_err(|()| SurfaceLayerError::InvalidDamage)?;
            let position = placement_update
                .position
                .map(|xy| {
                    self.api
                        .position
                        .map(|set| (set, xy))
                        .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceTransaction_setPosition and ASurfaceTransaction_setScale (Android 12, API 31)" })
                })
                .transpose()?;
            let scale = placement_update
                .scale
                .map(|xy| {
                    self.api
                        .scale
                        .map(|set| (set, xy))
                        .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceTransaction_setPosition and ASurfaceTransaction_setScale (Android 12, API 31)" })
                })
                .transpose()?;
            let transform = super::surface_layout::layer_rotation_update(
                self.current_composition.style.rotation,
                composition.style.rotation,
                damage.is_some(),
            )
            .map_err(|()| SurfaceLayerError::InvalidDamage)?
            .map(|rotation| {
                self.api
                    .transform
                    .map(|set| (set, rotation.native_bits()))
                    .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceTransaction_setBufferTransform (Android 12, API 31)" })
            })
            .transpose()?;
            let color = super::surface_layout::layer_color_update(
                self.current_composition.style.color_space,
                composition.style.color_space,
                damage.is_some(),
            )
            .map_err(|()| SurfaceLayerError::InvalidDamage)?
            .map(|space| {
                self.api
                    .color
                    .map(|set| (set, space as u32))
                    .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceTransaction_setBufferDataSpace (Android 10, API 29)" })
            })
            .transpose()?;
            let region = damage
                .map(|rectangles| {
                    let previous = self.current.as_ref().map(HardwareBuffer::layout);
                    let completed = self.pending.as_ref().is_some_and(|pending| {
                        pending.state.status() == SurfaceCommitStatus::Completed
                    });
                    let count = super::surface_layout::damage_count(
                        previous.filter(|_| completed),
                        buffer.layout(),
                        rectangles,
                    )
                    .ok_or(SurfaceLayerError::InvalidDamage)?;
                    let set = self
                        .api
                        .damage
                        .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceTransaction_setDamageRegion (Android 10, API 29)" })?;
                    Ok((set, rectangles.as_ptr(), count))
                })
                .transpose()?;
            // Mark every pixel for subsequent ordinary frames. A bounds-sized
            // region can itself persist, so rebuild it for each incoming frame.
            let region = if let Some(full) = full_damage.as_ref() {
                let set = self
                    .api
                    .damage
                    .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceTransaction_setDamageRegion (Android 10, API 29)" })?;
                Some((set, core::ptr::from_ref(full), 1))
            } else {
                region
            };
            let timeline = target
                .map(|target| {
                    self.api
                        .timeline
                        .map(|set| (set, target.timing().vsync_id))
                        .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceTransaction_setFrameTimeline (Android 13, API 33)" })
                })
                .transpose()?;
            let presentation = if observe {
                self.api
                    .presentation
                    .ok_or(SurfaceLayerError::DeviceUnsupported { requires: "ASurfaceTransactionStats_getLatchTime and ASurfaceTransactionStats_getPresentFenceFd (Android 10, API 29)" })?;
                Some(Arc::new(Mutex::new(None)))
            } else {
                None
            };
            let tx = Tx::new(self.api)?;
            let token = NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| SurfaceLayerError::TokenExhausted)?;
            let state = Arc::new(State::new());
            let release = self.current.as_ref().map(|_| {
                Arc::new(ReleaseSlot {
                    expected_layer: control.as_ptr().addr(),
                    fence: Mutex::new(None),
                })
            });
            callbacks()
                .lock()
                .map_err(|_| SurfaceLayerError::RegistryUnavailable)?
                .insert(
                    token,
                    Callback {
                        state: Arc::downgrade(&state),
                        release: release.as_ref().map(Arc::downgrade),
                        presentation: presentation.as_ref().map(Arc::downgrade),
                    },
                );
            Ok((
                control,
                tx,
                token,
                state,
                release,
                timeline,
                presentation,
                region,
                transform,
                color,
                position,
                scale,
                alpha,
            ))
        })();
        let (
            control,
            tx,
            token,
            state,
            release,
            timeline,
            presentation,
            region,
            transform,
            color,
            position,
            scale,
            alpha,
        ) = match prepared {
            Ok(value) => value,
            Err(error) => {
                return Err(SurfaceSubmitError {
                    error,
                    buffer,
                    acquire_fence,
                });
            }
        };
        let fence = acquire_fence.map(IntoRawFd::into_raw_fd).unwrap_or(-1);
        // Public setBuffer transfers fence ownership and apply takes its
        // own hardware-buffer reference; we retain only our app reference.
        unsafe {
            if let Some((set, id)) = timeline {
                set(tx.raw.as_ptr(), id);
            }
            (self.api.buffer)(
                tx.raw.as_ptr(),
                control.as_ptr(),
                buffer.as_raw().as_ptr(),
                fence,
            );
            if let Some((set, transform)) = transform {
                set(tx.raw.as_ptr(), control.as_ptr(), transform);
            }
            if let Some((set, value)) = alpha {
                set(tx.raw.as_ptr(), control.as_ptr(), value);
            }
            if let Some((set, [x, y])) = position {
                set(tx.raw.as_ptr(), control.as_ptr(), x, y);
            }
            if let Some((set, [x, y])) = scale {
                set(tx.raw.as_ptr(), control.as_ptr(), x, y);
            }
            if let Some((set, color)) = color {
                set(tx.raw.as_ptr(), control.as_ptr(), color);
            }
            if let Some((set, rectangles, count)) = region {
                // The NDK copies the region synchronously into the transaction.
                set(tx.raw.as_ptr(), control.as_ptr(), rectangles, count);
            }
            (self.api.visibility)(tx.raw.as_ptr(), control.as_ptr(), 1);
            (self.api.complete)(
                tx.raw.as_ptr(),
                core::ptr::without_provenance_mut(token),
                complete,
            );
            (self.api.apply)(tx.raw.as_ptr());
        }
        let previous = self.current.replace(buffer).zip(release);
        self.requires_explicit_full_damage |= damage.is_some();
        self.current_composition = composition;
        self.pending = Some(Pending {
            token,
            state: state.clone(),
            previous,
        });
        Ok(SurfaceCommit {
            state,
            presentation,
        })
    }
    /// Take the prior buffer only when Android handed this transaction an
    /// owned release fence for the same private child. The fence itself may
    /// still be pending. Call before submitting a later replacement.
    pub fn take_previous_release(&mut self) -> Option<RetiredSurfaceBuffer> {
        let pending = self.pending.as_mut()?;
        if pending.state.status() != SurfaceCommitStatus::Completed {
            return None;
        }
        let (_, slot) = pending.previous.as_ref()?;
        let release_fence = slot.fence.lock().ok()?.take()?;
        let (buffer, _) = pending.previous.take()?;
        Some(RetiredSurfaceBuffer {
            buffer,
            release_fence: SyncFence::from_native_owned(release_fence),
        })
    }

    fn cancel_pending(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending.state.transition(2);
            if let Ok(mut map) = callbacks().lock() {
                map.remove(&pending.token);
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
impl SurfaceControl<'static> {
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
impl Drop for SurfaceControl<'_> {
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
