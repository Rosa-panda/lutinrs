//! Informational codec render time, never a fence or a screen present event.
use super::{check, Codec, MediaCodecError};
use crate::native::codec_render_state::CodecRenderSnapshot;
use crate::native::image_readiness::{self, ImageReadiness, ImageReadyPublisher};
use core::{
    ffi::c_void,
    ptr::{self, NonNull},
};
use std::{
    collections::HashMap,
    os::fd::OwnedFd,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex, OnceLock, Weak,
    },
};

type Callback = unsafe extern "C" fn(*mut Codec, *mut c_void, i64, i64);
type SetCallback = unsafe extern "C" fn(*mut Codec, Option<Callback>, *mut c_void) -> i32;

fn api() -> Result<SetCallback, MediaCodecError> {
    static API: OnceLock<Option<SetCallback>> = OnceLock::new();
    API.get_or_init(|| {
        crate::native::image_reader::lookup_optional(
            c"libmediandk.so",
            c"AMediaCodec_setOnFrameRenderedCallback",
        )
        .map(|symbol| {
            // SAFETY: exact public NDK declaration, pinned library reference.
            unsafe { core::mem::transmute::<*mut c_void, SetCallback>(symbol.as_ptr()) }
        })
    })
    .ok_or(MediaCodecError::DeviceUnsupported {
        requires: "AMediaCodec_setOnFrameRenderedCallback (libmediandk.so)",
    })
}

struct State {
    snapshot: Mutex<CodecRenderSnapshot>,
    wake: ImageReadyPublisher,
}

/// Read-only owner for optional codec render events. No callback invokes app
/// code. A readable FD is a hint to drain, never a count or grant of a buffer.
/// Take snapshots on the app's worker, not on the native callback thread.
pub struct CodecRenderReports {
    state: Arc<State>,
    readable: ImageReadiness,
}
impl CodecRenderReports {
    pub fn try_clone_poll_fd(&self) -> std::io::Result<OwnedFd> {
        self.readable.try_clone_poll_fd()
    }

    /// Drain one bounded group of wake bytes and return a coalesced snapshot.
    /// Closure preserves the final sample for inspection.
    pub fn take_snapshot(&mut self) -> std::io::Result<CodecRenderSnapshot> {
        let _ = self.readable.drain()?;
        let snapshot = self
            .state
            .snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        Ok(*snapshot)
    }
}

type Subscribers = Mutex<HashMap<usize, Weak<State>>>;
static NEXT_TOKEN: AtomicUsize = AtomicUsize::new(1);
fn subscribers() -> &'static Subscribers {
    static SUBSCRIBERS: OnceLock<Subscribers> = OnceLock::new();
    SUBSCRIBERS.get_or_init(Default::default)
}

unsafe extern "C" fn observe(_: *mut Codec, userdata: *mut c_void, media_us: i64, system_ns: i64) {
    // The pointer is an opaque integer key, never a borrowed Rust object.
    // Release the registry lock before touching state, never calling NDK
    // or app functions with either lock held.
    let state = subscribers()
        .lock()
        .ok()
        .and_then(|registry| registry.get(&userdata.addr())?.upgrade());
    let Some(state) = state else { return };
    let Ok(mut snapshot) = state.snapshot.try_lock() else {
        return;
    };
    if snapshot.record(media_us, system_ns) {
        state.wake.notify();
    }
}

/// Retire the token before native teardown; any stale callbacks are inert.
/// This contains no raw codec pointer and cannot access a closed codec.
pub(super) struct Subscription {
    token: usize,
    state: Arc<State>,
}
impl Subscription {
    pub(super) fn start(
        codec: NonNull<Codec>,
    ) -> Result<(Self, CodecRenderReports), MediaCodecError> {
        let set = api()?;
        let token = NEXT_TOKEN
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| MediaCodecError::RenderObservationUnavailable)?;
        let (wake, readable) = image_readiness::channel()
            .map_err(|_| MediaCodecError::RenderObservationUnavailable)?;
        let state = Arc::new(State {
            snapshot: Mutex::new(CodecRenderSnapshot::default()),
            wake,
        });
        subscribers()
            .lock()
            .map_err(|_| MediaCodecError::RenderObservationUnavailable)?
            .insert(token, Arc::downgrade(&state));
        let subscription = Self {
            token,
            state: state.clone(),
        };
        // SAFETY: live, exclusively controlled surface codec and a fixed
        // process callback. The integer token remains safe even on error.
        check("AMediaCodec_setOnFrameRenderedCallback", unsafe {
            set(
                codec.as_ptr(),
                Some(observe),
                ptr::without_provenance_mut(token),
            )
        })?;
        Ok((subscription, CodecRenderReports { state, readable }))
    }

    pub(super) fn clear(codec: NonNull<Codec>) -> Result<(), MediaCodecError> {
        let set = api()?;
        // SAFETY: owner calls from its control thread while codec is alive;
        // the Rust token has already been retired independently.
        check("AMediaCodec_setOnFrameRenderedCallback clear", unsafe {
            set(codec.as_ptr(), None, ptr::null_mut())
        })
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        if let Ok(mut registry) = subscribers().lock() {
            registry.remove(&self.token);
        }
        let mut snapshot = self
            .state
            .snapshot
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        snapshot.closed = true;
        self.state.wake.close();
    }
}
