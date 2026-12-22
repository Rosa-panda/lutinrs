//! App motion samples with physical units and monotonic sensor timestamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionSensor {
    Accelerometer,
    Gyroscope,
}
#[cfg(any(target_os = "android", test))]
impl MotionSensor {
    pub(crate) fn raw(self) -> i32 {
        match self {
            Self::Accelerometer => 1,
            Self::Gyroscope => 4,
        }
    }
    pub(crate) fn from_raw(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Accelerometer),
            4 => Some(Self::Gyroscope),
            _ => None,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionSample {
    pub sensor: MotionSensor,
    pub timestamp_nanos: i64,
    /// m/s^2 for accelerometer; radians/s for gyroscope.
    pub xyz: [f32; 3],
}
impl Default for MotionSample {
    fn default() -> Self {
        Self {
            sensor: MotionSensor::Accelerometer,
            timestamp_nanos: 0,
            xyz: [0.; 3],
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorBatch {
    pub samples: usize,
    pub skipped: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorError {
    InvalidPackage,
    Unavailable,
    InvalidPeriod,
    AlreadyEnabled,
    Closed,
    TokenExhausted,
    InvalidBatch,
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for SensorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SensorError {}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_motion_sensor_types() {
        assert_eq!(MotionSensor::from_raw(1), Some(MotionSensor::Accelerometer));
        assert_eq!(MotionSensor::from_raw(4), Some(MotionSensor::Gyroscope));
        assert_eq!(MotionSensor::from_raw(21), None);
        assert_eq!(MotionSensor::Gyroscope.raw(), 4);
    }
}
