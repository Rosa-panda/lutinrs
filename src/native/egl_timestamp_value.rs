use core::time::Duration;

/// An independently reported stage of one current app window frame.
/// A known time is a native timestamp, not a prediction or a reuse fence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EglFrameStageTime {
    Unsupported,
    Pending,
    Invalid,
    Known(Duration),
}

impl EglFrameStageTime {
    pub(crate) fn from_native(value: i64) -> Option<Self> {
        match value {
            -2 => Some(Self::Pending),
            -1 => Some(Self::Invalid),
            value => u64::try_from(value)
                .ok()
                .map(|ns| Self::Known(Duration::from_nanos(ns))),
        }
    }
}

#[cfg(test)]
#[test]
fn egl_frame_timestamp_keeps_both_negative_sentinels_distinct() {
    use EglFrameStageTime::*;
    assert_eq!(EglFrameStageTime::from_native(-2), Some(Pending));
    assert_eq!(EglFrameStageTime::from_native(-1), Some(Invalid));
    assert_eq!(EglFrameStageTime::from_native(-3), None);
    assert_eq!(
        EglFrameStageTime::from_native(0),
        Some(Known(Duration::ZERO))
    );
    assert_eq!(
        EglFrameStageTime::from_native(i64::MAX),
        Some(Known(Duration::from_nanos(i64::MAX as u64)))
    );
}
