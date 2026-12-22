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
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerSample {
    pub id: i32,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputError {
    NullEvent,
    Native { operation: &'static str, code: i32 },
    TokenExhausted,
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
