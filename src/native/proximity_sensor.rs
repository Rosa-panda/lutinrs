//! Explicit app-owned proximity sensor events on a separate NDK Looper queue.
use super::{
    addr_of, get_handle_api, status, AppMotionSensors, ASensorEventQueue_disableSensor,
    ASensorEventQueue_enableSensor, ASensorEventQueue_getEvents, ASensorManager_destroyEventQueue,
    ASensorManager_getDefaultSensor, ASensorManager_getDefaultSensorEx, ASensor_getReportingMode,
    ASensor_getResolution,
    ASensor_isWakeUpSensor, Duration, FdToken, LoopError, Manager, MaybeUninit, NativeLooper,
    NonNull, PollOutcome, Queue, RawEvent, Sensor, SensorBatch, SensorEpoch, SensorError, TimerClock,
};
use crate::native::sensor_types::accept_proximity_sample;
use crate::native::{MotionReportingMode, ProximityProperties, ProximitySample, ProximityWakePolicy};

const PROXIMITY: i32 = 8;
const MAX_READ: usize = 32;

fn select_sensor(manager: NonNull<Manager>, policy: ProximityWakePolicy) -> Option<NonNull<Sensor>> {
    // SAFETY: system-owned manager, fixed public ASENSOR_TYPE_PROXIMITY,
    // public API 21+ exact wake-up selection, with no fallback.
    let sensor = unsafe {
        match policy {
            ProximityWakePolicy::PlatformDefault => ASensorManager_getDefaultSensor(manager.as_ptr(), PROXIMITY),
            ProximityWakePolicy::WakeUpOnly => ASensorManager_getDefaultSensorEx(manager.as_ptr(), PROXIMITY, true),
            ProximityWakePolicy::NonWakeUpOnly => ASensorManager_getDefaultSensorEx(manager.as_ptr(), PROXIMITY, false),
        }
    };
    NonNull::new(sensor.cast_mut())
}

impl AppMotionSensors {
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
        let Some(sensor) = select_sensor(self.app_manager()?, policy) else { return Ok(None) };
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
        let (manager, queue, token) = self.open_raw_queue(owner)?;
        Ok(ProximitySensorQueue { manager, queue: Some(queue), owner, token, enabled: None })
    }
}

/// App-owned proximity queue tied to its native worker's Looper. Users
/// decide how to interpret distance; the bridge makes no audio or UI change.
pub struct ProximitySensorQueue<'owner> {
    manager: NonNull<Manager>,
    queue: Option<NonNull<Queue>>,
    owner: &'owner mut NativeLooper,
    token: FdToken,
    enabled: Option<(NonNull<Sensor>, SensorEpoch)>,
}

impl ProximitySensorQueue<'_> {
    fn pointer(&self) -> Result<NonNull<Queue>, SensorError> {
        self.queue.ok_or(SensorError::Closed)
    }

    pub fn token(&self) -> FdToken { self.token }

    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.owner.poll_once(timeout)
    }

    /// Enable ordinary Android on-change delivery, without requesting a
    /// periodic sampling rate. An old cached sample is not a fresh event.
    pub fn enable(&mut self) -> Result<(), SensorError> {
        self.enable_with_wake_policy(ProximityWakePolicy::PlatformDefault)
    }

    /// Enable only the requested class. A missing variant returns
    /// `SensorError::Unavailable` without starting a different sensor.
    /// This changes neither Activity lifecycle nor app wake-lock ownership.
    pub fn enable_with_wake_policy(&mut self, policy: ProximityWakePolicy) -> Result<(), SensorError> {
        let queue = self.pointer()?;
        if self.enabled.is_some() { return Err(SensorError::AlreadyEnabled) }
        let sensor = select_sensor(self.manager, policy).ok_or(SensorError::Unavailable)?;
        let handle = get_handle_api().map(|get| unsafe { get(sensor.as_ptr()) });
        let start = TimerClock::BootTime.now()
            .map_err(|error| SensorError::EpochClockUnavailable(error.raw_os_error()))?;
        let start = i64::try_from(start.as_nanos()).map_err(|_| SensorError::EpochTimestampOverflow)?;
        // SAFETY: exact NDK queue and borrowed sensor on the owning worker.
        status("ASensorEventQueue_enableSensor", unsafe {
            ASensorEventQueue_enableSensor(queue.as_ptr(), sensor.as_ptr())
        })?;
        self.enabled = Some((sensor, SensorEpoch::new(handle, start)));
        Ok(())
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

    /// Copy at most 32 real events into caller-owned output. Ignore stale,
    /// malformed or foreign events and leave all unused output slots alone.
    pub fn read(&mut self, output: &mut [ProximitySample]) -> Result<SensorBatch, SensorError> {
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
            if kind != PROXIMITY || version != core::mem::size_of::<RawEvent>() as i32 { continue; }
            // SAFETY: initialized header and documented distance member of
            // ASensorEvent only. Never read vector fields or padding.
            let (handle, timestamp, distance) = unsafe {
                (addr_of!((*p).sensor).read(), addr_of!((*p).timestamp).read(),
                 addr_of!((*p).data.distance).read())
            };
            if let Some(sample) = accept_proximity_sample(epoch, handle, timestamp, distance) {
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

impl Drop for ProximitySensorQueue<'_> {
    fn drop(&mut self) {
        let _ = self.close();
        // No callback or app context was given to the NDK. Retire the token
        // even after an unexpected destroy failure; never reuse stale events.
        self.owner.remove_sensor_token(self.token);
    }
}
