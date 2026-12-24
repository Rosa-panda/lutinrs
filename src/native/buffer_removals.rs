//! Fixed-capacity source of native reader buffer-pool invalidations.
//! The callback never exports or keeps pixels, Java refs, or buffer pointers.
use super::{
    buffer_removal_state::{Pending, CAPACITY},
    hardware_buffer::allocation_id,
    image_reader::Reader,
    image_readiness::{self, ImageReadyPublisher},
    HardwareBufferId, ImageReadiness, ImageReadinessEvent, YuvReaderError,
};
use core::{
    ffi::c_void,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::{
    collections::HashMap,
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    sync::{Arc, Mutex, OnceLock, Weak},
};

type OnRemoved = unsafe extern "C" fn(*mut c_void, *mut Reader, *mut c_void);
#[repr(C)]
struct RemovedListener {
    context: *mut c_void,
    callback: Option<OnRemoved>,
}
#[link(name = "mediandk")]
unsafe extern "C" {
    fn AImageReader_setBufferRemovedListener(
        reader: *mut Reader,
        listener: *mut RemovedListener,
    ) -> i32;
}

/// Result of draining an app-owned native YUV reader's removal notification.
/// When invalidate_all is set, discard every cached import for that reader:
/// an individual event could not be decoded, coalescing overflowed, or the
/// listener closed. The stream is advisory, not a GPU-completion fence.
pub struct BufferRemovalBatch {
    ids: [Option<HardwareBufferId>; CAPACITY],
    pub invalidate_all: bool,
    pub closed: bool,
}
impl BufferRemovalBatch {
    pub fn ids(&self) -> impl Iterator<Item = HardwareBufferId> + '_ {
        self.ids.iter().flatten().copied()
    }
}
struct Publisher {
    pending: Mutex<Pending<HardwareBufferId>>,
    invalidate_all: AtomicBool,
    closed: AtomicBool,
    wake: ImageReadyPublisher,
}
impl Publisher {
    fn removed(&self, id: Option<HardwareBufferId>) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let recorded = match (id, self.pending.try_lock()) {
            (Some(id), Ok(mut pending)) => pending.record(id),
            _ => false,
        };
        if !recorded {
            self.invalidate_all.store(true, Ordering::Release);
        }
        self.wake.notify();
    }
}

/// Nonblocking source for cache invalidation events, pollable on a Looper.
/// Dropping the receiver does not change the reader's native registration.
/// Budget any actual graphics teardown on the app's graphics owner thread.
pub struct ImageBufferRemovals {
    state: Arc<Publisher>,
    wake: ImageReadiness,
}
impl ImageBufferRemovals {
    /// Duplicate the notification descriptor for an owning Looper registration.
    pub fn try_clone_poll_fd(&self) -> io::Result<OwnedFd> {
        self.wake.try_clone_poll_fd()
    }

    pub fn drain(&mut self) -> io::Result<BufferRemovalBatch> {
        let drained = self.wake.drain()?;
        let (ids, contended) = match self.state.pending.try_lock() {
            Ok(mut pending) => (core::mem::take(&mut *pending).ids, false),
            Err(_) => ([None; CAPACITY], true),
        };
        let closed =
            self.state.closed.load(Ordering::Acquire) || drained == ImageReadinessEvent::Closed;
        let dirty = self.state.invalidate_all.swap(false, Ordering::AcqRel);
        Ok(BufferRemovalBatch {
            ids,
            invalidate_all: closed || contended || dirty,
            closed,
        })
    }
}
impl AsFd for ImageBufferRemovals {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.wake.as_fd()
    }
}

static NEXT: AtomicUsize = AtomicUsize::new(1);
static BINDINGS: OnceLock<Mutex<HashMap<usize, Weak<Publisher>>>> = OnceLock::new();
fn bindings() -> &'static Mutex<HashMap<usize, Weak<Publisher>>> {
    BINDINGS.get_or_init(|| Mutex::new(HashMap::new()))
}

unsafe extern "C" fn removed(context: *mut c_void, _: *mut Reader, buffer: *mut c_void) {
    let state = bindings()
        .lock()
        .ok()
        .and_then(|all| all.get(&context.addr()).and_then(Weak::upgrade));
    if let Some(state) = state {
        let id = NonNull::new(buffer).and_then(|raw| {
            // SAFETY: Android retains its own allocation until this callback
            // returns. Read only ID now, never retain/use the pointer later.
            unsafe { allocation_id(raw) }.ok().flatten()
        });
        state.removed(id);
    }
}

pub(super) struct RemovalBinding {
    token: usize,
    state: Arc<Publisher>,
}
impl RemovalBinding {
    pub(super) fn attach(
        reader: NonNull<Reader>,
    ) -> Result<(Self, ImageBufferRemovals), YuvReaderError> {
        let mut token = NEXT.load(Ordering::Relaxed);
        loop {
            let next = token
                .checked_add(1)
                .ok_or(YuvReaderError::NotificationUnavailable)?;
            match NEXT.compare_exchange_weak(token, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(actual) => token = actual,
            }
        }
        let (send, receive) = image_readiness::channel()
            .map_err(|e| YuvReaderError::NotificationIo(e.raw_os_error()))?;
        let state = Arc::new(Publisher {
            pending: Mutex::new(Pending::default()),
            invalidate_all: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            wake: send,
        });
        let binding = Self {
            token,
            state: state.clone(),
        };
        bindings()
            .lock()
            .map_err(|_| YuvReaderError::NotificationUnavailable)?
            .insert(token, Arc::downgrade(&state));
        let mut listener = RemovedListener {
            context: ptr::without_provenance_mut(token),
            callback: Some(removed),
        };
        // SAFETY: NDK copies this listener, and the live reader belongs to the app.
        let code = unsafe { AImageReader_setBufferRemovedListener(reader.as_ptr(), &mut listener) };
        if code != 0 {
            return Err(YuvReaderError::Platform {
                function: "AImageReader_setBufferRemovedListener",
                status: code,
            });
        }
        Ok((
            binding,
            ImageBufferRemovals {
                state,
                wake: receive,
            },
        ))
    }

    pub(super) fn stop(self, reader: NonNull<Reader>) -> Result<(), YuvReaderError> {
        drop(self);
        // SAFETY: reader stays live until after unregister. A queued old
        // token is already retired on the Rust side even if unregister fails.
        let code =
            unsafe { AImageReader_setBufferRemovedListener(reader.as_ptr(), ptr::null_mut()) };
        if code == 0 {
            Ok(())
        } else {
            Err(YuvReaderError::Platform {
                function: "AImageReader_setBufferRemovedListener",
                status: code,
            })
        }
    }
}
impl Drop for RemovalBinding {
    fn drop(&mut self) {
        self.state.closed.store(true, Ordering::Release);
        if let Ok(mut all) = bindings().lock() {
            all.remove(&self.token);
        }
        self.state.wake.close();
    }
}
