//! Disposable own-window fixture. Frame callbacks drive asynchronous
//! submissions without waiting for the compositor on the Activity thread.
use crate::log;
use core::{
    cell::RefCell,
    ffi::{c_char, c_void},
    ptr::{self, NonNull},
};
use lutin_android_bridge::native::{
    AppSurfaceLayer, BufferRotation, HardwareBuffer, HardwareBufferUsage, LayerColorSpace,
    LayerOpacity, LayerPlacement, NativeFrameBudgetResult, NativeFrameBudgetTicket,
    NativePresentationTarget, NativeSyncFence, NativeWindow, PixelFormat, PixelRect,
    RetiredSurfaceBuffer, SurfaceBufferStyle, SurfaceCommit, SurfaceCommitStatus,
    SurfaceComposition, SurfaceLayerError, SurfaceLayerVisibility, SurfaceReclaim, SurfaceReleaseStatus, SyncFenceStatus,
    TimerClock,
};
use std::{
    collections::HashMap,
    ffi::CString,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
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
const FIRST_COLOR: [u8; 4] = [0x20, 0x40, 0x60, 0xff];
struct Probe {
    instance: usize,
    layer: AppSurfaceLayer<'static>,
    phase: Phase,
    frames: u16,
    first_allocation: usize,
    attach_timeline: bool,
    report_checked: bool,
    pending_present: Option<NativeSyncFence>,
}
enum Phase {
    First(SurfaceCommit),
    WaitingForNoBudget(NativeFrameBudgetTicket),
    WaitingForBudget(NativeFrameBudgetTicket, u64),
    Replacement(SurfaceCommit),
    Release(RetiredSurfaceBuffer),
    Reused(SurfaceCommit),
    FreshFull(SurfaceCommit),
    Rotated(SurfaceCommit),
    ColorOnly(SurfaceCommit),
    IdentityRestored(SurfaceCommit),
    Placed(SurfaceCommit),
    PlacementRestored(SurfaceCommit),
    Faded(SurfaceCommit),
    OpacityRestored(SurfaceCommit),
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
        if matches!(self.phase, Phase::Release(_)) {
            return self.advance_release();
        }
        if let Phase::WaitingForNoBudget(ticket) = &mut self.phase {
            return match ticket.try_take() {
                Ok(NativeFrameBudgetResult::Waiting) => true,
                Ok(NativeFrameBudgetResult::NoFeasibleTimeline) => {
                    let threshold = TimerClock::Monotonic
                        .now()
                        .ok()
                        .and_then(|now| u64::try_from(now.as_nanos()).ok());
                    if let Some((next, threshold)) = threshold.and_then(|value| {
                        NativeFrameBudgetTicket::request(value)
                            .ok()
                            .map(|ticket| (ticket, value))
                    }) {
                        marker(
                            "verified impossible native frame budget returned no target",
                            self.instance,
                        );
                        self.phase = Phase::WaitingForBudget(next, threshold);
                        self.frames = 0;
                        true
                    } else {
                        log(c"LutinRS own SurfaceControl could not queue a second budget");
                        self.phase = Phase::Finished;
                        false
                    }
                }
                _ => {
                    log(c"LutinRS impossible frame budget did not explicitly produce no target");
                    self.phase = Phase::Finished;
                    false
                }
            };
        }
        if let Phase::WaitingForBudget(ticket, threshold) = &mut self.phase {
            return match ticket.try_take() {
                Ok(NativeFrameBudgetResult::Waiting) => true,
                Ok(NativeFrameBudgetResult::Target(target))
                    if target.timing().deadline_ns >= *threshold =>
                {
                    marker(
                        "verified native frame target satisfies budget",
                        self.instance,
                    );
                    self.submit_replacement(Some(target))
                }
                _ => {
                    log(c"LutinRS own SurfaceControl budget target unavailable");
                    self.phase = Phase::Finished;
                    false
                }
            };
        }
        let (status, submission) = match &self.phase {
            Phase::First(ticket) => (ticket.status(), 1),
            Phase::Replacement(ticket) => (ticket.status(), 2),
            Phase::Reused(ticket) => (ticket.status(), 3),
            Phase::FreshFull(ticket) => (ticket.status(), 4),
            Phase::Rotated(ticket) => (ticket.status(), 5),
            Phase::ColorOnly(ticket) => (ticket.status(), 6),
            Phase::IdentityRestored(ticket) => (ticket.status(), 7),
            Phase::Placed(ticket) => (ticket.status(), 8),
            Phase::PlacementRestored(ticket) => (ticket.status(), 9),
            Phase::Faded(ticket) => (ticket.status(), 10),
            Phase::OpacityRestored(ticket) => (ticket.status(), 11),
            Phase::WaitingForNoBudget(_)
            | Phase::WaitingForBudget(_, _)
            | Phase::Release(_)
            | Phase::Finished => return false,
        };
        match status {
            SurfaceCommitStatus::Pending => true,
            SurfaceCommitStatus::Cancelled => false,
            SurfaceCommitStatus::Completed if matches!(submission, 3 | 4) => {
                if submission == 3 {
                    marker("verified own SurfaceControl buffer reused", self.instance);
                }
                marker(
                    "verified own SurfaceControl full after partial completed",
                    self.instance,
                );
                if !self.layer.supports_rotation() {
                    self.phase = Phase::Finished;
                    return false;
                }
                self.submit_rotated_fixture()
            }
            SurfaceCommitStatus::Completed if submission == 5 => {
                marker(
                    "verified own SurfaceControl rotated buffer completed",
                    self.instance,
                );
                self.submit_after_style_rejection(Some(SurfaceBufferStyle {
                    rotation: BufferRotation::Identity,
                    color_space: LayerColorSpace::DisplayP3,
                }))
            }
            SurfaceCommitStatus::Completed if submission == 6 => {
                marker(
                    "verified own SurfaceControl color-space buffer completed",
                    self.instance,
                );
                self.submit_after_style_rejection(None)
            }
            SurfaceCommitStatus::Completed if submission == 7 => {
                marker(
                    "verified own SurfaceControl default buffer style restored",
                    self.instance,
                );
                if !self.layer.supports_placement() {
                    self.phase = Phase::Finished;
                    return false;
                }
                self.placement_fixture(false)
            }
            SurfaceCommitStatus::Completed if submission == 8 => {
                marker(
                    "verified own SurfaceControl placed buffer completed",
                    self.instance,
                );
                self.placement_fixture(true)
            }
            SurfaceCommitStatus::Completed if submission == 9 => {
                marker(
                    "verified own SurfaceControl default placement restored",
                    self.instance,
                );
                if !self.layer.supports_opacity() {
                    self.phase = Phase::Finished;
                    return false;
                }
                self.opacity_fixture(false)
            }
            SurfaceCommitStatus::Completed if submission == 10 => {
                marker(
                    "verified own SurfaceControl opacity transaction completed",
                    self.instance,
                );
                self.opacity_fixture(true)
            }
            SurfaceCommitStatus::Completed if submission == 11 => {
                marker(
                    "verified own SurfaceControl opaque default restored",
                    self.instance,
                );
                self.phase = Phase::Finished;
                false
            }
            SurfaceCommitStatus::Completed if submission == 1 => {
                marker("verified own SurfaceControl completion", self.instance);
                if self.layer.take_previous_release().is_some() {
                    log(c"LutinRS own SurfaceControl returned a previous buffer for its first frame");
                    self.phase = Phase::Finished;
                    return false;
                }
                if self.layer.request_visibility(SurfaceLayerVisibility::Hidden).is_err()
                    || self.layer.request_visibility(SurfaceLayerVisibility::Shown).is_err()
                {
                    log(c"LutinRS own SurfaceControl property-only visibility submission failed");
                    self.phase = Phase::Finished;
                    return false;
                }
                marker("verified own SurfaceControl visibility submitted without replacing its buffer", self.instance);
                if self.attach_timeline {
                    match NativeFrameBudgetTicket::request(u64::MAX) {
                        Ok(ticket) => {
                            self.phase = Phase::WaitingForNoBudget(ticket);
                            self.frames = 0;
                            true
                        }
                        Err(_) => {
                            log(c"LutinRS own SurfaceControl could not request a budget timeline");
                            self.phase = Phase::Finished;
                            false
                        }
                    }
                } else {
                    self.submit_replacement(None)
                }
            }
            SurfaceCommitStatus::Completed => {
                if !self.report_checked {
                    let Phase::Replacement(ticket) = &self.phase else {
                        return false;
                    };
                    let Some(report) = ticket.take_presentation_report() else {
                        log(c"LutinRS own SurfaceControl completion report missing");
                        self.phase = Phase::Finished;
                        return false;
                    };
                    if report.latch_time_ns.is_none() || ticket.take_presentation_report().is_some()
                    {
                        log(c"LutinRS own SurfaceControl latch report invalid or repeated");
                        self.phase = Phase::Finished;
                        return false;
                    }
                    marker("verified own SurfaceControl latch report", self.instance);
                    if report.present_fence.is_none() {
                        marker(
                            "own SurfaceControl present fence not available",
                            self.instance,
                        );
                    }
                    self.pending_present = report.present_fence;
                    self.report_checked = true;
                }
                if let Some(fence) = &self.pending_present {
                    match fence.status() {
                        Ok(SyncFenceStatus::Pending) => return true,
                        Ok(SyncFenceStatus::Signaled) => {
                            self.pending_present = None;
                            marker(
                                "verified own SurfaceControl present fence signaled",
                                self.instance,
                            );
                        }
                        _ => {
                            log(c"LutinRS own SurfaceControl present fence did not signal successfully");
                            self.phase = Phase::Finished;
                            return false;
                        }
                    }
                }
                let previous = self.layer.take_previous_release();
                if self.layer.take_previous_release().is_some() {
                    log(c"LutinRS own SurfaceControl returned a release twice");
                    self.phase = Phase::Finished;
                    return false;
                }
                marker("verified own SurfaceControl replacement", self.instance);
                marker(
                    "verified own SurfaceControl partial damage completed",
                    self.instance,
                );
                if self.attach_timeline {
                    marker(
                        "verified own SurfaceControl timeline-tagged completion",
                        self.instance,
                    );
                }

                if let Some(previous) = previous {
                    marker(
                        "received own previous SurfaceControl release fence",
                        self.instance,
                    );
                    self.phase = Phase::Release(previous);
                    self.frames = 0;
                    true
                } else {
                    // No FD means no proof. Use a fresh, differently sized
                    // buffer to exercise restoration without rewriting either.
                    marker(
                        "received no reusable previous SurfaceControl buffer",
                        self.instance,
                    );
                    let next = HardwareBuffer::allocate(
                        9,
                        8,
                        PixelFormat::Rgba8888,
                        HardwareBufferUsage::GpuSampled,
                    )
                    .map_err(|_| ())
                    .and_then(|buffer| submit_full(&mut self.layer, buffer));
                    match next {
                        Ok(ticket) => {
                            self.phase = Phase::FreshFull(ticket);
                            self.frames = 0;
                            true
                        }
                        Err(()) => {
                            log(c"LutinRS own SurfaceControl full submission failed");
                            self.phase = Phase::Finished;
                            false
                        }
                    }
                }
            }
        }
    }

    fn submit_rotated_fixture(&mut self) -> bool {
        match fresh_buffer().and_then(|mut buffer| {
            let mut pixels = [0u8; 8 * 8 * 4];
            pixels.as_chunks_mut::<4>().0.fill([0x20, 0x30, 0x60, 0xff]);
            pixels[0..4].copy_from_slice(&[0xfb, 0x50, 0x10, 0xff]);
            write_pixels(&mut buffer, &pixels)?;
            unsafe {
                self.layer
                    .submit_rotated(buffer, None, BufferRotation::Clockwise90, None, false)
            }
            .map_err(|_| ())
        }) {
            Ok(ticket) => {
                self.phase = Phase::Rotated(ticket);
                self.frames = 0;
                true
            }
            Err(()) => {
                log(c"LutinRS own rotated SurfaceControl submission failed");
                self.phase = Phase::Finished;
                false
            }
        }
    }

    fn submit_after_style_rejection(&mut self, style: Option<SurfaceBufferStyle>) -> bool {
        let cleared = fresh_buffer().and_then(|mut buffer| {
            let mut pixels = [0u8; 8 * 8 * 4];
            pixels.as_chunks_mut::<4>().0.fill([0x80, 0x30, 0x50, 0xff]);
            write_pixels(&mut buffer, &pixels)?;
            let damage = PixelRect::new(0, 0, 1, 1).ok_or(())?;
            let buffer = match unsafe {
                self.layer
                    .submit_damaged(buffer, None, None, false, &[damage])
            } {
                Err(rejected) if rejected.error == SurfaceLayerError::InvalidDamage => {
                    rejected.buffer
                }
                _ => return Err(()),
            };
            marker(
                if style.is_some() {
                    "verified own SurfaceControl partial damage after rotation rejected"
                } else {
                    "verified own SurfaceControl partial damage after color change rejected"
                },
                self.instance,
            );
            unsafe {
                if let Some(style) = style {
                    self.layer.submit_styled(buffer, None, style, None, false)
                } else {
                    self.layer.submit(buffer, None)
                }
            }
            .map_err(|_| ())
        });
        match cleared {
            Ok(ticket) => {
                self.phase = if style.is_some() {
                    Phase::ColorOnly(ticket)
                } else {
                    Phase::IdentityRestored(ticket)
                };
                self.frames = 0;
                true
            }
            Err(()) => {
                log(c"LutinRS own SurfaceControl identity restoration failed");
                self.phase = Phase::Finished;
                false
            }
        }
    }

    fn placement_fixture(&mut self, restoring: bool) -> bool {
        let result = fresh_buffer().and_then(|mut buffer| {
            let mut pixels = [0u8; 8 * 8 * 4];
            pixels.as_chunks_mut::<4>().0.fill([0x60, 0x20, 0x70, 0xff]);
            write_pixels(&mut buffer, &pixels)?;
            if restoring {
                let changed = PixelRect::new(0, 0, 1, 1).ok_or(())?;
                let buffer = match unsafe {
                    self.layer
                        .submit_damaged(buffer, None, None, false, &[changed])
                } {
                    Err(rejected) if rejected.error == SurfaceLayerError::InvalidDamage => {
                        rejected.buffer
                    }
                    _ => return Err(()),
                };
                marker(
                    "verified own SurfaceControl partial damage after placement rejected",
                    self.instance,
                );
                unsafe { self.layer.submit(buffer, None) }.map_err(|_| ())
            } else {
                let placement = LayerPlacement::new(3, -2, 1.25, 0.75).ok_or(())?;
                unsafe {
                    self.layer.submit_placed(
                        buffer,
                        None,
                        SurfaceBufferStyle::default(),
                        placement,
                        None,
                        false,
                    )
                }
                .map_err(|_| ())
            }
        });
        match result {
            Ok(ticket) => {
                self.phase = if restoring {
                    Phase::PlacementRestored(ticket)
                } else {
                    Phase::Placed(ticket)
                };
                self.frames = 0;
                true
            }
            Err(()) => {
                log(c"LutinRS own SurfaceControl placement submission failed");
                self.phase = Phase::Finished;
                false
            }
        }
    }

    fn opacity_fixture(&mut self, restoring: bool) -> bool {
        let result = fresh_buffer().and_then(|mut buffer| {
            let mut pixels = [0u8; 8 * 8 * 4];
            pixels.as_chunks_mut::<4>().0.fill([0x40, 0x80, 0x70, 0xff]);
            write_pixels(&mut buffer, &pixels)?;
            if restoring {
                let changed = PixelRect::new(1, 1, 2, 2).ok_or(())?;
                let buffer = match unsafe {
                    self.layer
                        .submit_damaged(buffer, None, None, false, &[changed])
                } {
                    Err(rejected) if rejected.error == SurfaceLayerError::InvalidDamage => {
                        rejected.buffer
                    }
                    _ => return Err(()),
                };
                marker(
                    "verified own SurfaceControl partial damage after opacity rejected",
                    self.instance,
                );
                unsafe { self.layer.submit(buffer, None) }.map_err(|_| ())
            } else {
                let composition = SurfaceComposition {
                    opacity: LayerOpacity::new(0.5).ok_or(())?,
                    ..SurfaceComposition::default()
                };
                unsafe {
                    self.layer
                        .submit_composition(buffer, None, composition, None, false)
                }
                .map_err(|_| ())
            }
        });
        match result {
            Ok(ticket) => {
                self.phase = if restoring {
                    Phase::OpacityRestored(ticket)
                } else {
                    Phase::Faded(ticket)
                };
                self.frames = 0;
                true
            }
            Err(()) => {
                log(c"LutinRS own SurfaceControl opacity submission failed");
                self.phase = Phase::Finished;
                false
            }
        }
    }

    fn submit_replacement(&mut self, timeline: Option<NativePresentationTarget>) -> bool {
        match fresh_buffer().and_then(|mut buffer| {
            let damage = PixelRect::new(2, 3, 4, 5).ok_or(())?;
            let mut pixels = [0u8; 8 * 8 * 4];
            let packed = pixels.as_chunks_mut::<4>().0;
            packed.fill(FIRST_COLOR);
            for y in damage.y() {
                let x = damage.x();
                packed[(y * 8 + x.start)..(y * 8 + x.end)].fill([0x30, 0x70, 0x20, 0xff]);
            }
            // Fresh app allocation, fully initialized. Pixels outside the
            // advertised rectangle match the previous submitted buffer.
            write_pixels(&mut buffer, &pixels)?;
            unsafe {
                self.layer
                    .submit_damaged(buffer, None, timeline, true, &[damage])
            }
            .map_err(|_| ())
        }) {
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

    fn advance_release(&mut self) -> bool {
        let Phase::Release(retired) = std::mem::replace(&mut self.phase, Phase::Finished) else {
            return false;
        };
        // SAFETY: this test never shares the first allocation elsewhere.
        // try_reclaim itself verifies the compositor's successful release.
        let buffer = match unsafe { retired.try_reclaim() } {
            SurfaceReclaim::Released(buffer) => buffer,
            SurfaceReclaim::Unreleased {
                retired,
                status: Ok(SurfaceReleaseStatus::Pending),
            } => {
                self.phase = Phase::Release(retired);
                return true;
            }
            SurfaceReclaim::Unreleased { .. } => {
                log(c"LutinRS own SurfaceControl release did not signal successfully");
                return false;
            }
        };
        if buffer.as_raw().as_ptr().addr() != self.first_allocation {
            log(c"LutinRS own SurfaceControl returned the wrong retired allocation");
            return false;
        }
        marker(
            "verified own previous SurfaceControl fence signaled",
            self.instance,
        );
        match submit_full(&mut self.layer, buffer) {
            Ok(ticket) => {
                self.phase = Phase::Reused(ticket);
                self.frames = 0;
                true
            }
            Err(()) => {
                log(c"LutinRS own SurfaceControl reused-buffer submission failed");
                false
            }
        }
    }
}

fn fresh_buffer() -> Result<HardwareBuffer, ()> {
    HardwareBuffer::allocate(8, 8, PixelFormat::Rgba8888, HardwareBufferUsage::GpuSampled)
        .map_err(|_| ())
}
fn submit_full(
    child: &mut AppSurfaceLayer<'_>,
    mut buffer: HardwareBuffer,
) -> Result<SurfaceCommit, ()> {
    let mut pixels = vec![0; buffer.layout().packed_bytes()];
    pixels.as_chunks_mut::<4>().0.fill([0x60, 0x20, 0x50, 0xff]);
    write_pixels(&mut buffer, &pixels)?;
    unsafe { child.submit(buffer, None) }.map_err(|_| ())
}

fn write_pixels(buffer: &mut HardwareBuffer, pixels: &[u8]) -> Result<(), ()> {
    // App-only allocation: fresh or returned after proven release.
    let mut writer = unsafe { buffer.lock_write() }.map_err(|_| ())?;
    writer.write_packed(pixels).map_err(|_| ())?;
    writer.unlock_sync().map_err(|_| ())
}

pub(crate) fn start(
    window: NativeWindow,
    instance: usize,
    attach_timeline: bool,
) -> Result<Fixture, ()> {
    let token = NEXT
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| ())?;
    let mut layer = AppSurfaceLayer::from_owned_window(window).map_err(|_| ())?;
    if layer.request_visibility(SurfaceLayerVisibility::Shown)
        != Err(SurfaceLayerError::NoCurrentBuffer)
    {
        return Err(());
    }
    let buffer = fresh_buffer()?;
    let first_allocation = buffer.as_raw().as_ptr().addr();
    let damage = PixelRect::new(0, 0, 1, 1).ok_or(())?;
    // Initialize even for the negative submission: if the rejection regresses,
    // the test must not hand Android an uninitialized image.
    let mut buffer = buffer;
    let mut first_pixels = [0u8; 8 * 8 * 4];
    first_pixels.as_chunks_mut::<4>().0.fill(FIRST_COLOR);
    write_pixels(&mut buffer, &first_pixels)?;
    let buffer = match unsafe { layer.submit_damaged(buffer, None, None, false, &[damage]) } {
        Err(rejected)
            if rejected.error == SurfaceLayerError::InvalidDamage
                && rejected.buffer.as_raw().as_ptr().addr() == first_allocation =>
        {
            rejected.buffer
        }
        _ => return Err(()),
    };
    marker(
        "verified own SurfaceControl first partial damage rejected",
        instance,
    );
    let first = unsafe { layer.submit(buffer, None) }.map_err(|_| ())?;
    ACTIVE.with(|active| {
        active.borrow_mut().insert(
            token,
            Probe {
                instance,
                layer,
                phase: Phase::First(first),
                frames: 0,
                first_allocation,
                attach_timeline,
                report_checked: false,
                pending_present: None,
            },
        )
    });
    let fixture = Fixture(token);
    post(token)?;
    Ok(fixture)
}
