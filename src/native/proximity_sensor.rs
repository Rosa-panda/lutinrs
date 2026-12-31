//! App-owned single-sensor NDK Looper queues.
use super::{
    addr_of, get_handle_api, status, AppMotionSensors, ASensorEventQueue_disableSensor,
    ASensorEventQueue_enableSensor, ASensorEventQueue_getEvents, ASensorEventQueue_hasEvents, ASensorEventQueue_registerSensor, ASensorEventQueue_setEventRate,
    ASensorManager_destroyEventQueue, ASensor_getMinDelay,
    ASensorManager_getDefaultSensor, ASensorManager_getDefaultSensorEx, ASensor_getReportingMode,
    ASensor_getResolution,
    ASensor_isWakeUpSensor, Duration, FdToken, LoopError, Manager, MaybeUninit, NativeLooper,
    NonNull, PollOutcome, Queue, RawEvent, Sensor, SensorBatch, SensorEpoch, SensorError, TimerClock,
};
use crate::native::sensor_types::{accept_ambient_light_sample, drain_until_empty, DRAIN_BATCH, accept_ambient_temperature_sample, accept_humidity_sample, accept_magnetic_field, accept_pressure_sample, accept_proximity_sample};
use crate::native::{AmbientLightProperties, AmbientLightSample, AmbientTemperatureProperties, AmbientTemperatureSample, HumidityProperties, HumiditySample, MagneticFieldProperties, MagneticFieldSample, MotionReportingMode, PressureProperties, PressureSample, ProximityProperties, ProximitySample, ProximityWakePolicy, SensorSampling};

const MAGNETIC_FIELD: i32 = 2;
const LIGHT: i32 = 5;
const PRESSURE: i32 = 6;
const HUMIDITY: i32 = 12;
const AMBIENT_TEMPERATURE: i32 = 13;
const PROXIMITY: i32 = 8;
const MAX_READ: usize = 32;

fn select_sensor(manager: NonNull<Manager>, kind: i32, policy: ProximityWakePolicy) -> Option<NonNull<Sensor>> {
    // SAFETY: system-owned manager and a supported public scalar sensor type,
    // public API 21+ exact wake-up selection, with no fallback.
    let sensor = unsafe {
        match policy {
            ProximityWakePolicy::PlatformDefault => ASensorManager_getDefaultSensor(manager.as_ptr(), kind),
            ProximityWakePolicy::WakeUpOnly => ASensorManager_getDefaultSensorEx(manager.as_ptr(), kind, true),
            ProximityWakePolicy::NonWakeUpOnly => ASensorManager_getDefaultSensorEx(manager.as_ptr(), kind, false),
        }
    };
    NonNull::new(sensor.cast_mut())
}

impl AppMotionSensors {
    /// Inspect the app's default calibrated magnetic sensor without enabling it.
    pub fn magnetic_field_properties(&self) -> Result<Option<MagneticFieldProperties>, SensorError> {
        let Some(sensor) = select_sensor(self.app_manager()?, MAGNETIC_FIELD, ProximityWakePolicy::PlatformDefault)
            else { return Ok(None) };
        // SAFETY: this is a live system-owned sensor from the app's manager.
        let (resolution, minimum, mode, wake) = unsafe {
            (ASensor_getResolution(sensor.as_ptr()), ASensor_getMinDelay(sensor.as_ptr()),
             ASensor_getReportingMode(sensor.as_ptr()), ASensor_isWakeUpSensor(sensor.as_ptr()))
        };
        Ok(Some(MagneticFieldProperties {
            resolution_microtesla: (resolution.is_finite() && resolution > 0.0).then_some(resolution),
            minimum_period: (minimum > 0).then(|| Duration::from_micros(minimum as u64)),
            reporting_mode: MotionReportingMode::from(mode),
            wake_up_sensor: wake,
        }))
    }

    /// Open an empty queue on the caller's Looper; start sampling explicitly.
    pub fn open_magnetic_field<'owner>(
        &self, owner: &'owner mut NativeLooper,
    ) -> Result<MagneticFieldSensorQueue<'owner>, SensorError> {
        Ok(MagneticFieldSensorQueue(SingleSensorQueue::new(self, owner, MAGNETIC_FIELD)?))
    }

    /// Inspect the app's default proximity sensor without enabling or reading it.
    pub fn proximity_properties(&self) -> Result<Option<ProximityProperties>, SensorError> {
        self.proximity_properties_for(ProximityWakePolicy::PlatformDefault)
    }

    /// Inspect the exact Android wake-up class without enabling either sensor.
    /// Returns None if the requested class is not present on this device.
    pub fn proximity_properties_for(
        &self,
        policy: ProximityWakePolicy,
    ) -> Result<Option<ProximityProperties>, SensorError> {
        let Some(sensor) = select_sensor(self.app_manager()?, PROXIMITY, policy) else { return Ok(None) };
        let sensor = sensor.as_ptr();
        // SAFETY: the live app manager owns the borrowed default sensor.
        let (resolution, reporting, wake) = unsafe {
            (ASensor_getResolution(sensor), ASensor_getReportingMode(sensor), ASensor_isWakeUpSensor(sensor))
        };
        Ok(Some(ProximityProperties {
            resolution_cm: (resolution.is_finite() && resolution > 0.0).then_some(resolution),
            reporting_mode: MotionReportingMode::from(reporting),
            wake_up_sensor: wake,
        }))
    }

    /// Create a separate empty queue, so motion reads cannot consume
    /// proximity samples. Start and stop explicitly with the foreground
    /// feature; this method does not enable the sensor or hold a wake lock.
    pub fn open_proximity<'owner>(
        &self,
        owner: &'owner mut NativeLooper,
    ) -> Result<ProximitySensorQueue<'owner>, SensorError> {
        Ok(ProximitySensorQueue(SingleSensorQueue::new(self, owner, PROXIMITY)?))
    }

    /// Inspect the platform's default ambient-light sensor without sampling it.
    pub fn ambient_light_properties(&self) -> Result<Option<AmbientLightProperties>, SensorError> {
        let Some(sensor) = select_sensor(self.app_manager()?, LIGHT, ProximityWakePolicy::PlatformDefault) else {
            return Ok(None);
        };
        // SAFETY: system-owned sensor selected from the app's live manager.
        let (resolution, reporting, wake) = unsafe {
            (ASensor_getResolution(sensor.as_ptr()), ASensor_getReportingMode(sensor.as_ptr()),
             ASensor_isWakeUpSensor(sensor.as_ptr()))
        };
        Ok(Some(AmbientLightProperties {
            resolution_lux: (resolution.is_finite() && resolution > 0.0).then_some(resolution),
            reporting_mode: MotionReportingMode::from(reporting),
            wake_up_sensor: wake,
        }))
    }

    /// Open a separate empty Looper queue. The caller controls enable,
    /// disable, and close; no brightness or Android setting is changed.
    pub fn open_ambient_light<'owner>(
        &self, owner: &'owner mut NativeLooper,
    ) -> Result<AmbientLightSensorQueue<'owner>, SensorError> {
        Ok(AmbientLightSensorQueue(SingleSensorQueue::new(self, owner, LIGHT)?))
    }

    /// Inspect the default pressure sensor without enabling or sampling it.
    pub fn pressure_properties(&self) -> Result<Option<PressureProperties>, SensorError> {
        let Some(sensor) = select_sensor(self.app_manager()?, PRESSURE, ProximityWakePolicy::PlatformDefault) else {
            return Ok(None);
        };
        // SAFETY: system-owned sensor selected from the app's live manager.
        let (resolution, reporting, wake) = unsafe {
            (ASensor_getResolution(sensor.as_ptr()), ASensor_getReportingMode(sensor.as_ptr()),
             ASensor_isWakeUpSensor(sensor.as_ptr()))
        };
        // SAFETY: the same live system-owned default barometer.
        let minimum_us = unsafe { ASensor_getMinDelay(sensor.as_ptr()) };
        Ok(Some(PressureProperties {
            resolution_hpa: (resolution.is_finite() && resolution > 0.0).then_some(resolution),
            minimum_period: (minimum_us > 0).then(|| Duration::from_micros(minimum_us as u64)),
            reporting_mode: MotionReportingMode::from(reporting),
            wake_up_sensor: wake,
        }))
    }

    /// Open an empty app-owned barometer queue on the supplied Looper.
    pub fn open_pressure<'owner>(
        &self, owner: &'owner mut NativeLooper,
    ) -> Result<PressureSensorQueue<'owner>, SensorError> {
        Ok(PressureSensorQueue(SingleSensorQueue::new(self, owner, PRESSURE)?, None))
    }

    /// Inspect the default relative humidity sensor without enabling it.
    pub fn humidity_properties(&self) -> Result<Option<HumidityProperties>, SensorError> {
        let Some(sensor) = select_sensor(self.app_manager()?, HUMIDITY, ProximityWakePolicy::PlatformDefault) else {
            return Ok(None);
        };
        // SAFETY: system-owned sensor selected from the app's live manager.
        let (resolution, reporting, wake) = unsafe {
            (ASensor_getResolution(sensor.as_ptr()), ASensor_getReportingMode(sensor.as_ptr()),
             ASensor_isWakeUpSensor(sensor.as_ptr()))
        };
        Ok(Some(HumidityProperties {
            resolution_percent: (resolution.is_finite() && resolution > 0.0).then_some(resolution),
            reporting_mode: MotionReportingMode::from(reporting),
            wake_up_sensor: wake,
        }))
    }

    /// Open an empty humidity queue tied to the calling worker's Looper.
    pub fn open_humidity<'owner>(
        &self, owner: &'owner mut NativeLooper,
    ) -> Result<HumiditySensorQueue<'owner>, SensorError> {
        Ok(HumiditySensorQueue(SingleSensorQueue::new(self, owner, HUMIDITY)?))
    }

    /// Inspect an ambient sensor; do not fall back to a legacy, battery
    /// or CPU temperature source if it is absent.
    pub fn ambient_temperature_properties(&self) -> Result<Option<AmbientTemperatureProperties>, SensorError> {
        let Some(sensor) = select_sensor(self.app_manager()?, AMBIENT_TEMPERATURE, ProximityWakePolicy::PlatformDefault) else {
            return Ok(None);
        };
        // SAFETY: system-owned sensor selected from the app's live manager.
        let (resolution, reporting, wake) = unsafe {
            (ASensor_getResolution(sensor.as_ptr()), ASensor_getReportingMode(sensor.as_ptr()),
             ASensor_isWakeUpSensor(sensor.as_ptr()))
        };
        Ok(Some(AmbientTemperatureProperties {
            resolution_celsius: (resolution.is_finite() && resolution > 0.0).then_some(resolution),
            reporting_mode: MotionReportingMode::from(reporting),
            wake_up_sensor: wake,
        }))
    }

    /// Open an empty app-owned ambient temperature queue.
    pub fn open_ambient_temperature<'owner>(
        &self, owner: &'owner mut NativeLooper,
    ) -> Result<AmbientTemperatureSensorQueue<'owner>, SensorError> {
        Ok(AmbientTemperatureSensorQueue(SingleSensorQueue::new(self, owner, AMBIENT_TEMPERATURE)?))
    }
}

/// App-owned proximity queue tied to its native worker's Looper. Users
/// decide how to interpret distance; the bridge makes no audio or UI change.
pub struct ProximitySensorQueue<'owner>(SingleSensorQueue<'owner>);

impl ProximitySensorQueue<'_> {
    pub fn token(&self) -> FdToken { self.0.token() }
    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.0.poll_once(timeout)
    }
    pub fn enable(&mut self) -> Result<(), SensorError> {
        self.enable_with_wake_policy(ProximityWakePolicy::PlatformDefault)
    }
    /// Enable the exact requested wake class without substitution.
    pub fn enable_with_wake_policy(&mut self, policy: ProximityWakePolicy) -> Result<(), SensorError> {
        self.0.enable(policy)
    }
    pub fn disable(&mut self) -> Result<bool, SensorError> { self.0.disable() }
    /// On-change sensors: the first sample after `enable` may be stamped
    /// before the enable. It is the platform's cached last value, delivered
    /// when another client already had the sensor active.
    pub fn read(&mut self, output: &mut [ProximitySample]) -> Result<SensorBatch, SensorError> {
        self.0.read(output, accept_proximity_sample)
    }
    pub fn close(&mut self) -> Result<(), SensorError> { self.0.close() }
}

/// App-owned default ambient-light queue, confined to the Looper worker.
pub struct AmbientLightSensorQueue<'owner>(SingleSensorQueue<'owner>);

impl AmbientLightSensorQueue<'_> {
    pub fn token(&self) -> FdToken { self.0.token() }
    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.0.poll_once(timeout)
    }
    /// Enable Android's ordinary reporting without changing its sample rate.
    pub fn enable(&mut self) -> Result<(), SensorError> {
        self.0.enable(ProximityWakePolicy::PlatformDefault)
    }
    pub fn disable(&mut self) -> Result<bool, SensorError> { self.0.disable() }
    /// Read up to 32 events, ignoring malformed, stale or unrelated events.
    /// Caller storage after the returned sample count is unchanged.
    /// On-change sensors: the first sample after `enable` may be stamped
    /// before the enable. It is the platform's cached last value, delivered
    /// when another client already had the sensor active.
    pub fn read(&mut self, output: &mut [AmbientLightSample]) -> Result<SensorBatch, SensorError> {
        self.0.read(output, accept_ambient_light_sample)
    }
    pub fn close(&mut self) -> Result<(), SensorError> { self.0.close() }
}

/// Default barometric pressure sensor on a separate app-local native queue.
pub struct PressureSensorQueue<'owner>(SingleSensorQueue<'owner>, Option<SensorSampling>);

impl PressureSensorQueue<'_> {
    pub fn token(&self) -> FdToken { self.0.token() }
    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.0.poll_once(timeout)
    }
    /// Start default reporting without changing the sensor's rate.
    pub fn enable(&mut self) -> Result<(), SensorError> {
        self.0.enable(ProximityWakePolicy::PlatformDefault)?;
        self.1 = None;
        Ok(())
    }
    /// Request timing only on a continuously reporting barometer. The
    /// return is the rounded/clamped native request Android accepted,
    /// not a measurement of delivery cadence or hardware batching.
    pub fn enable_with_timing(&mut self, requested: SensorSampling) -> Result<SensorSampling, SensorError> {
        let submitted = self.0.enable_continuous(requested)?;
        self.1 = Some(submitted);
        Ok(submitted)
    }

    /// Last explicit submitted request while the queue is enabled.
    /// Default delivery has no recorded period. This is not a measured value.
    pub fn sampling_request(&self) -> Option<SensorSampling> {
        self.0.enabled.as_ref()?;
        self.1
    }

    /// Update a previously explicit, unbatched request in place. Never
    /// silently changes batching or the enable epoch. Return the submitted
    /// period after microsecond rounding and the device's lower bound.
    pub fn set_streaming_period(&mut self, requested: Duration) -> Result<Duration, SensorError> {
        let queue = self.0.pointer()?;
        let (sensor, _) = self.0.enabled.as_ref().ok_or(SensorError::InactiveSensor)?;
        let current = self.1.filter(|t| t.max_report_latency.is_zero()).ok_or(SensorError::StreamingOnly)?;
        let (period, _) = SensorSampling {
            period: requested,
            max_report_latency: Duration::ZERO,
        }.native()?;
        // SAFETY: this is the same live continuous sensor already registered.
        let minimum = unsafe { ASensor_getMinDelay(sensor.as_ptr()) };
        let period = period.max(minimum);
        // SAFETY: native validated duration and the existing enabled sensor/queue.
        status("ASensorEventQueue_setEventRate", unsafe {
            ASensorEventQueue_setEventRate(queue.as_ptr(), sensor.as_ptr(), period)
        })?;
        let period = Duration::from_micros(period as u64);
        self.1 = Some(SensorSampling { period, ..current });
        Ok(period)
    }
    pub fn disable(&mut self) -> Result<bool, SensorError> {
        let result = self.0.disable()?;
        self.1 = None;
        Ok(result)
    }
    /// Read up to 32 native events. Skips malformed/stale events and
    /// preserves caller output beyond the returned sample count.
    pub fn read(&mut self, output: &mut [PressureSample]) -> Result<SensorBatch, SensorError> {
        self.0.read(output, accept_pressure_sample)
    }
    pub fn close(&mut self) -> Result<(), SensorError> { self.0.close() }
}

/// Calibrated three-axis magnetic field from this app's own native queue.
pub struct MagneticFieldSensorQueue<'owner>(SingleSensorQueue<'owner>);

impl MagneticFieldSensorQueue<'_> {
    pub fn token(&self) -> FdToken { self.0.token() }

    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.0.poll_once(timeout)
    }

    /// Request an explicit reporting period and optional batching. The
    /// receipt is the submitted timing, not measured cadence.
    pub fn enable_with_timing(&mut self, requested: SensorSampling) -> Result<SensorSampling, SensorError> {
        self.0.enable_continuous(requested)
    }

    pub fn disable(&mut self) -> Result<bool, SensorError> { self.0.disable() }

    /// Consume up to 32 events without allocating or reading union padding.
    /// Only initialized valid samples overwrite the start of output.
    pub fn read(&mut self, output: &mut [MagneticFieldSample]) -> Result<SensorBatch, SensorError> {
        self.0.read_decoded(output, |epoch, handle, timestamp, event| {
            // SAFETY: bounded initialized record of the exact magnetic kind
            // has the NDK ASensorVector layout. Read only XYZ and signed status.
            let (xyz, quality) = unsafe {
                (addr_of!((*event).data.motion.xyz).read(), addr_of!((*event).data.motion.quality).read())
            };
            accept_magnetic_field(epoch, handle, timestamp, xyz, quality)
        })
    }

    pub fn close(&mut self) -> Result<(), SensorError> { self.0.close() }
}

/// Default relative humidity sensor on a separate app-local native queue.
pub struct HumiditySensorQueue<'owner>(SingleSensorQueue<'owner>);

impl HumiditySensorQueue<'_> {
    pub fn token(&self) -> FdToken { self.0.token() }
    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.0.poll_once(timeout)
    }
    pub fn enable(&mut self) -> Result<(), SensorError> {
        self.0.enable(ProximityWakePolicy::PlatformDefault)
    }
    pub fn disable(&mut self) -> Result<bool, SensorError> { self.0.disable() }
    /// Read valid percent values without clamping or writing unused output.
    /// On-change sensors: the first sample after `enable` may be stamped
    /// before the enable. It is the platform's cached last value, delivered
    /// when another client already had the sensor active.
    pub fn read(&mut self, output: &mut [HumiditySample]) -> Result<SensorBatch, SensorError> {
        self.0.read(output, accept_humidity_sample)
    }
    pub fn close(&mut self) -> Result<(), SensorError> { self.0.close() }
}

/// Ambient air temperature on the calling worker's app-local queue.
pub struct AmbientTemperatureSensorQueue<'owner>(SingleSensorQueue<'owner>);

impl AmbientTemperatureSensorQueue<'_> {
    pub fn token(&self) -> FdToken { self.0.token() }
    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.0.poll_once(timeout)
    }
    pub fn enable(&mut self) -> Result<(), SensorError> {
        self.0.enable(ProximityWakePolicy::PlatformDefault)
    }
    pub fn disable(&mut self) -> Result<bool, SensorError> { self.0.disable() }
    /// Read ambient Celsius values; valid values below zero are retained.
    /// On-change sensors: the first sample after `enable` may be stamped
    /// before the enable. It is the platform's cached last value, delivered
    /// when another client already had the sensor active.
    pub fn read(&mut self, output: &mut [AmbientTemperatureSample]) -> Result<SensorBatch, SensorError> {
        self.0.read(output, accept_ambient_temperature_sample)
    }
    pub fn close(&mut self) -> Result<(), SensorError> { self.0.close() }
}

struct SingleSensorQueue<'owner> {
    kind: i32,
    manager: NonNull<Manager>,
    queue: Option<NonNull<Queue>>,
    owner: &'owner mut NativeLooper,
    token: FdToken,
    enabled: Option<(NonNull<Sensor>, SensorEpoch)>,
}

impl<'owner> SingleSensorQueue<'owner> {
    fn new(sensors: &AppMotionSensors, owner: &'owner mut NativeLooper, kind: i32) -> Result<Self, SensorError> {
        let (manager, queue, token) = sensors.open_raw_queue(owner)?;
        Ok(Self { kind, manager, queue: Some(queue), owner, token, enabled: None })
    }

    fn pointer(&self) -> Result<NonNull<Queue>, SensorError> {
        self.queue.ok_or(SensorError::Closed)
    }

    pub fn token(&self) -> FdToken { self.token }

    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.owner.poll_once(timeout)
    }

    fn enable(&mut self, policy: ProximityWakePolicy) -> Result<(), SensorError> {
        self.register(policy, |queue, sensor| {
            // SAFETY: exact NDK queue and borrowed sensor on the owning worker.
            status("ASensorEventQueue_enableSensor", unsafe {
                ASensorEventQueue_enableSensor(queue.as_ptr(), sensor.as_ptr())
            })
        })
    }

    fn enable_continuous(&mut self, requested: SensorSampling) -> Result<SensorSampling, SensorError> {
        let (period, latency) = requested.native()?;
        self.register(ProximityWakePolicy::PlatformDefault, |queue, sensor| {
            // SAFETY: same selected live sensor; no new queue is bound.
            let (mode, minimum) = unsafe {
                (ASensor_getReportingMode(sensor.as_ptr()), ASensor_getMinDelay(sensor.as_ptr()))
            };
            if MotionReportingMode::from(mode) != MotionReportingMode::Continuous {
                return Err(SensorError::StreamingOnly);
            }
            let period = period.max(minimum);
            // SAFETY: exact NDK endpoints and checked signed timing widths.
            status("ASensorEventQueue_registerSensor", unsafe {
                ASensorEventQueue_registerSensor(queue.as_ptr(), sensor.as_ptr(), period, latency)
            })?;
            Ok(SensorSampling {
                period: Duration::from_micros(period as u64),
                max_report_latency: Duration::from_micros(latency as u64),
            })
        })
    }

    fn register<R>(
        &mut self, policy: ProximityWakePolicy,
        apply: impl FnOnce(NonNull<Queue>, NonNull<Sensor>) -> Result<R, SensorError>,
    ) -> Result<R, SensorError> {
        let queue = self.pointer()?;
        if self.enabled.is_some() { return Err(SensorError::AlreadyEnabled) }
        let sensor = select_sensor(self.manager, self.kind, policy).ok_or(SensorError::Unavailable)?;
        let handle = get_handle_api().map(|get| unsafe { get(sensor.as_ptr()) });
        let start = TimerClock::BootTime.now()
            .map_err(|error| SensorError::EpochClockUnavailable(error.raw_os_error()))?;
        let start = i64::try_from(start.as_nanos()).map_err(|_| SensorError::EpochTimestampOverflow)?;
        // SAFETY: live system-owned sensor selected from this manager.
        let on_change = MotionReportingMode::from(unsafe { ASensor_getReportingMode(sensor.as_ptr()) })
            == MotionReportingMode::OnChange;
        if on_change {
            // Leftovers of an earlier enable on this queue must not pass as
            // the platform's cached initial reading accepted below.
            Self::drain_pending(queue)?;
        }
        let result = apply(queue, sensor)?;
        let epoch = if on_change { SensorEpoch::on_change(handle, start) } else { SensorEpoch::new(handle, start) };
        self.enabled = Some((sensor, epoch));
        Ok(result)
    }

    /// Discard events already queued while no sensor is enabled. Bounded so
    /// a misbehaving queue cannot hold the worker.
    fn drain_pending(queue: NonNull<Queue>) -> Result<(), SensorError> {
        // Room for a whole receive buffer, so no read leaves events behind.
        let mut events: Vec<MaybeUninit<RawEvent>> = Vec::with_capacity(DRAIN_BATCH);
        // SAFETY: MaybeUninit needs no initialization.
        unsafe { events.set_len(DRAIN_BATCH) };
        drain_until_empty(
            || {
                // SAFETY: exact NDK queue; writable storage for DRAIN_BATCH
                // records, which are discarded without being read.
                unsafe { ASensorEventQueue_getEvents(queue.as_ptr(), events.as_mut_ptr().cast(), DRAIN_BATCH) }
            },
            // SAFETY: exact NDK queue; a zero-timeout poll of its socket.
            || unsafe { ASensorEventQueue_hasEvents(queue.as_ptr()) },
        )
    }

    pub fn disable(&mut self) -> Result<bool, SensorError> {
        let queue = self.pointer()?;
        let Some((sensor, _)) = self.enabled.as_ref() else { return Ok(false) };
        status("ASensorEventQueue_disableSensor", unsafe {
            ASensorEventQueue_disableSensor(queue.as_ptr(), sensor.as_ptr())
        })?;
        self.enabled = None;
        Ok(true)
    }

    fn read<T>(&mut self, output: &mut [T], decode: impl Fn(&mut SensorEpoch, i32, i64, f32) -> Option<T>) -> Result<SensorBatch, SensorError> {
        self.read_decoded(output, |epoch, handle, timestamp, event| {
            // SAFETY: only the initialized documented scalar member is read.
            let value = unsafe { addr_of!((*event).data.scalar).read() };
            decode(epoch, handle, timestamp, value)
        })
    }

    fn read_decoded<T>(
        &mut self, output: &mut [T],
        decode: impl Fn(&mut SensorEpoch, i32, i64, *const RawEvent) -> Option<T>,
    ) -> Result<SensorBatch, SensorError> {
        let queue = self.pointer()?;
        let (_, epoch) = self.enabled.as_mut().ok_or(SensorError::InactiveSensor)?;
        let capacity = output.len().min(MAX_READ);
        if capacity == 0 { return Ok(SensorBatch { samples: 0, skipped: 0 }); }
        let mut events: [MaybeUninit<RawEvent>; MAX_READ] = [const { MaybeUninit::uninit() }; MAX_READ];
        let n = unsafe { ASensorEventQueue_getEvents(queue.as_ptr(), events.as_mut_ptr().cast(), capacity) };
        if n < 0 {
            return Err(SensorError::Native { operation: "ASensorEventQueue_getEvents", code: n as i32 });
        }
        let count = usize::try_from(n).map_err(|_| SensorError::InvalidBatch)?;
        if count > capacity { return Err(SensorError::InvalidBatch); }
        let mut filled = 0;
        for event in &events[..count] {
            let p = event.as_ptr();
            let (kind, version) = unsafe { (addr_of!((*p).kind).read(), addr_of!((*p).version).read()) };
            if kind != self.kind || version != core::mem::size_of::<RawEvent>() as i32 { continue; }
            // SAFETY: initialized header of a record returned by Android.
            let (handle, timestamp) = unsafe {
                (addr_of!((*p).sensor).read(), addr_of!((*p).timestamp).read())
            };
            if let Some(sample) = decode(epoch, handle, timestamp, p) {
                output[filled] = sample;
                filled += 1;
            }
        }
        Ok(SensorBatch { samples: filled, skipped: count - filled })
    }

    /// Explicitly release the queue on the owning worker. Failed native
    /// destruction retains ownership for retry, as for the motion queue.
    pub fn close(&mut self) -> Result<(), SensorError> {
        let Some(queue) = self.queue else { return Ok(()) };
        let disabled = self.disable();
        status("ASensorManager_destroyEventQueue", unsafe {
            ASensorManager_destroyEventQueue(self.manager.as_ptr(), queue.as_ptr())
        })?;
        self.queue = None;
        self.enabled = None;
        self.owner.remove_sensor_token(self.token);
        disabled.map(|_| ())
    }
}

impl Drop for SingleSensorQueue<'_> {
    fn drop(&mut self) {
        let _ = self.close();
        // No callback or app context was given to the NDK. Retire the token
        // even after an unexpected destroy failure; never reuse stale events.
        self.owner.remove_sensor_token(self.token);
    }
}
