//! Value-level decoding of app input metadata, independent of Android ABI.
/// Platform classification for a single app-owned motion event.
/// This reports Android's hint; it does not implement a gesture recognizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionClassification {
    Unclassified,
    AmbiguousGesture,
    DeepPress,
    TwoFingerSwipe,
    MultiFingerSwipe,
    Pinch,
    Other(i32),
}
impl MotionClassification {
    pub const fn from_raw(value: i32) -> Self {
        match value {
            0 => Self::Unclassified,
            1 => Self::AmbiguousGesture,
            2 => Self::DeepPress,
            3 => Self::TwoFingerSwipe,
            4 => Self::MultiFingerSwipe,
            5 => Self::Pinch,
            other => Self::Other(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionAction {
    Down,
    Up,
    Move,
    Cancel,
    Outside,
    PointerDown(usize),
    PointerUp(usize),
    HoverMove,
    Scroll,
    HoverEnter,
    HoverExit,
    ButtonPress,
    ButtonRelease,
    Other(i32),
}
impl MotionAction {
    pub fn from_raw(raw: i32) -> Self {
        let action = raw & 0xff;
        let index = ((raw & 0xff00) >> 8) as usize;
        match action {
            0 => Self::Down,
            1 => Self::Up,
            2 => Self::Move,
            3 => Self::Cancel,
            4 => Self::Outside,
            5 => Self::PointerDown(index),
            6 => Self::PointerUp(index),
            7 => Self::HoverMove,
            8 => Self::Scroll,
            9 => Self::HoverEnter,
            10 => Self::HoverExit,
            11 => Self::ButtonPress,
            12 => Self::ButtonRelease,
            n => Self::Other(n),
        }
    }
}
/// Mouse/stylus button transition from the app's existing motion event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionButtonEdge {
    /// The single changed platform bit. Future platform button bits survive.
    pub changed_button: core::num::NonZeroU32,
    /// True for ACTION_BUTTON_PRESS; false for ACTION_BUTTON_RELEASE.
    pub pressed: bool,
    /// Platform button state reported on this event, not a prior snapshot.
    pub held_buttons: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionButtonRead {
    NotButtonAction,
    Unavailable,
    InvalidActionButton,
    Edge(MotionButtonEdge),
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn decode_button_edge(
    action: MotionAction,
    read: impl FnOnce() -> Option<(u32, u32)>,
) -> MotionButtonRead {
    let pressed = match action {
        MotionAction::ButtonPress => true,
        MotionAction::ButtonRelease => false,
        _ => return MotionButtonRead::NotButtonAction,
    };
    let Some((changed, held_buttons)) = read() else { return MotionButtonRead::Unavailable };
    if !changed.is_power_of_two() {
        return MotionButtonRead::InvalidActionButton;
    }
    let Some(changed_button) = core::num::NonZeroU32::new(changed) else {
        return MotionButtonRead::InvalidActionButton;
    };
    MotionButtonRead::Edge(MotionButtonEdge { changed_button, pressed, held_buttons })
}

/// Contact transition carried by one app MotionEvent. The pointer ID
/// can be tracked through a gesture; the index is local to this event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionContactChange {
    Pressed { pointer_id: i32, index: usize },
    Released { pointer_id: i32, index: usize },
    PointerCancelled { pointer_id: i32, index: usize },
    GestureCancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyDetails {
    pub action: i32,
    pub key_code: i32,
    pub meta_state: i32,
    pub repeat_count: i32,
    pub down_time_nanos: i64,
    pub event_time_nanos: i64,
}
/// An owned value copied from an input event already supplied to this app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppKeySnapshot {
    pub source: i32,
    /// Android's event device ID; it is not a globally stable device identity.
    pub device_id: i32,
    /// The device-dependent hardware scan code, not an Android key code.
    pub scan_code: i32,
    /// Raw Android event flags. They are not independent proof of provenance.
    pub flags: i32,
    pub key: KeyDetails,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerSample {
    pub id: i32,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}
/// Stable Android motion-axis identifiers for an app's own input event.
/// An axis value of zero is not proof that the hardware exposes that axis.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionAxis {
    X = 0,
    Y = 1,
    Pressure = 2,
    Size = 3,
    TouchMajor = 4,
    TouchMinor = 5,
    ToolMajor = 6,
    ToolMinor = 7,
    Orientation = 8,
    VerticalScroll = 9,
    HorizontalScroll = 10,
    Z = 11,
    RotationX = 12,
    RotationY = 13,
    RotationZ = 14,
    HatX = 15,
    HatY = 16,
    LeftTrigger = 17,
    RightTrigger = 18,
    Throttle = 19,
    Rudder = 20,
    Wheel = 21,
    Gas = 22,
    Brake = 23,
    Distance = 24,
    Tilt = 25,
    Scroll = 26,
    RelativeX = 27,
    RelativeY = 28,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionSampleTime {
    Current,
    Historical(usize),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerTool {
    Unknown,
    Finger,
    Stylus,
    Mouse,
    Eraser,
    Other(i32),
}
impl PointerTool {
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::Unknown,
            1 => Self::Finger,
            2 => Self::Stylus,
            3 => Self::Mouse,
            4 => Self::Eraser,
            n => Self::Other(n),
        }
    }
}
/// Owned event-wide metadata for a motion event supplied to this app.
/// Raw Android bitfields are preserved, including unfamiliar bits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NativeMotionMetadata {
    pub action: MotionAction,
    pub source: i32,
    /// Platform-local device ID, not a stable device identity.
    pub device_id: i32,
    /// Android motion flags, not proof of event provenance.
    pub flags: i32,
    pub edge_flags: i32,
    pub meta_state: i32,
    /// All pressed buttons, not the button that changed.
    pub button_state: i32,
    /// Gesture start in Android's monotonic nanoTime time base.
    pub down_time_nanos: i64,
    /// Latest sample time in the same time base.
    pub event_time_nanos: i64,
    /// Device-reported X/Y coordinate precision, not screen DPI.
    pub precision: [f32; 2],
}

/// Coordinates for one current or historical sample on the same app event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionCoordinateSpaces {
    /// Android's coordinates after the event's local transform.
    pub local: [f32; 2],
    /// Android's raw display-space coordinates. Not physical panel pixels,
    /// and not coordinates inferred from a presumed view offset.
    pub display: [f32; 2],
}

/// Metadata accompanying a caller-selected set of axis values. Button
/// and source masks describe the event, not a separately sampled past state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionAxesSample {
    pub pointer_id: i32,
    pub event_time_nanos: i64,
    pub tool: PointerTool,
    pub source: u32,
    pub button_state: u32,
}
/// Shared descriptor for projecting several samples of one app-owned
/// motion pointer. The event's source and button masks are not historical.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionBatchPointer {
    pub pointer_id: i32,
    pub tool: PointerTool,
    pub source: u32,
    pub button_state: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputError {
    NullEvent,
    Native { operation: &'static str, code: i32 },
    TokenExhausted,
    PointerOutOfRange,
    HistoryOutOfRange,
    AxisOutputLength,
    MotionTimeOutputLength,
    MotionPointerOutputLength,
}
impl core::fmt::Display for InputError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NullEvent => f.write_str("Android returned no input event; poll again"),
            Self::Native { operation, code } => write!(f, "{operation} failed with code {code}; keep polling, and drop the input queue if it keeps failing"),
            Self::TokenExhausted => f.write_str("The looper used up its fd tokens; remove unused registrations or use a new looper"),
            Self::PointerOutOfRange => f.write_str("Pass a pointer index below the event's pointer count"),
            Self::HistoryOutOfRange => f.write_str("Pass a history index below the event's history size"),
            Self::AxisOutputLength => f.write_str("Pass an axis output slice with one slot per pointer"),
            Self::MotionTimeOutputLength => f.write_str("Pass a time output slice with one slot per history entry plus one"),
            Self::MotionPointerOutputLength => f.write_str("Pass a pointer output slice with one slot per pointer"),
        }
    }
}
impl std::error::Error for InputError {}

// Public MotionEvent.FLAG_CANCELED is 0x20 in Android 13 and shares
// INPUT_EVENT_FLAG_CANCELED with Android 15's native input event.
#[cfg(any(target_os = "android", test))]
pub(super) fn decode_motion_contact_change(
    action: MotionAction,
    flags: i32,
    id_at: impl FnOnce(usize) -> Option<i32>,
) -> Result<Option<MotionContactChange>, InputError> {
    const FLAG_CANCELED: i32 = 0x20;
    let (index, pressed, cancelled) = match action {
        MotionAction::Down => (0, true, false),
        MotionAction::Up => (0, false, false),
        MotionAction::PointerDown(index) => (index, true, false),
        MotionAction::PointerUp(index) => (index, false, flags & FLAG_CANCELED != 0),
        MotionAction::Cancel => return Ok(Some(MotionContactChange::GestureCancelled)),
        _ => return Ok(None),
    };
    let pointer_id = id_at(index).ok_or(InputError::PointerOutOfRange)?;
    Ok(Some(if pressed {
        MotionContactChange::Pressed { pointer_id, index }
    } else if cancelled {
        MotionContactChange::PointerCancelled { pointer_id, index }
    } else {
        MotionContactChange::Released { pointer_id, index }
    }))
}

// Android guarantees stable pointer IDs while active, not stable event array
// positions. https://developer.android.com/develop/ui/views/touch-and-input/gestures/multi
#[cfg(any(target_os = "android", test))]
pub(super) fn resolve_motion_pointer_ids<const N: usize>(
    requested: &[i32; N],
    observed: impl IntoIterator<Item = i32>,
) -> Option<[usize; N]> {
    // Larger app-owned selections commonly use IDs in the platform's
    // small pointer-ID range. Resolve all unique requests in one pass
    // without allocating. Preserve the general path for arbitrary IDs
    // and small selections, including the empty no-read case.
    if N >= 8 && requested.iter().all(|id| (0..32).contains(id)) {
        let mut pending = requested.iter().fold(0_u32, |mask, &id| mask | (1_u32 << id));
        let mut resolved = [usize::MAX; 32];
        for (index, id) in observed.into_iter().enumerate() {
            if !(0..32).contains(&id) {
                continue;
            }
            let bit = 1_u32 << id;
            if pending & bit == 0 {
                continue;
            }
            resolved[id as usize] = index;
            pending &= !bit;
            if pending == 0 {
                return Some(requested.map(|id| resolved[id as usize]));
            }
        }
        return None;
    }
    let mut indices = [usize::MAX; N];
    let mut remaining = N;
    if remaining == 0 {
        return Some(indices);
    }
    for (index, id) in observed.into_iter().enumerate() {
        for (&request, slot) in requested.iter().zip(&mut indices) {
            if request == id && *slot == usize::MAX {
                *slot = index;
                remaining -= 1;
            }
        }
        if remaining == 0 {
            return Some(indices);
        }
    }
    None
}

// The NDK forwards Android status_t. On the supported Bionic ABIs
// WOULD_BLOCK is -EAGAIN and an interrupted native operation is -EINTR.
#[cfg(any(target_os = "android", test))]
pub(super) fn dequeue_app_input<T>(
    mut read: impl FnMut() -> (i32, Option<T>),
) -> Result<Option<T>, InputError> {
    const WOULD_BLOCK: i32 = -11;
    const INTERRUPTED: i32 = -4;
    for attempt in 0..4 {
        let (code, event) = read();
        match code {
            WOULD_BLOCK => return Ok(None),
            INTERRUPTED if attempt < 3 => continue,
            error if error < 0 => {
                return Err(InputError::Native { operation: "AInputQueue_getEvent", code: error });
            }
            _ => return event.map(Some).ok_or(InputError::NullEvent),
        }
    }
    unreachable!()
}

#[cfg(any(target_os = "android", test))]
#[derive(Default)]
pub(super) struct ManagedInputReadFailures(u8);

#[cfg(any(target_os = "android", test))]
impl ManagedInputReadFailures {
    pub(super) fn reset(&mut self) { self.0 = 0; }

    /// (Report the start of this error streak, close after exhausting retry.)
    pub(super) fn record(&mut self) -> (bool, bool) {
        self.0 = self.0.saturating_add(1);
        (self.0 == 1, self.0 >= 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies_known_values_and_retains_future_values() {
        use MotionClassification::*;
        let all = [Unclassified, AmbiguousGesture, DeepPress, TwoFingerSwipe, MultiFingerSwipe, Pinch];
        assert_eq!([0, 1, 2, 3, 4, 5].map(MotionClassification::from_raw), all);
        assert_eq!(MotionClassification::from_raw(7), Other(7));
        assert_eq!(MotionClassification::from_raw(-1), Other(-1));
    }

    #[test]
    fn contact_change_distinguishes_pointer_and_gesture_cancellation() {
        let id_at = |index: usize| [2, 8].get(index).copied();
        let action = MotionAction::from_raw(0x106);
        assert_eq!(decode_motion_contact_change(action, 0, id_at),
            Ok(Some(MotionContactChange::Released { pointer_id: 8, index: 1 })));
        assert_eq!(decode_motion_contact_change(action, 0x20, id_at),
            Ok(Some(MotionContactChange::PointerCancelled { pointer_id: 8, index: 1 })));
        assert_eq!(decode_motion_contact_change(MotionAction::Cancel, 0, |_| panic!("gesture cancel has no index")),
            Ok(Some(MotionContactChange::GestureCancelled)));
        assert_eq!(decode_motion_contact_change(MotionAction::Move, 0, |_| panic!("move has no action index")), Ok(None));
        assert_eq!(decode_motion_contact_change(MotionAction::PointerUp(2), 0, id_at),
            Err(InputError::PointerOutOfRange));
    }

    #[test]
    fn motion_ids_resolve_in_requested_order_without_assuming_event_index() {
        assert_eq!(resolve_motion_pointer_ids(&[8, 2, 8], [2, 8]), Some([1, 0, 1]));
        assert_eq!(resolve_motion_pointer_ids(&[8, 2, 8], [8, 2]), Some([0, 1, 0]));
        assert_eq!(resolve_motion_pointer_ids(&[8, -1], [8, 2]), None);
        assert_eq!(resolve_motion_pointer_ids(&[], std::iter::from_fn(|| panic!("empty selection read an ID"))), Some([]));
    }

    #[test]
    fn nonblocking_dequeue_does_not_turn_empty_or_interruption_into_queue_failure() {
        let mut outcomes = [(-4, None), (-11, None), (0, Some(7))].into_iter();
        assert_eq!(dequeue_app_input(|| outcomes.next().unwrap()), Ok(None));
        assert_eq!(dequeue_app_input(|| outcomes.next().unwrap()), Ok(Some(7)));
        assert_eq!(dequeue_app_input(|| (0, None::<u8>)), Err(InputError::NullEvent));
        let mut attempts = 0;
        assert_eq!(
            dequeue_app_input(|| { attempts += 1; (-4, None::<u8>) }),
            Err(InputError::Native { operation: "AInputQueue_getEvent", code: -4 }),
        );
        assert_eq!(attempts, 4);
    }

    #[test]
    fn one_read_failure_does_not_disable_later_events() {
        let mut budget = ManagedInputReadFailures::default();
        assert_eq!(budget.record(), (true, false));
        assert_eq!(budget.record(), (false, false));
        budget.reset(); // A real event or an ordinary empty read made progress.
        assert_eq!(budget.record(), (true, false));
        assert_eq!(budget.record(), (false, false));
        assert_eq!(budget.record(), (false, true));
    }

    #[test]
    fn pointer_tools_preserve_unknown_types() {
        assert_eq!(PointerTool::from_raw(1), PointerTool::Finger);
        assert_eq!(PointerTool::from_raw(2), PointerTool::Stylus);
        assert_eq!(PointerTool::from_raw(3), PointerTool::Mouse);
        assert_eq!(PointerTool::from_raw(4), PointerTool::Eraser);
        assert_eq!(PointerTool::from_raw(15), PointerTool::Other(15));
    }
    #[test]
    fn action_keeps_pointer_index() {
        assert_eq!(
            MotionAction::from_raw(5 | (4 << 8)),
            MotionAction::PointerDown(4)
        );
        assert_eq!(
            MotionAction::from_raw(6 | (2 << 8)),
            MotionAction::PointerUp(2)
        );
        assert_eq!(MotionAction::from_raw(2), MotionAction::Move);
        assert_eq!(MotionAction::from_raw(200), MotionAction::Other(200));
    }
}

#[cfg(test)]
#[test]
fn button_edge_keeps_transition_and_current_state_separate() {
    use MotionAction::{ButtonPress, ButtonRelease, HoverMove};
    use MotionButtonRead::{Edge, InvalidActionButton, NotButtonAction, Unavailable};
    assert_eq!(decode_button_edge(HoverMove, || panic!("must not read hover action button")), NotButtonAction);
    assert_eq!(decode_button_edge(ButtonRelease, || None), Unavailable);
    assert_eq!(decode_button_edge(ButtonPress, || Some((0, 4))), InvalidActionButton);
    assert_eq!(decode_button_edge(ButtonPress, || Some((3, 4))), InvalidActionButton);
    assert_eq!(decode_button_edge(ButtonPress, || Some((4, 7))), Edge(MotionButtonEdge {
        changed_button: core::num::NonZeroU32::new(4).unwrap(), pressed: true, held_buttons: 7,
    }));
    assert_eq!(decode_button_edge(ButtonRelease, || Some((1 << 31, 1))), Edge(MotionButtonEdge {
        changed_button: core::num::NonZeroU32::new(1 << 31).unwrap(), pressed: false, held_buttons: 1,
    }));
}

#[cfg(test)]
#[test]
fn larger_motion_id_selections_keep_first_match_duplicates_and_stop_point() {
    fn baseline<const N: usize>(requested: &[i32; N], observed: impl IntoIterator<Item=i32>) -> Option<[usize;N]> {
        let mut indices = [usize::MAX;N];
        let mut remaining = N;
        if remaining == 0 { return Some(indices); }
        for (index, id) in observed.into_iter().enumerate() {
            for (&request, slot) in requested.iter().zip(&mut indices) {
                if request == id && *slot == usize::MAX {
                    *slot = index;
                    remaining -= 1;
                }
            }
            if remaining == 0 { return Some(indices); }
        }
        None
    }
    fn parity<const N: usize>(requested: &[i32;N], observed: &[i32]) {
        let count_old = core::cell::Cell::new(0);
        let count_new = core::cell::Cell::new(0);
        let old = baseline(requested, observed.iter().copied().inspect(|_| count_old.set(count_old.get()+1)));
        let new = resolve_motion_pointer_ids(requested, observed.iter().copied().inspect(|_| count_new.set(count_new.get()+1)));
        assert_eq!(old,new);
        assert_eq!(count_old.get(),count_new.get());
    }

    let observed: Vec<_> = [-1, 39, 1, 1, 0, 7, 7, 31].into_iter().chain(0..32).collect();
    parity(&[7,1,31,0,31,7,1,0], &observed);
    parity(&[7,1,31,0,31,7,1,-1], &observed);
    parity(&[7,1,31,0,31,7,1,40], &observed);
    parity(&[7,1,31,0,31,7,1,30], &observed[..8]);
    let mut seed=0x1234_5678_u32;
    for index in 0..4_096 {
        let mut sample=|| {seed=seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (seed >> 27) as i32};
        let req: [i32;32] = core::array::from_fn(|_|sample());
        let mut observed: Vec<_> = (0..64).map(|_|sample()).collect();
        if index % 2 == 0 { observed.extend(0..32); }
        parity(&[], &observed);
        parity(&[req[0]], &observed);
        parity(&[req[0],req[1],req[2],req[3]], &observed);
        parity::<8>(req[..8].try_into().unwrap(), &observed);
        parity::<16>(req[..16].try_into().unwrap(), &observed);
        parity(&req, &observed);
    }
}
