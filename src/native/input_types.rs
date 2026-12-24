//! Value-level decoding of app input metadata, independent of Android ABI.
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
        write!(f, "{self:?}")
    }
}
impl std::error::Error for InputError {}
#[cfg(test)]
mod tests {
    use super::*;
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
