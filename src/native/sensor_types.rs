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
/// The last accepted record per sensor in one bounded read. It is not
/// a synchronized pair or a cache of previous batches.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct LatestMotionBatch {
    pub accelerometer: Option<MotionSampleWithAccuracy>,
    pub gyroscope: Option<MotionSampleWithAccuracy>,
    /// Valid records superseded within this batch.
    pub coalesced: usize,
    /// Native records rejected by the queue's existing validation.
    pub skipped: usize,
}

#[cfg(any(target_os = "android", test))]
impl LatestMotionBatch {
    pub(super) fn accept(&mut self, reading: MotionSampleWithAccuracy) {
        let slot = match reading.sample.sensor {
            MotionSensor::Accelerometer => &mut self.accelerometer,
            MotionSensor::Gyroscope => &mut self.gyroscope,
        };
        self.coalesced += usize::from(slot.replace(reading).is_some());
    }
}

/// Default calibrated magnetic field sensor metadata, without registration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MagneticFieldProperties {
    pub resolution_microtesla: Option<f32>,
    pub minimum_period: Option<Duration>,
    pub reporting_mode: MotionReportingMode,
    pub wake_up_sensor: bool,
}

/// Android's calibrated magnetic vector in device axes, not a heading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MagneticFieldSample {
    pub timestamp_nanos: i64,
    pub xyz_microtesla: [f32; 3],
    pub accuracy: MotionAccuracy,
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn accept_magnetic_field(
    epoch: &mut SensorEpoch, handle: i32, timestamp_nanos: i64, xyz_microtesla: [f32; 3], quality: i8,
) -> Option<MagneticFieldSample> {
    epoch.accept(handle, timestamp_nanos, xyz_microtesla).then_some(MagneticFieldSample {
        timestamp_nanos, xyz_microtesla, accuracy: MotionAccuracy::from_native(quality),
    })
}

#[cfg(test)]
#[test]
fn calibrated_magnetic_values_are_signed_and_keep_android_accuracy() {
    let mut epoch = SensorEpoch::new(Some(7), 100);
    assert_eq!(accept_magnetic_field(&mut epoch, 7, 200, [0.0, f32::NAN, 0.0], 3), None);
    assert_eq!(accept_magnetic_field(&mut epoch, 8, 180, [0.0; 3], 3), None);
    assert_eq!(accept_magnetic_field(&mut epoch, 7, 99, [0.0; 3], 3), None);
    assert_eq!(accept_magnetic_field(&mut epoch, 7, 105, [-12.5, 0.0, 39.25], -1),
        Some(MagneticFieldSample { timestamp_nanos: 105, xyz_microtesla: [-12.5, 0.0, 39.25],
            accuracy: MotionAccuracy::NoContact }));
    assert_eq!(accept_magnetic_field(&mut epoch, 7, 104, [0.0; 3], 3), None);
    assert_eq!(accept_magnetic_field(&mut epoch, 7, 106, [0.0; 3], -64).unwrap().accuracy,
        MotionAccuracy::Unknown(-64));
}

/// Sampling and the maximum reporting delay requested of Android.
/// A zero reporting delay means streaming. Registering a batching request
/// does not guarantee hardware FIFO delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionSampling {
    pub period: Duration,
    pub max_report_latency: Duration,
}
/// Sampling request for native sensors that advertise continuous reporting.
pub type SensorSampling = MotionSampling;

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
/// Select an app-local proximity sensor by its Android wake-up class.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ProximityWakePolicy {
    /// Preserve Android's ordinary default-sensor selection.
    #[default]
    PlatformDefault,
    /// Do not fall back to a non-wake-up sensor when this variant is absent.
    WakeUpOnly,
    /// Do not fall back to a wake-up sensor when this variant is absent.
    NonWakeUpOnly,
}

/// Public proximity metadata. Binary sensors are common; resolution is
/// not a near/far threshold and does not prove active sampling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProximityProperties {
    pub resolution_cm: Option<f32>,
    pub reporting_mode: MotionReportingMode,
    pub wake_up_sensor: bool,
}

/// One app-local on-change sample. Neither distance zero nor another
/// value is interpreted as a screen-power or audio-routing decision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProximitySample {
    /// Nanoseconds in Android's elapsed-realtime/BOOTTIME clock domain.
    pub timestamp_nanos: i64,
    pub distance_cm: f32,
}

/// Passive description of the default ambient-light sensor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbientLightProperties {
    pub resolution_lux: Option<f32>,
    pub reporting_mode: MotionReportingMode,
    pub wake_up_sensor: bool,
}

/// One app-local native illuminance sample. No automatic brightness is applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbientLightSample {
    pub timestamp_nanos: i64,
    pub lux: f32,
}

/// Passive description of the air temperature sensor, not internal device temperature.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbientTemperatureProperties {
    pub resolution_celsius: Option<f32>,
    pub reporting_mode: MotionReportingMode,
    pub wake_up_sensor: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmbientTemperatureSample {
    pub timestamp_nanos: i64,
    pub celsius: f32,
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn accept_ambient_temperature_sample(
    epoch: &mut SensorEpoch, handle: i32, timestamp_nanos: i64, celsius: f32,
) -> Option<AmbientTemperatureSample> {
    (celsius >= -273.15 && epoch.accept(handle, timestamp_nanos, [celsius, 0.0, 0.0]))
        .then_some(AmbientTemperatureSample { timestamp_nanos, celsius })
}

#[cfg(test)]
#[test]
fn ambient_temperature_preserves_negative_celsius_and_rejects_invalid_data() {
    let mut epoch = SensorEpoch::new(Some(8), 100);
    for bad in [-274.0, f32::NAN, f32::INFINITY] {
        assert_eq!(accept_ambient_temperature_sample(&mut epoch, 8, 200, bad), None);
    }
    assert_eq!(accept_ambient_temperature_sample(&mut epoch, 8, 105, -5.5),
        Some(AmbientTemperatureSample { timestamp_nanos: 105, celsius: -5.5 }));
    assert_eq!(accept_ambient_temperature_sample(&mut epoch, 8, 99, 20.0), None);
}

/// Passive description of the default ambient humidity sensor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HumidityProperties {
    pub resolution_percent: Option<f32>,
    pub reporting_mode: MotionReportingMode,
    pub wake_up_sensor: bool,
}

/// A native relative humidity measurement in percent, not a fraction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HumiditySample {
    pub timestamp_nanos: i64,
    pub relative_percent: f32,
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn accept_humidity_sample(
    epoch: &mut SensorEpoch, handle: i32, timestamp_nanos: i64, relative_percent: f32,
) -> Option<HumiditySample> {
    ((0.0..=100.0).contains(&relative_percent)
        && epoch.accept(handle, timestamp_nanos, [relative_percent, 0.0, 0.0]))
        .then_some(HumiditySample { timestamp_nanos, relative_percent })
}

#[cfg(test)]
#[test]
fn humidity_rejects_invalid_data_without_advancing_the_active_epoch() {
    let mut epoch = SensorEpoch::new(Some(11), 100);
    for bad in [-1.0, 101.0, f32::NAN, f32::INFINITY] {
        assert_eq!(accept_humidity_sample(&mut epoch, 11, 200, bad), None);
    }
    assert_eq!(accept_humidity_sample(&mut epoch, 12, 105, 50.0), None);
    assert_eq!(accept_humidity_sample(&mut epoch, 11, 105, 0.0),
        Some(HumiditySample { timestamp_nanos: 105, relative_percent: 0.0 }));
    assert_eq!(accept_humidity_sample(&mut epoch, 11, 106, 100.0),
        Some(HumiditySample { timestamp_nanos: 106, relative_percent: 100.0 }));
}

/// Passive description of the default barometric pressure sensor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressureProperties {
    pub resolution_hpa: Option<f32>,
    pub minimum_period: Option<Duration>,
    pub reporting_mode: MotionReportingMode,
    pub wake_up_sensor: bool,
}

/// One native barometer observation in hPa, not an altitude estimate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressureSample {
    pub timestamp_nanos: i64,
    pub pressure_hpa: f32,
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn accept_pressure_sample(
    epoch: &mut SensorEpoch, handle: i32, timestamp_nanos: i64, pressure_hpa: f32,
) -> Option<PressureSample> {
    (pressure_hpa > 0.0 && epoch.accept(handle, timestamp_nanos, [pressure_hpa, 0.0, 0.0]))
        .then_some(PressureSample { timestamp_nanos, pressure_hpa })
}

#[cfg(test)]
#[test]
fn pressure_accepts_native_hpa_without_advancing_on_invalid_samples() {
    let mut epoch = SensorEpoch::new(Some(11), 100);
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(accept_pressure_sample(&mut epoch, 11, 200, bad), None);
    }
    assert_eq!(accept_pressure_sample(&mut epoch, 12, 105, 1005.5), None);
    assert_eq!(accept_pressure_sample(&mut epoch, 11, 105, 1005.5),
        Some(PressureSample { timestamp_nanos: 105, pressure_hpa: 1005.5 }));
    assert_eq!(accept_pressure_sample(&mut epoch, 11, 104, 998.25), None);
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn accept_ambient_light_sample(
    epoch: &mut SensorEpoch, handle: i32, timestamp_nanos: i64, lux: f32,
) -> Option<AmbientLightSample> {
    (lux >= 0.0 && epoch.accept(handle, timestamp_nanos, [lux, 0.0, 0.0]))
        .then_some(AmbientLightSample { timestamp_nanos, lux })
}

#[cfg(test)]
#[test]
fn ambient_light_rejects_nonfinite_and_foreign_values_without_advancing_epoch() {
    let mut epoch = SensorEpoch::new(Some(11), 100);
    assert_eq!(accept_ambient_light_sample(&mut epoch, 9, 105, 800.0), None);
    assert_eq!(accept_ambient_light_sample(&mut epoch, 11, 99, 0.0), None);
    assert_eq!(accept_ambient_light_sample(&mut epoch, 11, 110, f32::INFINITY), None);
    assert_eq!(accept_ambient_light_sample(&mut epoch, 11, 110, -1.0), None);
    assert_eq!(accept_ambient_light_sample(&mut epoch, 11, 106, 0.0),
        Some(AmbientLightSample { timestamp_nanos: 106, lux: 0.0 }));
    assert_eq!(accept_ambient_light_sample(&mut epoch, 11, 105, 100.0), None);
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn accept_proximity_sample(
    epoch: &mut SensorEpoch,
    handle: i32,
    timestamp_nanos: i64,
    distance_cm: f32,
) -> Option<ProximitySample> {
    // Reject before updating the epoch; a malformed newer sample must not
    // invalidate an otherwise valid subsequent sample.
    (distance_cm >= 0.0 && epoch.accept(handle, timestamp_nanos, [distance_cm, 0.0, 0.0]))
        .then_some(ProximitySample { timestamp_nanos, distance_cm })
}

#[cfg(test)]
#[test]
fn proximity_is_finite_nonnegative_and_follows_its_own_enable_epoch() {
    let mut epoch = SensorEpoch::new(Some(7), 100);
    assert_eq!(accept_proximity_sample(&mut epoch, 8, 110, 1.0), None);
    assert_eq!(accept_proximity_sample(&mut epoch, 7, 99, 1.0), None);
    for malformed in [f32::NAN, f32::INFINITY, -0.5] {
        assert_eq!(accept_proximity_sample(&mut epoch, 7, 999, malformed), None);
    }
    assert_eq!(accept_proximity_sample(&mut epoch, 7, 100, 0.0),
        Some(ProximitySample { timestamp_nanos: 100, distance_cm: 0.0 }));
    assert_eq!(accept_proximity_sample(&mut epoch, 7, 101, 4.25).unwrap().distance_cm, 4.25);
    assert_eq!(accept_proximity_sample(&mut epoch, 7, 100, 0.0), None);
}

/// Internal registration boundary. A driver-local handle is used only
/// for comparison; it is never retained outside the queue or exposed.
#[cfg(any(target_os = "android", test))]
pub(crate) struct SensorEpoch {
    handle: Option<i32>,
    started_nanos: i64,
    previous: Option<i64>,
    /// On-change sensors may begin with the platform's cached last reading.
    initial_cached: bool,
}

#[cfg(any(target_os = "android", test))]
impl SensorEpoch {
    pub(crate) const fn new(handle: Option<i32>, started_nanos: i64) -> Self {
        Self {
            handle,
            started_nanos,
            previous: None,
            initial_cached: false,
        }
    }

    /// Epoch for an on-change sensor (light, proximity, humidity, ambient
    /// temperature). When another client already has such a sensor active,
    /// SensorService delivers its cached last event to a new connection
    /// with the original, pre-enable timestamp, and the HAL sends nothing
    /// new until the value changes. Rejecting that event would leave the
    /// app without any current value. Events before the start are accepted
    /// only until the first event at or after the start; ordering is still
    /// enforced, so later stale events are dropped. The owning queue drains
    /// its own leftovers before enabling, so a pre-start event can only be
    /// the platform's cached reading.
    pub(crate) const fn on_change(handle: Option<i32>, started_nanos: i64) -> Self {
        Self {
            handle,
            started_nanos,
            previous: None,
            initial_cached: true,
        }
    }

    pub(crate) fn accept(&mut self, handle: i32, timestamp: i64, xyz: [f32; 3]) -> bool {
        if self.handle.is_some_and(|expected| expected != handle)
            || (timestamp < self.started_nanos && !self.initial_cached)
            || self.previous.is_some_and(|previous| timestamp < previous)
            || !xyz.into_iter().all(f32::is_finite)
        {
            return false;
        }
        self.previous = Some(timestamp);
        true
    }
}

/// Native reporting mode, not an active subscription or measured cadence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionReportingMode {
    Unavailable,
    Continuous,
    OnChange,
    OneShot,
    SpecialTrigger,
    Other(i32),
}
impl From<i32> for MotionReportingMode {
    fn from(raw: i32) -> Self {
        match raw {
            -1 => Self::Unavailable,
            0 => Self::Continuous,
            1 => Self::OnChange,
            2 => Self::OneShot,
            3 => Self::SpecialTrigger,
            code => Self::Other(code),
        }
    }
}

/// Highest direct-channel rate class advertised by Android, not actual Hz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionDirectRate {
    Unsupported,
    Normal,
    Fast,
    VeryFast,
    Other(i32),
}
impl From<i32> for MotionDirectRate {
    fn from(raw: i32) -> Self {
        match raw {
            0 => Self::Unsupported,
            1 => Self::Normal,
            2 => Self::Fast,
            3 => Self::VeryFast,
            code => Self::Other(code),
        }
    }
}

/// Static, nonidentifying metadata from the app-selected motion sensor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionSensorProperties {
    /// Positive platform resolution in the sensor's native unit, if reported.
    /// This is not sample accuracy.
    pub resolution: Option<f32>,
    pub reporting_mode: MotionReportingMode,
    /// An advertised property, never a request to wake a device.
    pub wake_up_sensor: bool,
    pub highest_direct_rate: MotionDirectRate,
    pub shared_memory_direct_channel: bool,
    pub hardware_buffer_direct_channel: bool,
}
impl MotionSensorProperties {
    #[cfg(any(target_os = "android", test))]
    pub(super) fn from_native(
        resolution: f32,
        reporting_mode: i32,
        wake_up_sensor: bool,
        highest_direct_rate: i32,
        shared_memory: bool,
        hardware_buffer: bool,
    ) -> Self {
        Self {
            resolution: (resolution.is_finite() && resolution > 0.0).then_some(resolution),
            reporting_mode: reporting_mode.into(),
            wake_up_sensor,
            highest_direct_rate: highest_direct_rate.into(),
            shared_memory_direct_channel: shared_memory,
            hardware_buffer_direct_channel: hardware_buffer,
        }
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
#[non_exhaustive]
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
    DeviceUnsupported { requires: &'static str },
    Native { operation: &'static str, code: i32 },
}
impl core::fmt::Display for SensorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidPackage => f.write_str("The app package name contains a NUL byte; pass the package name from the app's own Context"),
            Self::Unavailable => f.write_str("This device has no such sensor, or Android refused a sensor queue; run without this sensor"),
            Self::InvalidPeriod => f.write_str("Pass a sampling period of at least 5 ms that fits in i32 microseconds"),
            Self::InvalidLatency => f.write_str("Pass a max report latency that fits in i64 microseconds"),
            Self::InvalidFifo => f.write_str("The sensor reported a malformed FIFO size; treat batching as unsupported for this sensor"),
            Self::AlreadyEnabled => f.write_str("This sensor is already enabled on this queue; disable it before enabling it again"),
            Self::InactiveSensor => f.write_str("Enable the sensor before reading from it"),
            Self::StreamingOnly => f.write_str("This call needs a continuous sensor with zero report latency; enable it without batching"),
            Self::Closed => f.write_str("This sensor queue was closed; open a new one"),
            Self::TokenExhausted => f.write_str("The looper used up its fd tokens; remove unused registrations or use a new looper"),
            Self::InvalidBatch => f.write_str("Android returned more sensor events than the buffer holds; drop this batch and read again"),
            Self::EpochClockUnavailable(Some(code)) => write!(f, "Reading CLOCK_BOOTTIME failed (errno {code}); retry enabling the sensor"),
            Self::EpochClockUnavailable(None) => f.write_str("Reading CLOCK_BOOTTIME failed; retry enabling the sensor"),
            Self::EpochTimestampOverflow => f.write_str("The boot clock does not fit in i64 nanoseconds; restart the device"),
            Self::DeviceUnsupported { requires } => write!(f, "This device lacks {requires}; every Android 15 device has it, so report this device as unsupported"),
            Self::Native { operation, code } => write!(f, "{operation} failed with code {code}; disable and re-enable the sensor"),
        }
    }
}
impl std::error::Error for SensorError {}
#[cfg(any(target_os = "android", test))]
/// Reads stale events until the queue is empty. In Android 15 a read takes
/// what is left of the last socket packet, or reads one new packet, and drops
/// SENSOR_TYPE_ADDITIONAL_INFO events afterwards. So a positive read, even a
/// short one, says nothing about what is left, and 0 means either "socket
/// empty" or "a packet of only additional info". Callers read with room for
/// a whole packet ([`DRAIN_BATCH`] events) so nothing stays buffered, and only
/// a 0 read with nothing on the socket counts as empty. `has_events` is
/// `ASensorEventQueue_hasEvents`: 1 means data is waiting. Android 15 returns
/// -1, not 0, for an idle socket (it returns -1 whenever `revents` is not
/// exactly POLLIN, including 0), so both 0 and -1 mean nothing to read; a
/// hung-up socket also reads -1 and cannot deliver stale events either. Any
/// other negative value is `-errno` from poll. Reaching the bound is an
/// error, never taken as empty.
pub(crate) fn drain_until_empty(
    mut read: impl FnMut() -> isize, mut has_events: impl FnMut() -> i32,
) -> Result<(), SensorError> {
    const DRAIN_READS: usize = 64;
    for _ in 0..DRAIN_READS {
        match read() {
            0 => match has_events() {
                0 | -1 => return Ok(()),
                1 => {}
                code => return Err(SensorError::Native { operation: "ASensorEventQueue_hasEvents", code }),
            },
            n if n < 0 => {
                return Err(SensorError::Native { operation: "ASensorEventQueue_getEvents", code: n as i32 })
            }
            _ => {}
        }
    }
    // EBUSY: the disabled queue kept delivering.
    Err(SensorError::Native { operation: "drain stale ASensorEventQueue events", code: -16 })
}
/// Android's SensorEventQueue receive buffer, MAX_RECEIVE_BUFFER_EVENT_COUNT:
/// one read of this many events takes everything a packet left buffered.
#[cfg(target_os = "android")]
pub(crate) const DRAIN_BATCH: usize = 256;
#[cfg(any(target_os = "android", test))]
pub(super) fn motion_metadata_source<T>(
    active: Option<T>, platform_default: impl FnOnce() -> Option<T>,
) -> Option<T> {
    active.or_else(platform_default)
}

#[cfg(test)]
mod tests {
    #[test]
    fn draining_stops_only_at_an_empty_read() {
        use super::drain_until_empty;
        // Two short packets, then an empty socket: all three reads happen.
        let mut reads = vec![0, 1, 1].into_iter().rev();
        let mut calls = 0;
        assert!(drain_until_empty(|| { calls += 1; reads.next().unwrap() }, || -1).is_ok());
        assert_eq!(calls, 3, "a short read is not an empty queue");
        // Android 15 reports an idle socket as -1; 0 is accepted too.
        assert!(drain_until_empty(|| 0, || 0).is_ok());
        // A packet of only additional info reads as 0 while more packets wait.
        let mut reads = vec![0, 2, 0].into_iter().rev();
        let mut socket = vec![-1, 1].into_iter().rev();
        let mut calls = 0;
        assert!(drain_until_empty(|| { calls += 1; reads.next().unwrap() }, || socket.next().unwrap()).is_ok());
        assert_eq!(calls, 3, "a filtered packet is not an empty queue");
        // Errors from either call are reported.
        assert!(matches!(drain_until_empty(|| -22, || 0), Err(SensorError::Native { code: -22, .. })));
        assert!(matches!(
            drain_until_empty(|| 0, || -4),
            Err(SensorError::Native { operation: "ASensorEventQueue_hasEvents", code: -4 })
        ));
        // A queue that never empties is an error, not success.
        assert!(matches!(drain_until_empty(|| 32, || 1), Err(SensorError::Native { code: -16, .. })));
        assert!(matches!(drain_until_empty(|| 0, || 1), Err(SensorError::Native { code: -16, .. })));
    }

    use super::*;

    #[test]
    fn motion_metadata_uses_registered_variant_without_probing_idle_default() {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        struct Metadata { wake: bool, fifo: u32, period_us: u32 }
        let registered = Metadata { wake: true, fifo: 12, period_us: 35000 };
        let default = Metadata { wake: false, fifo: 32, period_us: 5000 };
        let selected = motion_metadata_source(Some(registered), || {
            panic!("active metadata must not consult the default sensor")
        });
        assert_eq!(selected, Some(registered));
        assert_eq!(motion_metadata_source(None, || Some(default)), Some(default));
        assert_eq!(motion_metadata_source::<Metadata>(None, || None), None);
    }

    #[test]
    fn coalesces_each_enabled_kind_without_changing_its_accuracy() {
        let sample = |sensor, timestamp_nanos, accuracy| MotionSampleWithAccuracy {
            sample: MotionSample { sensor, timestamp_nanos, xyz: [0.0, 1.0, 2.0] },
            accuracy,
        };
        let accel = sample(MotionSensor::Accelerometer, 3, MotionAccuracy::Medium);
        let gyro = sample(MotionSensor::Gyroscope, 2, MotionAccuracy::Low);
        let mut batch = LatestMotionBatch::default();
        batch.accept(sample(MotionSensor::Accelerometer, 1, MotionAccuracy::Low));
        batch.accept(gyro);
        batch.accept(accel);
        assert_eq!(batch.accelerometer, Some(accel));
        assert_eq!(batch.gyroscope, Some(gyro));
        assert_eq!((batch.coalesced, batch.skipped), (1, 0));
        assert_eq!(LatestMotionBatch::default().accelerometer, None);
    }

    #[test]
    fn static_sensor_metadata_does_not_invent_rate_or_resolution() {
        for invalid in [f32::NAN, f32::INFINITY, 0.0, -1.0] {
            let properties =
                MotionSensorProperties::from_native(invalid, -1, false, 0, false, false);
            assert_eq!(properties.resolution, None);
            assert_eq!(properties.reporting_mode, MotionReportingMode::Unavailable);
            assert_eq!(
                properties.highest_direct_rate,
                MotionDirectRate::Unsupported
            );
        }
        let properties = MotionSensorProperties::from_native(0.25, 17, true, 4, true, false);
        assert_eq!(properties.resolution, Some(0.25));
        assert_eq!(properties.reporting_mode, MotionReportingMode::Other(17));
        assert_eq!(properties.highest_direct_rate, MotionDirectRate::Other(4));
        assert!(properties.shared_memory_direct_channel);
        assert!(!properties.hardware_buffer_direct_channel);
    }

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
    fn on_change_epoch_keeps_the_cached_initial_reading_only() {
        let value = [3.0, 0., 0.];
        let mut epoch = SensorEpoch::on_change(Some(5), 1_000);
        assert!(!epoch.accept(6, 400, value));
        assert!(!epoch.accept(5, 400, [f32::INFINITY, 0., 0.]));
        // Cached last reading, stamped before this enable.
        assert!(epoch.accept(5, 400, value));
        assert!(!epoch.accept(5, 300, value));
        assert!(epoch.accept(5, 1_200, value));
        // Once a live event arrived, older ones are stale again.
        assert!(!epoch.accept(5, 900, value));
        assert!(epoch.accept(5, 1_200, value));
        let mut live_first = SensorEpoch::on_change(Some(5), 1_000);
        assert!(live_first.accept(5, 1_000, value));
        assert!(!live_first.accept(5, 999, value));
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
