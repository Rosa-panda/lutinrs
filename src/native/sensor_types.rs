//! App motion samples with physical units and monotonic sensor timestamps.
use core::time::Duration;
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
/// Sampling and the maximum reporting delay requested of Android.
/// A zero reporting delay means streaming. Registering a batching request
/// does not guarantee hardware FIFO delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionSampling {
    pub period: Duration,
    pub max_report_latency: Duration,
}
impl MotionSampling {
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn native(self) -> Result<(i32, i64), SensorError> {
        if self.period < Duration::from_millis(5) {
            return Err(SensorError::InvalidPeriod);
        }
        // Round the period up to avoid requesting a faster rate. Round
        // the latency down so we do not enlarge the application's bound.
        let extra = u128::from(!self.period.subsec_nanos().is_multiple_of(1_000));
        let period = i32::try_from(self.period.as_micros() + extra)
            .map_err(|_| SensorError::InvalidPeriod)?;
        let latency = i64::try_from(self.max_report_latency.as_micros())
            .map_err(|_| SensorError::InvalidLatency)?;
        Ok((period, latency))
    }
}
/// Public motion sensor timing and FIFO information, without hardware
/// names, serials, or other identifying metadata. Zero FIFO capacity means
/// no hardware batching capacity is advertised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionSensorCapabilities {
    pub minimum_period: Option<Duration>,
    pub fifo_capacity: u32,
    pub fifo_reserved: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorError {
    InvalidPackage,
    Unavailable,
    InvalidPeriod,
    InvalidLatency,
    InvalidFifo,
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
    fn native_timing_checks_rates_and_rounds_without_expanding_latency() {
        let sampling = MotionSampling {
            period: Duration::from_nanos(5_000_001),
            max_report_latency: Duration::from_nanos(13_999),
        };
        assert_eq!(sampling.native().unwrap(), (5001, 13));
        assert_eq!(
            MotionSampling {
                period: Duration::from_nanos(4_999_999),
                ..sampling
            }
            .native(),
            Err(SensorError::InvalidPeriod)
        );
        assert_eq!(
            MotionSampling {
                period: Duration::MAX,
                ..sampling
            }
            .native(),
            Err(SensorError::InvalidPeriod)
        );
        assert_eq!(
            MotionSampling {
                max_report_latency: Duration::MAX,
                ..sampling
            }
            .native(),
            Err(SensorError::InvalidLatency)
        );
    }
    #[test]
    fn only_motion_sensor_types() {
        assert_eq!(MotionSensor::from_raw(1), Some(MotionSensor::Accelerometer));
        assert_eq!(MotionSensor::from_raw(4), Some(MotionSensor::Gyroscope));
        assert_eq!(MotionSensor::from_raw(21), None);
        assert_eq!(MotionSensor::Gyroscope.raw(), 4);
    }
}
