//! Public NDK one-shot display frame timing for the application's rendering
//! thread. No rendering scheduler, perpetual loop, display capture or JNI.
use super::frame_ticket::{FrameError, FrameSlot};
use core::{
    cell::Cell,
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::NonNull,
};
use std::{rc::Rc, sync::OnceLock};
type FrameCallback = unsafe extern "C" fn(i64, *mut c_void);
type Post64 = unsafe extern "C" fn(*mut c_void, FrameCallback, *mut c_void);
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
thread_local! { static SLOT: Cell<FrameSlot> = const { Cell::new(FrameSlot::new()) }; }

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
        slot.deliver(id, nanos);
        cell.set(slot);
    });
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
            return Err(FrameError::Unavailable);
        }
        let id = SLOT
            .try_with(|cell| {
                let mut slot = cell.get();
                let id = slot.reserve()?;
                cell.set(slot);
                Ok(id)
            })
            .map_err(|_| FrameError::Unavailable)??;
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
