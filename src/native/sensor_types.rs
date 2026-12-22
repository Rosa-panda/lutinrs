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
/// Quality classification reported by the native sensor, not derived
/// from estimated noise, calibration or motion values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionAccuracy {
    NoContact,
    Unreliable,
    Low,
    Medium,
    High,
    Unknown(i8),
}

impl MotionAccuracy {
    pub const fn from_native(value: i8) -> Self {
        match value {
            -1 => Self::NoContact,
            0 => Self::Unreliable,
            1 => Self::Low,
            2 => Self::Medium,
            3 => Self::High,
            other => Self::Unknown(other),
        }
    }

    pub const fn native_code(self) -> i8 {
        match self {
            Self::NoContact => -1,
            Self::Unreliable => 0,
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 3,
            Self::Unknown(value) => value,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionSampleWithAccuracy {
    pub sample: MotionSample,
    pub accuracy: MotionAccuracy,
}
impl Default for MotionSampleWithAccuracy {
    fn default() -> Self {
        Self {
            sample: MotionSample::default(),
            accuracy: MotionAccuracy::Unknown(i8::MIN),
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
/// Internal registration boundary. A driver-local handle is used only
/// for comparison; it is never retained outside the queue or exposed.
#[cfg(any(target_os = "android", test))]
pub(crate) struct SensorEpoch {
    handle: Option<i32>,
    started_nanos: i64,
    previous: Option<i64>,
}

#[cfg(any(target_os = "android", test))]
impl SensorEpoch {
    pub(crate) const fn new(handle: Option<i32>, started_nanos: i64) -> Self {
        Self {
            handle,
            started_nanos,
            previous: None,
        }
    }

    pub(crate) fn accept(&mut self, handle: i32, timestamp: i64, xyz: [f32; 3]) -> bool {
        if self.handle.is_some_and(|expected| expected != handle)
            || timestamp < self.started_nanos
            || self.previous.is_some_and(|previous| timestamp < previous)
            || !xyz.into_iter().all(f32::is_finite)
        {
            return false;
        }
        self.previous = Some(timestamp);
        true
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
    InactiveSensor,
    StreamingOnly,
    Closed,
    TokenExhausted,
    InvalidBatch,
    EpochClockUnavailable(Option<i32>),
    EpochTimestampOverflow,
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
    fn native_accuracy_uses_an_exact_lossless_signed_byte() {
        for code in i8::MIN..=i8::MAX {
            assert_eq!(MotionAccuracy::from_native(code).native_code(), code);
        }
        assert_eq!(MotionAccuracy::from_native(-1), MotionAccuracy::NoContact);
        assert_eq!(MotionAccuracy::from_native(3), MotionAccuracy::High);
        assert_eq!(
            MotionAccuracy::from_native(120),
            MotionAccuracy::Unknown(120)
        );
    }

    #[test]
    fn sensor_epoch_discards_old_foreign_invalid_or_out_of_order_events() {
        let mut epoch = SensorEpoch::new(Some(42), 1_000);
        let value = [0., 9.8, 0.];
        assert!(!epoch.accept(42, 999, value));
        assert!(!epoch.accept(41, 9_000, value));
        assert!(!epoch.accept(42, 9_000, [f32::NAN, 0., 0.]));
        assert!(epoch.accept(42, 1_000, value));
        assert!(epoch.accept(42, 1_300, value));
        assert!(!epoch.accept(42, 1_200, value));
        assert!(epoch.accept(42, 1_300, value));
        let mut restarted = SensorEpoch::new(Some(42), 2_000);
        assert!(!restarted.accept(42, 1_900, value));
        assert!(restarted.accept(42, 2_000, value));
        let mut old_api = SensorEpoch::new(None, 1_000);
        assert!(old_api.accept(77, 1_001, value));
    }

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
