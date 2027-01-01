//! Own-app native input queue/event lifetimes. No system input interception,
//! event injection, key logging or other-window access.
use super::{
    AppKeySnapshot, NativeMotionMetadata, FdToken, InputError, KeyDetails, LoopError, MotionAction, MotionAxesSample, MotionAxis,
    MotionBatchPointer, MotionButtonRead, MotionClassification, MotionContactChange, MotionCoordinateSpaces, MotionSampleTime, Looper, PointerSample,
    PointerTool, PollOutcome,
};
use core::{
    ffi::c_void,
    marker::PhantomData,
    ptr::{self, NonNull},
    time::Duration,
};
use std::rc::Rc;
#[repr(C)]
struct Event {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Queue {
    _opaque: [u8; 0],
}
#[link(name = "android")]
unsafe extern "C" {
    fn AInputEvent_getType(event: *const Event) -> i32;
    fn AInputEvent_getSource(event: *const Event) -> i32;
    fn AInputEvent_getDeviceId(event: *const Event) -> i32;
    fn AKeyEvent_getAction(event: *const Event) -> i32;
    fn AKeyEvent_getKeyCode(event: *const Event) -> i32;
    fn AKeyEvent_getScanCode(event: *const Event) -> i32;
    fn AKeyEvent_getFlags(event: *const Event) -> i32;
    fn AKeyEvent_getMetaState(event: *const Event) -> i32;
    fn AKeyEvent_getRepeatCount(event: *const Event) -> i32;
    fn AKeyEvent_getDownTime(event: *const Event) -> i64;
    fn AKeyEvent_getEventTime(event: *const Event) -> i64;
    fn AMotionEvent_getAction(event: *const Event) -> i32;
    fn AMotionEvent_getPointerCount(event: *const Event) -> usize;
    fn AMotionEvent_getPointerId(event: *const Event, index: usize) -> i32;
    fn AMotionEvent_getToolType(event: *const Event, index: usize) -> i32;
    fn AMotionEvent_getButtonState(event: *const Event) -> i32;
    fn AMotionEvent_getFlags(event: *const Event) -> i32;
    fn AMotionEvent_getEdgeFlags(event: *const Event) -> i32;
    fn AMotionEvent_getMetaState(event: *const Event) -> i32;
    fn AMotionEvent_getDownTime(event: *const Event) -> i64;
    fn AMotionEvent_getXPrecision(event: *const Event) -> f32;
    fn AMotionEvent_getYPrecision(event: *const Event) -> f32;
    fn AMotionEvent_getAxisValue(event: *const Event, axis: i32, index: usize) -> f32;
    fn AMotionEvent_getHistoricalAxisValue(
        event: *const Event,
        axis: i32,
        index: usize,
        history: usize,
    ) -> f32;
    fn AMotionEvent_getX(event: *const Event, index: usize) -> f32;
    fn AMotionEvent_getY(event: *const Event, index: usize) -> f32;
    fn AMotionEvent_getRawX(event: *const Event, index: usize) -> f32;
    fn AMotionEvent_getRawY(event: *const Event, index: usize) -> f32;
    fn AMotionEvent_getPressure(event: *const Event, index: usize) -> f32;
    fn AMotionEvent_getEventTime(event: *const Event) -> i64;
    fn AMotionEvent_getHistorySize(event: *const Event) -> usize;
    fn AMotionEvent_getHistoricalEventTime(event: *const Event, history: usize) -> i64;
    fn AMotionEvent_getHistoricalX(event: *const Event, index: usize, history: usize) -> f32;
    fn AMotionEvent_getHistoricalY(event: *const Event, index: usize, history: usize) -> f32;
    fn AMotionEvent_getHistoricalRawX(event: *const Event, index: usize, history: usize) -> f32;
    fn AMotionEvent_getHistoricalRawY(event: *const Event, index: usize, history: usize) -> f32;
    fn AMotionEvent_getHistoricalPressure(event: *const Event, index: usize, history: usize)
        -> f32;
    fn AInputQueue_getEvent(queue: *mut Queue, out: *mut *mut Event) -> i32;
    fn AInputQueue_preDispatchEvent(queue: *mut Queue, event: *mut Event) -> i32;
    fn AInputQueue_finishEvent(queue: *mut Queue, event: *mut Event, handled: i32);
    fn AInputQueue_attachLooper(
        queue: *mut Queue,
        looper: *mut c_void,
        ident: i32,
        callback: Option<unsafe extern "C" fn(i32, i32, *mut c_void) -> i32>,
        data: *mut c_void,
    );
    fn AInputQueue_detachLooper(queue: *mut Queue);
}
pub(crate) struct OwnedInputCopy {
    event: NonNull<c_void>,
    release: unsafe extern "C" fn(*const c_void),
    _thread: PhantomData<Rc<()>>,
}
impl OwnedInputCopy {
    /// # Safety
    /// event is one owned NDK Java input-event copy and release is exactly
    /// AInputEvent_release, from the same persistent NDK library.
    pub(crate) unsafe fn from_copy(
        event: NonNull<c_void>,
        release: unsafe extern "C" fn(*const c_void),
    ) -> Self {
        Self { event, release, _thread: PhantomData }
    }

    pub(crate) fn event(&self) -> BorrowedInputEvent<'_> {
        // SAFETY: the snapshot owns and keeps its native copy alive and
        // borrowing it prevents release before the view's final use.
        unsafe { BorrowedInputEvent::from_raw(self.event, self) }
    }
}
impl Drop for OwnedInputCopy {
    fn drop(&mut self) {
        // SAFETY: independently owned copy, balanced exactly once.
        unsafe { (self.release)(self.event.as_ptr()) };
    }
}

/// App-owned snapshot copied by Android from a Java MotionEvent. It is
/// separate from a NativeActivity queue event: no pre-dispatch, finish, or
/// injection is possible through this type.
pub struct AppMotionSnapshot(pub(crate) OwnedInputCopy);
impl AppMotionSnapshot {
    pub fn event(&self) -> BorrowedInputEvent<'_> {
        self.0.event()
    }
}

/// View of a borrowed input event already delivered to this app. Cannot
/// outlive the native event or its owning callback/queue guard.
pub struct BorrowedInputEvent<'frame> {
    ptr: NonNull<Event>,
    _scope: PhantomData<&'frame ()>,
    _thread: PhantomData<Rc<()>>,
}
impl<'frame> BorrowedInputEvent<'frame> {
    /// Wrap a live app-owned event from the application's native callback.
    /// # Safety
    /// caller guarantees the exact AInputEvent pointer and its lifetime
    /// throughout scope, and that the event belongs to this app. Existing
    /// owner retains responsibility for finishing/releasing the event.
    pub unsafe fn from_raw<T: ?Sized>(event: NonNull<c_void>, _scope: &'frame T) -> Self {
        Self {
            ptr: event.cast(),
            _scope: PhantomData,
            _thread: PhantomData,
        }
    }
    pub fn event_type(&self) -> i32 {
        unsafe { AInputEvent_getType(self.ptr.as_ptr()) }
    }
    pub fn source(&self) -> i32 {
        unsafe { AInputEvent_getSource(self.ptr.as_ptr()) }
    }
    pub fn key(&self) -> Option<KeyDetails> {
        if self.event_type() != 1 {
            return None;
        }
        let p = self.ptr.as_ptr();
        // SAFETY: type checked, event lifetime tied to this guard.
        Some(unsafe {
            KeyDetails {
                action: AKeyEvent_getAction(p),
                key_code: AKeyEvent_getKeyCode(p),
                meta_state: AKeyEvent_getMetaState(p),
                repeat_count: AKeyEvent_getRepeatCount(p),
                down_time_nanos: AKeyEvent_getDownTime(p),
                event_time_nanos: AKeyEvent_getEventTime(p),
            }
        })
    }
    /// Copy full key metadata while this app's native event is still live.
    /// This reads neither Android services nor other input event sources.
    pub fn key_snapshot(&self) -> Option<AppKeySnapshot> {
        let key = self.key()?;
        let event = self.ptr.as_ptr();
        // SAFETY: key() checked the event type; the live immutable event
        // stays valid for all of these direct native observations.
        Some(unsafe {
            AppKeySnapshot {
                key,
                source: AInputEvent_getSource(event),
                device_id: AInputEvent_getDeviceId(event),
                scan_code: AKeyEvent_getScanCode(event),
                flags: AKeyEvent_getFlags(event),
            }
        })
    }

    pub fn motion(&self) -> Option<MotionEvent<'_>> {
        (self.event_type() == 2).then_some(MotionEvent {
            ptr: self.ptr,
            _scope: PhantomData,
            _thread: PhantomData,
        })
    }
}
/// Typed borrowed multi-pointer motion event; coordinate and historical
/// access is bounds checked and allocation-free.
pub struct MotionEvent<'event> {
    ptr: NonNull<Event>,
    _scope: PhantomData<&'event ()>,
    _thread: PhantomData<Rc<()>>,
}
// Indices resolved from IDs belong only to this immutable event. Their
// already-read identities and pointer count can serve the same projection.
struct MotionPointerSelection<'a> {
    indices: &'a [usize],
    resolved: Option<(&'a [i32], usize)>,
}

impl MotionEvent<'_> {
    pub(crate) fn raw_for_java(&self) -> *const c_void {
        self.ptr.as_ptr().cast()
    }

    pub fn action(&self) -> MotionAction {
        MotionAction::from_raw(unsafe { AMotionEvent_getAction(self.ptr.as_ptr()) })
    }
    /// Android's current classification for this app event.
    /// `None` means the public function is unavailable; an event with
    /// no recognized gesture is `Some(MotionClassification::Unclassified)`.
    /// A later event in the same gesture can carry a different classification.
    pub fn classification(&self) -> Option<MotionClassification> {
        use std::sync::OnceLock;
        type Classify = unsafe extern "C" fn(*const Event) -> i32;
        static API: OnceLock<Option<Classify>> = OnceLock::new();
        let get = API.get_or_init(|| {
            let symbol = super::lookup_native_symbol(c"libandroid.so", c"AMotionEvent_getClassification")?;
            // SAFETY: the NDK header declares this ABI; lookup retains libandroid.
            Some(unsafe { core::mem::transmute::<*mut c_void, Classify>(symbol.as_ptr()) })
        }).as_ref()?;
        // SAFETY: MotionEvent proves this pointer is live and correctly typed.
        Some(MotionClassification::from_raw(unsafe { get(self.ptr.as_ptr()) }))
    }

    /// Read the button changed by ACTION_BUTTON_PRESS or ACTION_BUTTON_RELEASE.
    /// The public getter is optional and is never invoked for
    /// other actions, where Android leaves its result undefined.
    pub fn button_edge(&self) -> MotionButtonRead {
        super::input_types::decode_button_edge(self.action(), || {
            use std::sync::OnceLock;
            type Get = unsafe extern "C" fn(*const Event) -> i32;
            static API: OnceLock<Option<Get>> = OnceLock::new();
            let get = API.get_or_init(|| {
                let symbol = super::lookup_native_symbol(c"libandroid.so", c"AMotionEvent_getActionButton")?;
                // SAFETY: the public NDK input.h declares this exact signature.
                Some(unsafe { core::mem::transmute::<*mut c_void, Get>(symbol.as_ptr()) })
            }).as_ref()?;
            // SAFETY: the decoder calls this closure for button edges only;
            // the borrowed MotionEvent keeps the immutable native event live.
            Some(unsafe {
                (get(self.ptr.as_ptr()) as u32, AMotionEvent_getButtonState(self.ptr.as_ptr()) as u32)
            })
        })
    }

    /// Decode this app event's contact edge without dispatching or tracking a
    /// gesture. A cancelled pointer release is not a normal release. A
    /// gesture-wide cancellation has no pointer index, even if coordinates
    /// are present. Move and other non-contact actions return None.
    pub fn contact_change(&self) -> Result<Option<MotionContactChange>, InputError> {
        let action = self.action();
        let event = self.ptr.as_ptr();
        // SAFETY: native motion event remains live and immutable.
        let flags = if matches!(action, MotionAction::PointerUp(_)) {
            unsafe { AMotionEvent_getFlags(event) }
        } else {
            0
        };
        super::input_types::decode_motion_contact_change(action, flags, |index| {
            (index < self.pointer_count()).then(|| unsafe { AMotionEvent_getPointerId(event, index) })
        })
    }

    /// Copy event-wide gesture metadata without walking pointer samples.
    pub fn metadata(&self) -> NativeMotionMetadata {
        let event = self.ptr.as_ptr();
        // SAFETY: all getters read the same live, immutable app motion
        // event; none retain or modify it.
        unsafe {
            NativeMotionMetadata {
                action: self.action(),
                source: AInputEvent_getSource(event),
                device_id: AInputEvent_getDeviceId(event),
                flags: AMotionEvent_getFlags(event),
                edge_flags: AMotionEvent_getEdgeFlags(event),
                meta_state: AMotionEvent_getMetaState(event),
                button_state: AMotionEvent_getButtonState(event),
                down_time_nanos: AMotionEvent_getDownTime(event),
                event_time_nanos: self.time_nanos(),
                precision: [
                    AMotionEvent_getXPrecision(event),
                    AMotionEvent_getYPrecision(event),
                ],
            }
        }
    }

    pub fn time_nanos(&self) -> i64 {
        unsafe { AMotionEvent_getEventTime(self.ptr.as_ptr()) }
    }
    pub fn pointer_count(&self) -> usize {
        unsafe { AMotionEvent_getPointerCount(self.ptr.as_ptr()) }
    }
    /// Find the current event index for a gesture pointer ID.
    /// Android may reorder pointer indices between events. Do not cache
    /// this result across events; an ID absent from this event returns None.
    pub fn pointer_index(&self, id: i32) -> Option<usize> {
        self.pointer_indices(&[id]).map(|[index]| index)
    }

    /// Resolve a small fixed set of gesture IDs in caller order with one
    /// native scan. Repeated IDs return the same index; any missing ID
    /// returns None without exposing partial results.
    pub fn pointer_indices<const N: usize>(&self, ids: &[i32; N]) -> Option<[usize; N]> {
        self.pointer_indices_in_event(ids, self.pointer_count())
    }

    fn pointer_indices_in_event<const N: usize>(&self, ids: &[i32; N], count: usize) -> Option<[usize; N]> {
        let event = self.ptr.as_ptr();
        let observed = (0..count).map(|index| {
            // SAFETY: immutable motion event and index bounded by its own count.
            unsafe { AMotionEvent_getPointerId(event, index) }
        });
        super::input_types::resolve_motion_pointer_ids(ids, observed)
    }

    pub fn history_count(&self) -> usize {
        unsafe { AMotionEvent_getHistorySize(self.ptr.as_ptr()) }
    }
    pub fn pointer(&self, index: usize) -> Option<PointerSample> {
        if index >= self.pointer_count() {
            return None;
        }
        let p = self.ptr.as_ptr();
        Some(unsafe {
            PointerSample {
                id: AMotionEvent_getPointerId(p, index),
                x: AMotionEvent_getX(p, index),
                y: AMotionEvent_getY(p, index),
                pressure: AMotionEvent_getPressure(p, index),
            }
        })
    }
    /// Project both coordinate spaces for a current pointer. This reads
    /// only the app's existing event, does not sample the global pointer,
    /// and makes no claim about historical raw coordinates.
    pub fn coordinate_spaces(&self, index: usize) -> Option<MotionCoordinateSpaces> {
        if index >= self.pointer_count() {
            return None;
        }
        let event = self.ptr.as_ptr();
        // SAFETY: this immutable borrowed motion event and the checked
        // pointer index remain valid for all four direct NDK reads.
        Some(unsafe {
            MotionCoordinateSpaces {
                local: [AMotionEvent_getX(event, index), AMotionEvent_getY(event, index)],
                display: [
                    AMotionEvent_getRawX(event, index),
                    AMotionEvent_getRawY(event, index),
                ],
            }
        })
    }

    /// Project both native coordinate spaces for one existing history
    /// sample. Indices refer to the borrowed event's pointer and history
    /// slots, not pointer IDs. No extrapolation or current-sample fallback.
    pub fn historical_coordinate_spaces(
        &self,
        pointer: usize,
        history: usize,
    ) -> Option<MotionCoordinateSpaces> {
        if pointer >= self.pointer_count() || history >= self.history_count() {
            return None;
        }
        let event = self.ptr.as_ptr();
        // SAFETY: the motion event is live and both indices were checked
        // against that same immutable event before the four NDK reads.
        Some(unsafe {
            MotionCoordinateSpaces {
                local: [
                    AMotionEvent_getHistoricalX(event, pointer, history),
                    AMotionEvent_getHistoricalY(event, pointer, history),
                ],
                display: [
                    AMotionEvent_getHistoricalRawX(event, pointer, history),
                    AMotionEvent_getHistoricalRawY(event, pointer, history),
                ],
            }
        })
    }

    /// Copy the requested current or historical axes into caller storage.
    /// All indices and lengths are checked before writing. The native
    /// event remains borrowed, no pointer/axis staging buffer is allocated,
    /// and input is limited to events already delivered to this app.
    pub fn axes_into(
        &self,
        pointer: usize,
        sample: MotionSampleTime,
        axes: &[MotionAxis],
        output: &mut [f32],
    ) -> Result<MotionAxesSample, InputError> {
        if axes.len() != output.len() {
            return Err(InputError::AxisOutputLength);
        }
        if pointer >= self.pointer_count() {
            return Err(InputError::PointerOutOfRange);
        }
        if matches!(sample, MotionSampleTime::Historical(index) if index >= self.history_count()) {
            return Err(InputError::HistoryOutOfRange);
        }
        let event = self.ptr.as_ptr();
        match sample {
            MotionSampleTime::Current => {
                for (&axis, value) in axes.iter().zip(output) {
                    *value = unsafe { AMotionEvent_getAxisValue(event, axis as i32, pointer) };
                }
            }
            MotionSampleTime::Historical(index) => {
                for (&axis, value) in axes.iter().zip(output) {
                    *value = unsafe {
                        AMotionEvent_getHistoricalAxisValue(event, axis as i32, pointer, index)
                    };
                }
            }
        }
        // SAFETY: validated pointer and history indices; guards keep the
        // immutable event alive throughout all projection calls.
        Ok(unsafe {
            MotionAxesSample {
                pointer_id: AMotionEvent_getPointerId(event, pointer),
                event_time_nanos: match sample {
                    MotionSampleTime::Current => AMotionEvent_getEventTime(event),
                    MotionSampleTime::Historical(index) => {
                        AMotionEvent_getHistoricalEventTime(event, index)
                    }
                },
                tool: PointerTool::from_raw(AMotionEvent_getToolType(event, pointer)),
                source: AInputEvent_getSource(event) as u32,
                button_state: AMotionEvent_getButtonState(event) as u32,
            }
        })
    }

    /// Project a selection of current or historical samples for one
    /// app-owned pointer. Axis values are sample-major, in the requested
    /// order; the corresponding native timestamp is written separately.
    /// All shapes and history indices are validated before either output
    /// changes. Empty axis selections are allowed for timestamps only.
    pub fn axes_batch_into(
        &self,
        pointer: usize,
        samples: &[MotionSampleTime],
        axes: &[MotionAxis],
        output: &mut [f32],
        time_nanos: &mut [i64],
    ) -> Result<MotionBatchPointer, InputError> {
        let mut metadata = [None];
        self.axes_for_pointers_into(&[pointer], samples, axes, output, time_nanos, &mut metadata)?;
        Ok(metadata[0].expect("successful single-pointer batch has metadata"))
    }

    /// Project a fixed set of gesture pointer IDs rather than event indices.
    /// An ID absent from this event returns PointerOutOfRange. No axis,
    /// timestamp, or metadata output is changed on any validation error.
    pub fn axes_for_pointer_ids_into<const N: usize>(
        &self,
        ids: &[i32; N],
        samples: &[MotionSampleTime],
        axes: &[MotionAxis],
        output: &mut [f32],
        time_nanos: &mut [i64],
        metadata: &mut [Option<MotionBatchPointer>],
    ) -> Result<(), InputError> {
        let count = self.pointer_count();
        let indices = self.pointer_indices_in_event(ids, count).ok_or(InputError::PointerOutOfRange)?;
        self.project_axes(
            MotionPointerSelection { indices: &indices, resolved: Some((ids, count)) },
            samples, axes, output, time_nanos, metadata,
        )
    }

    /// Project several pointers and time samples from a single event.
    /// Values are ordered by sample, selected pointer, then axis.
    /// Timestamps are written once per sample, pointer metadata once per
    /// selected pointer. An invalid index or shape leaves all outputs intact.
    pub fn axes_for_pointers_into(
        &self,
        pointers: &[usize],
        samples: &[MotionSampleTime],
        axes: &[MotionAxis],
        output: &mut [f32],
        time_nanos: &mut [i64],
        metadata: &mut [Option<MotionBatchPointer>],
    ) -> Result<(), InputError> {
        self.project_axes(
            MotionPointerSelection { indices: pointers, resolved: None },
            samples, axes, output, time_nanos, metadata,
        )
    }

    fn project_axes(
        &self,
        selection: MotionPointerSelection<'_>,
        samples: &[MotionSampleTime],
        axes: &[MotionAxis],
        output: &mut [f32],
        time_nanos: &mut [i64],
        metadata: &mut [Option<MotionBatchPointer>],
    ) -> Result<(), InputError> {
        let MotionPointerSelection { indices: pointers, resolved } = selection;
        let row_width = pointers.len().checked_mul(axes.len())
            .ok_or(InputError::AxisOutputLength)?;
        if samples.len().checked_mul(row_width) != Some(output.len()) {
            return Err(InputError::AxisOutputLength);
        }
        if samples.len() != time_nanos.len() {
            return Err(InputError::MotionTimeOutputLength);
        }
        if pointers.len() != metadata.len() {
            return Err(InputError::MotionPointerOutputLength);
        }
        let count = resolved.map_or_else(|| self.pointer_count(), |(_, count)| count);
        if pointers.iter().any(|&index| index >= count) {
            return Err(InputError::PointerOutOfRange);
        }
        let history = self.history_count();
        if samples.iter().any(|sample|
            matches!(sample, MotionSampleTime::Historical(index) if *index >= history)
        ) {
            return Err(InputError::HistoryOutOfRange);
        }
        let event = self.ptr.as_ptr();
        // SAFETY: checked pointers and immutable native event. Android
        // exposes these masks once for the event, not per history sample.
        let (source, button_state) = unsafe {
            (AInputEvent_getSource(event) as u32, AMotionEvent_getButtonState(event) as u32)
        };
        for (at, (&pointer, slot)) in pointers.iter().zip(metadata).enumerate() {
            *slot = Some(unsafe {
                MotionBatchPointer {
                    // ID resolution already read and matched these exact
                    // identities in this event, including repeated IDs.
                    pointer_id: resolved.map_or_else(
                        || AMotionEvent_getPointerId(event, pointer),
                        |(ids, _)| ids[at],
                    ),
                    tool: PointerTool::from_raw(AMotionEvent_getToolType(event, pointer)),
                    source,
                    button_state,
                }
            });
        }
        for (row, (sample, time)) in samples.iter().zip(time_nanos).enumerate() {
            let row_start = row * row_width;
            *time = unsafe {
                match *sample {
                    MotionSampleTime::Current => AMotionEvent_getEventTime(event),
                    MotionSampleTime::Historical(index) => AMotionEvent_getHistoricalEventTime(event, index),
                }
            };
            for (column, &pointer) in pointers.iter().enumerate() {
                let start = row_start + column * axes.len();
                let values = &mut output[start..start + axes.len()];
                for (&axis, out) in axes.iter().zip(values) {
                    *out = unsafe {
                        match *sample {
                            MotionSampleTime::Current => AMotionEvent_getAxisValue(event, axis as i32, pointer),
                            MotionSampleTime::Historical(index) =>
                                AMotionEvent_getHistoricalAxisValue(event, axis as i32, pointer, index),
                        }
                    };
                }
            }
        }
        Ok(())
    }

    pub fn historical_time_nanos(&self, history: usize) -> Option<i64> {
        (history < self.history_count())
            .then(|| unsafe { AMotionEvent_getHistoricalEventTime(self.ptr.as_ptr(), history) })
    }
    pub fn historical_pointer(&self, index: usize, history: usize) -> Option<PointerSample> {
        if index >= self.pointer_count() || history >= self.history_count() {
            return None;
        }
        let p = self.ptr.as_ptr();
        Some(unsafe {
            PointerSample {
                id: AMotionEvent_getPointerId(p, index),
                x: AMotionEvent_getHistoricalX(p, index, history),
                y: AMotionEvent_getHistoricalY(p, index, history),
                pressure: AMotionEvent_getHistoricalPressure(p, index, history),
            }
        })
    }
}
/// Old name of [`InputQueue`].
#[deprecated(note = "renamed to InputQueue")]
pub type AppInputQueue<'lifecycle> = InputQueue<'lifecycle>;

/// Borrow the app's own NativeActivity input queue. No queue ownership is
/// transferred by Android; its lifecycle owner must keep it alive.
#[doc(alias = "AInputQueue")]
#[doc(alias = "AppInputQueue")]
pub struct InputQueue<'lifecycle> {
    ptr: NonNull<Queue>,
    _scope: PhantomData<&'lifecycle mut ()>,
    _thread: PhantomData<Rc<()>>,
}
pub enum NextInput<'queue> {
    Empty,
    PreDispatched,
    Ready(InputEventGuard<'queue>),
}
pub struct InputEventGuard<'queue> {
    queue: NonNull<Queue>,
    event: NonNull<Event>,
    finished: bool,
    _scope: PhantomData<&'queue mut ()>,
    _thread: PhantomData<Rc<()>>,
}
impl<'lifecycle> InputQueue<'lifecycle> {
    /// Construct only from the app's own NativeActivity input-queue lifecycle.
    /// # Safety
    /// pointer must be live and app-owned for the complete scope; no other
    /// app framework/thread may consume this same queue. Caller detaches
    /// before queue destruction. Not for global or other-app input.
    pub unsafe fn from_raw<T: ?Sized>(queue: NonNull<c_void>, _scope: &'lifecycle mut T) -> Self {
        Self {
            ptr: queue.cast(),
            _scope: PhantomData,
            _thread: PhantomData,
        }
    }
    /// One event with exact finish responsibility. IME/system pre-dispatch
    /// returns separately; Android owns it again and we must not finish it.
    pub fn next_event(&mut self) -> Result<NextInput<'_>, InputError> {
        // One nonblocking dequeue lets Android also drain the readiness
        // signal for an empty queue. A separate hasEvents probe cannot do
        // that, and its answer could be stale before the dequeue.
        let event = super::input_types::dequeue_app_input(|| {
            let mut event = ptr::null_mut();
            let code = unsafe { AInputQueue_getEvent(self.ptr.as_ptr(), &mut event) };
            (code, NonNull::new(event))
        })?;
        let Some(event) = event else { return Ok(NextInput::Empty) };
        // SAFETY: native queue returned event; pre-dispatch can transfer it
        // back to the OS; do not use it or finish it on nonzero result.
        if unsafe { AInputQueue_preDispatchEvent(self.ptr.as_ptr(), event.as_ptr()) } != 0 {
            return Ok(NextInput::PreDispatched);
        }
        Ok(NextInput::Ready(InputEventGuard {
            queue: self.ptr,
            event,
            finished: false,
            _scope: PhantomData,
            _thread: PhantomData,
        }))
    }

    /// Attach the app's exclusive queue to a dedicated Looper with
    /// a lifetime-bound token. Poll via the registration and drop it before
    /// queue destruction. No native callback pointer or injection.
    pub fn attach<'a>(
        &'a mut self,
        owner: &'a mut Looper,
    ) -> Result<InputRegistration<'a, 'lifecycle>, InputError> {
        let token = owner
            .add_input_token()
            .map_err(|_| InputError::TokenExhausted)?;
        // SAFETY: live owner Looper and exclusive app input queue; no callback.
        unsafe {
            AInputQueue_attachLooper(
                self.ptr.as_ptr(),
                owner.raw_for_input(),
                token.ident,
                None,
                ptr::null_mut(),
            )
        };
        Ok(InputRegistration {
            queue: self,
            owner,
            token,
        })
    }
}
impl InputEventGuard<'_> {
    pub fn event(&self) -> BorrowedInputEvent<'_> {
        BorrowedInputEvent {
            ptr: self.event,
            _scope: PhantomData,
            _thread: PhantomData,
        }
    }
    pub fn finish(mut self, handled: bool) {
        self.complete(handled);
    }
    fn complete(&mut self, handled: bool) {
        if !self.finished {
            self.finished = true;
            unsafe {
                AInputQueue_finishEvent(
                    self.queue.as_ptr(),
                    self.event.as_ptr(),
                    i32::from(handled),
                )
            }
        }
    }
}
impl Drop for InputEventGuard<'_> {
    fn drop(&mut self) {
        self.complete(false)
    }
}
pub struct InputRegistration<'owner, 'lifecycle> {
    queue: &'owner mut InputQueue<'lifecycle>,
    owner: &'owner mut Looper,
    token: FdToken,
}
impl InputRegistration<'_, '_> {
    pub fn token(&self) -> FdToken {
        self.token
    }
    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.owner.poll_once(timeout)
    }
    pub fn next_event(&mut self) -> Result<NextInput<'_>, InputError> {
        self.queue.next_event()
    }
}
impl Drop for InputRegistration<'_, '_> {
    fn drop(&mut self) {
        unsafe { AInputQueue_detachLooper(self.queue.ptr.as_ptr()) };
        self.owner.remove_input_token(self.token);
    }
}

/// SAFETY: app-exclusive live queue, current lifecycle thread, and stable
/// callback identity through detach.
pub(super) unsafe fn attach_activity_callback(
    queue: NonNull<c_void>,
    callback: unsafe extern "C" fn(i32, i32, *mut c_void) -> i32,
    data: *mut c_void,
) -> bool {
    let Some(looper) = super::looper::current_activity_looper() else {
        return false;
    };
    unsafe {
        AInputQueue_attachLooper(
            queue.cast().as_ptr(),
            looper.as_ptr(),
            0,
            Some(callback),
            data,
        )
    };
    true
}

/// SAFETY: input queue is still live in the matching lifecycle callback.
pub(super) unsafe fn detach_activity_callback(queue: NonNull<c_void>) {
    unsafe {
        AInputQueue_detachLooper(queue.cast().as_ptr());
    }
}
