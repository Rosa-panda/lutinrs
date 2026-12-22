//! Disposable own-window fixture. Frame callbacks drive two asynchronous
//! submissions without waiting for the compositor on the Activity thread.
use crate::log;
use core::{
    cell::RefCell,
    ffi::{c_char, c_void},
    ptr::{self, NonNull},
};
use lutin_android_bridge::native::{
    AppSurfaceLayer, HardwareBuffer, HardwareBufferUsage, NativeWindow, PixelFormat, SurfaceCommit,
    SurfaceCommitStatus, SurfaceReleaseStatus,
};
use std::{
    collections::HashMap,
    ffi::CString,
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
};

type Post = unsafe extern "C" fn(*mut c_void, unsafe extern "C" fn(i64, *mut c_void), *mut c_void);
#[link(name = "android")]
unsafe extern "C" {
    fn AChoreographer_getInstance() -> *mut c_void;
}
#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
}
static POST: OnceLock<Option<Post>> = OnceLock::new();
static NEXT: AtomicUsize = AtomicUsize::new(1);
thread_local! {
    static ACTIVE: RefCell<HashMap<usize, Probe>> = RefCell::new(HashMap::new());
}
struct Probe {
    instance: usize,
    layer: AppSurfaceLayer<'static>,
    phase: Phase,
    frames: u16,
}
enum Phase {
    First(SurfaceCommit),
    Replacement(SurfaceCommit),
    Finished,
}
pub(crate) struct Fixture(usize);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = ACTIVE.try_with(|active| active.borrow_mut().remove(&self.0));
    }
}

fn post(token: usize) -> Result<(), ()> {
    let post = POST
        .get_or_init(|| {
            let flags = if cfg!(target_pointer_width = "64") {
                2
            } else {
                0
            };
            let library = NonNull::new(unsafe { dlopen(c"libandroid.so".as_ptr(), flags) })?;
            let symbol = unsafe {
                dlsym(
                    library.as_ptr(),
                    c"AChoreographer_postFrameCallback64".as_ptr(),
                )
            };
            if symbol.is_null() {
                unsafe {
                    dlclose(library.as_ptr());
                }
                None
            } else {
                Some(unsafe { core::mem::transmute::<*mut c_void, Post>(symbol) })
            }
        })
        .ok_or(())?;
    let instance = NonNull::new(unsafe { AChoreographer_getInstance() }).ok_or(())?;
    // Main-thread Choreographer; opaque per-window integer, never dereferenced.
    unsafe {
        post(instance.as_ptr(), frame, ptr::without_provenance_mut(token));
    }
    Ok(())
}

fn marker(message: &str, instance: usize) {
    if let Ok(line) = CString::new(format!("LutinRS {message} instance={instance}")) {
        log(&line);
    }
}

unsafe extern "C" fn frame(_time: i64, data: *mut c_void) {
    let token = data.addr();
    let again = ACTIVE
        .try_with(|active| {
            let mut active = active.try_borrow_mut().ok()?;
            let probe = active.get_mut(&token)?;
            Some(probe.advance())
        })
        .ok()
        .flatten()
        .unwrap_or(false);
    if again && post(token).is_err() {
        log(c"LutinRS own SurfaceControl fixture could not queue next frame");
    }
}
impl Probe {
    fn advance(&mut self) -> bool {
        if self.frames >= 120 {
            log(c"LutinRS own SurfaceControl fixture completion timed out");
            self.phase = Phase::Finished;
            return false;
        }
        self.frames += 1;
        let (status, first) = match &self.phase {
            Phase::First(ticket) => (ticket.status(), true),
            Phase::Replacement(ticket) => (ticket.status(), false),
            Phase::Finished => return false,
        };
        match status {
            SurfaceCommitStatus::Pending => true,
            SurfaceCommitStatus::Cancelled => false,
            SurfaceCommitStatus::Completed if first => {
                marker("verified own SurfaceControl completion", self.instance);
                if self.layer.take_previous_release().is_some() {
                    log(c"LutinRS own SurfaceControl returned a previous buffer for its first frame");
                    self.phase = Phase::Finished;
                    return false;
                }
                match submit(&mut self.layer, [0x30, 0x70, 0x20, 0xff]) {
                    Ok(ticket) => {
                        self.phase = Phase::Replacement(ticket);
                        self.frames = 0;
                        true
                    }
                    Err(()) => {
                        log(c"LutinRS own SurfaceControl replacement submission failed");
                        self.phase = Phase::Finished;
                        false
                    }
                }
            }
            SurfaceCommitStatus::Completed => {
                let previous = self.layer.take_previous_release();
                if self.layer.take_previous_release().is_some() {
                    log(c"LutinRS own SurfaceControl returned a release twice");
                    self.phase = Phase::Finished;
                    return false;
                }
                // Keep the ownership pair intact; this fixture does not
                // claim the optional release fence has signaled or rewrite it.
                if let Some(previous) = previous {
                    marker(
                        "received own previous SurfaceControl release fence",
                        self.instance,
                    );
                    let evidence = match previous.release_status() {
                        Ok(SurfaceReleaseStatus::Signaled) => {
                            "verified own previous SurfaceControl fence signaled"
                        }
                        Ok(SurfaceReleaseStatus::Pending) => {
                            "observed own previous SurfaceControl fence pending"
                        }
                        Ok(SurfaceReleaseStatus::FenceError(_)) => {
                            "observed own previous SurfaceControl fence error"
                        }
                        Ok(SurfaceReleaseStatus::Unrecognized(_)) | Err(_) => {
                            log(c"LutinRS own SurfaceControl release descriptor could not be queried");
                            self.phase = Phase::Finished;
                            return false;
                        }
                    };
                    marker(evidence, self.instance);
                } else {
                    marker(
                        "received no reusable previous SurfaceControl buffer",
                        self.instance,
                    );
                }
                marker("verified own SurfaceControl replacement", self.instance);
                self.phase = Phase::Finished;
                false
            }
        }
    }
}

fn submit(child: &mut AppSurfaceLayer<'_>, rgba: [u8; 4]) -> Result<SurfaceCommit, ()> {
    let mut buffer =
        HardwareBuffer::allocate(8, 8, PixelFormat::Rgba8888, HardwareBufferUsage::GpuSampled)
            .map_err(|_| ())?;
    // Fresh app-owned buffer, no other producer or consumer.
    let mut writer = unsafe { buffer.lock_write() }.map_err(|_| ())?;
    let mut pixels = [0u8; 8 * 8 * 4];
    pixels.as_chunks_mut::<4>().0.fill(rgba);
    writer.write_packed(&pixels).map_err(|_| ())?;
    writer.unlock_sync().map_err(|_| ())?;
    unsafe { child.submit(buffer, None) }.map_err(|_| ())
}

pub(crate) fn start(window: NativeWindow, instance: usize) -> Result<Fixture, ()> {
    let token = NEXT
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| ())?;
    let mut layer = AppSurfaceLayer::from_owned_window(window).map_err(|_| ())?;
    let first = submit(&mut layer, [0x20, 0x40, 0x60, 0xff])?;
    ACTIVE.with(|active| {
        active.borrow_mut().insert(
            token,
            Probe {
                instance,
                layer,
                phase: Phase::First(first),
                frames: 0,
            },
        )
    });
    let fixture = Fixture(token);
    post(token)?;
    Ok(fixture)
}
