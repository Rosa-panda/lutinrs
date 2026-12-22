//! Disposable emulator fixture for the application's own input queue.
//! Logs only validation markers, no coordinates, keys or device identifiers.
use crate::log;
use core::{
    cell::RefCell,
    ffi::c_void,
    ptr::{self, NonNull},
};
use lutin_android_bridge::native::{
    AppInputQueue, InputError, MotionAction, MotionAxis, MotionSampleTime, NextInput,
};
use std::{
    collections::HashMap,
    ffi::CString,
    sync::atomic::{AtomicUsize, Ordering},
};

type Callback = unsafe extern "C" fn(i32, i32, *mut c_void) -> i32;
#[link(name = "android")]
unsafe extern "C" {
    fn ALooper_forThread() -> *mut c_void;
    fn AInputQueue_attachLooper(
        queue: *mut c_void,
        looper: *mut c_void,
        id: i32,
        callback: Option<Callback>,
        data: *mut c_void,
    );
    fn AInputQueue_detachLooper(queue: *mut c_void);
}
static NEXT: AtomicUsize = AtomicUsize::new(1);
thread_local! {
    static ACTIVE: RefCell<HashMap<usize, State>> = RefCell::new(HashMap::new());
}
#[derive(Clone, Copy)]
struct State {
    queue: NonNull<c_void>,
    instance: usize,
}
pub(crate) struct Fixture {
    token: usize,
    queue: NonNull<c_void>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = ACTIVE.try_with(|actors| actors.borrow_mut().remove(&self.token));
        // SAFETY: owner drops before returning from the matching NativeActivity
        // queue-destroy event. The registered callback sees no stale token.
        unsafe {
            AInputQueue_detachLooper(self.queue.as_ptr());
        }
    }
}

/// # Safety
/// The caller owns this Activity queue on the main thread, and must drop
/// the fixture before the matching queue lifecycle ends.
pub(crate) unsafe fn attach(queue: NonNull<c_void>, instance: usize) -> Result<Fixture, ()> {
    let looper = NonNull::new(unsafe { ALooper_forThread() }).ok_or(())?;
    let token = NEXT
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| ())?;
    ACTIVE.with(|actors| actors.borrow_mut().insert(token, State { queue, instance }));
    unsafe {
        AInputQueue_attachLooper(
            queue.as_ptr(),
            looper.as_ptr(),
            0,
            Some(ready),
            ptr::without_provenance_mut(token),
        );
    }
    Ok(Fixture { token, queue })
}

unsafe extern "C" fn ready(_fd: i32, _events: i32, data: *mut c_void) -> i32 {
    let state = ACTIVE
        .try_with(|actors| actors.try_borrow().ok()?.get(&data.addr()).copied())
        .ok()
        .flatten();
    if let Some(state) = state {
        dispatch(&state);
        1
    } else {
        0
    }
}

fn dispatch(state: &State) {
    let mut scope = ();
    // SAFETY: this is the sole consumer on the same thread, inside the
    // callback for the live queue and before the matching detach event.
    let mut queue = unsafe { AppInputQueue::from_raw(state.queue, &mut scope) };
    for _ in 0..32 {
        match queue.next_event() {
            Ok(NextInput::Ready(event)) => {
                let proof = event.event().motion().and_then(|motion| {
                    let edge = match motion.action() {
                        MotionAction::Down => "down",
                        MotionAction::Up => "up",
                        _ => return None,
                    };
                    // Distinguish dispatch from projection in CI diagnostics,
                    // without ever writing coordinates or device IDs to logs.
                    log(c"LutinRS own native motion edge reached input callback");
                    let expected = motion.pointer(0)?;
                    let mut axes = [0.0; 3];
                    let sample = motion
                        .axes_into(
                            0,
                            MotionSampleTime::Current,
                            &[MotionAxis::X, MotionAxis::Y, MotionAxis::Pressure],
                            &mut axes,
                        )
                        .ok()?;
                    let mut invalid = [7.0];
                    if axes != [expected.x, expected.y, expected.pressure]
                        || sample.pointer_id != expected.id
                        || sample.event_time_nanos != motion.time_nanos()
                        || sample.source & 0x02 == 0
                        || !matches!(
                            motion.axes_into(
                                usize::MAX,
                                MotionSampleTime::Current,
                                &[MotionAxis::X],
                                &mut invalid
                            ),
                            Err(InputError::PointerOutOfRange)
                        )
                        || invalid != [7.0]
                    {
                        log(c"LutinRS own native motion projection invariant failed");
                        return None;
                    }
                    Some(edge)
                });
                event.finish(proof.is_some());
                if let Some(edge) = proof {
                    if let Ok(message) = CString::new(format!(
                        "LutinRS verified own native motion projection {edge} instance={}",
                        state.instance
                    )) {
                        log(&message);
                    }
                }
            }
            Ok(NextInput::PreDispatched) => {}
            Ok(NextInput::Empty) | Err(_) => break,
        }
    }
}
