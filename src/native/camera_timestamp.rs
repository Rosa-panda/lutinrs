//! The clock a camera stamps frames with. Kept apart from the camera metadata
//! reader so `NativeClockCorrelation` works without the `camera` feature.
/// Timestamp domain advertised for this camera's SENSOR_TIMESTAMP metadata.
/// Not an actual timestamp, offset measurement, or proof of frame delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraTimestampSource {
    /// Camera-local monotonic timestamps; do not assume a shared clock.
    CameraLocal,
    /// Android elapsedRealtimeNanos domain, i.e. CLOCK_BOOTTIME.
    BootTime,
    Unrecognized(u8),
}
impl CameraTimestampSource {
    #[cfg_attr(not(feature = "camera"), allow(dead_code))]
    pub(super) fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::CameraLocal,
            1 => Self::BootTime,
            other => Self::Unrecognized(other),
        }
    }
}
