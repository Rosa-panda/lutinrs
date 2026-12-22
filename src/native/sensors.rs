//! Direct NDK app motion sensor event queue with explicit foreground
//! lifecycle and bounded native batch reads. No ambient tracking.
use super::sensor_types::SensorEpoch;
use super::{
    FdToken, LoopError, MotionAccuracy, MotionSample, MotionSampleWithAccuracy, MotionSampling,
    MotionSensor, MotionSensorCapabilities, MotionSensorProperties, NativeLooper, PollOutcome, SensorBatch, SensorError,
    TimerClock,
};
use core::{
    ffi::{c_char, c_void},
    mem::MaybeUninit,
    ptr::{self, addr_of, NonNull},
    time::Duration,
};
use std::{ffi::CString, sync::OnceLock};
#[repr(C)]
struct Manager {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Sensor {
    _opaque: [u8; 0],
}
#[repr(C)]
struct Queue {
    _opaque: [u8; 0],
}
#[repr(C)]
#[derive(Clone, Copy)]
struct RawMotionVector {
    xyz: [f32; 3],
    quality: i8,
    _reserved: [MaybeUninit<u8>; 3],
}
const _: () = {
    assert!(core::mem::size_of::<RawMotionVector>() == 16);
    assert!(core::mem::offset_of!(RawMotionVector, quality) == 12);
};
#[repr(C)]
union SensorData {
    motion: RawMotionVector,
    alignment: [u64; 8],
}
#[repr(C)]
struct RawEvent {
    version: i32,
    sensor: i32,
    kind: i32,
    reserved0: i32,
    timestamp: i64,
    data: SensorData,
    flags: u32,
    reserved1: [i32; 3],
}
const _: () = {
    assert!(core::mem::offset_of!(RawEvent, timestamp) == 16);
    assert!(core::mem::offset_of!(RawEvent, data) == 24);
    assert!(core::mem::size_of::<RawEvent>() == 104);
};
#[link(name = "android")]
unsafe extern "C" {
    fn ASensorManager_getInstanceForPackage(package: *const c_char) -> *mut Manager;
    fn ASensorManager_getDefaultSensor(manager: *mut Manager, kind: i32) -> *const Sensor;
    fn ASensorManager_createEventQueue(
        manager: *mut Manager,
        looper: *mut c_void,
        ident: i32,
        callback: Option<unsafe extern "C" fn(i32, i32, *mut c_void) -> i32>,
        data: *mut c_void,
    ) -> *mut Queue;
    fn ASensorManager_destroyEventQueue(manager: *mut Manager, queue: *mut Queue) -> i32;
    fn ASensor_getMinDelay(sensor: *const Sensor) -> i32;
    fn ASensor_getResolution(sensor: *const Sensor) -> f32;
    fn ASensor_getReportingMode(sensor: *const Sensor) -> i32;
    fn ASensor_isWakeUpSensor(sensor: *const Sensor) -> bool;
    fn ASensor_getHighestDirectReportRateLevel(sensor: *const Sensor) -> i32;
    fn ASensor_isDirectChannelTypeSupported(sensor: *const Sensor, channel_type: i32) -> bool;
    fn ASensor_getFifoMaxEventCount(sensor: *const Sensor) -> i32;
    fn ASensor_getFifoReservedEventCount(sensor: *const Sensor) -> i32;
    fn ASensorEventQueue_registerSensor(
        queue: *mut Queue,
        sensor: *const Sensor,
        period_us: i32,
        max_latency_us: i64,
    ) -> i32;
    fn ASensorEventQueue_disableSensor(queue: *mut Queue, sensor: *const Sensor) -> i32;
    fn ASensorEventQueue_setEventRate(
        queue: *mut Queue,
        sensor: *const Sensor,
        period_us: i32,
    ) -> i32;
    fn ASensorEventQueue_getEvents(queue: *mut Queue, events: *mut RawEvent, count: usize)
        -> isize;
}
type GetSensorHandle = unsafe extern "C" fn(*const Sensor) -> i32;
fn get_handle_api() -> Option<GetSensorHandle> {
    static API: OnceLock<Option<GetSensorHandle>> = OnceLock::new();
    *API.get_or_init(|| {
        super::image_reader::lookup_optional(c"libandroid.so", c"ASensor_getHandle")
            // SAFETY: exact public NDK API-29 symbol and checked ABI.
            .map(|symbol| unsafe {
                core::mem::transmute::<*mut c_void, GetSensorHandle>(symbol.as_ptr())
            })
    })
}

struct EnabledSensor {
    sensor: NonNull<Sensor>,
    epoch: SensorEpoch,
    timing: MotionSampling,
}
fn status(op: &'static str, code: i32) -> Result<(), SensorError> {
    if code == 0 {
        Ok(())
    } else {
        Err(SensorError::Native {
            operation: op,
            code,
        })
    }
}
/// App package binding derived from its own Android Context; no arbitrary
/// package names or cross-app queries. Create the actual queue on its
/// dedicated native worker only during an explicit app feature.
pub struct AppMotionSensors {
    package: CString,
}
impl AppMotionSensors {
    pub(crate) fn own_package(package: String) -> Result<Self, SensorError> {
        Ok(Self {
            package: CString::new(package).map_err(|_| SensorError::InvalidPackage)?,
        })
    }
    /// Open an empty queue. No sensor is enabled until the app explicitly
    /// chooses one while its foreground motion feature is active.
    pub fn open<'owner>(
        &self,
        owner: &'owner mut NativeLooper,
    ) -> Result<MotionSensorQueue<'owner>, SensorError> {
        // SAFETY: package derived from the app's own live Context; Android
        // gives a process system manager, not a caller-owned allocation.
        let manager =
            NonNull::new(unsafe { ASensorManager_getInstanceForPackage(self.package.as_ptr()) })
                .ok_or(SensorError::Unavailable)?;
        let token = owner
            .add_sensor_token()
            .map_err(|_| SensorError::TokenExhausted)?;
        let Some(queue) = NonNull::new(unsafe {
            ASensorManager_createEventQueue(
                manager.as_ptr(),
                owner.raw_for_input(),
                token.ident,
                None,
                ptr::null_mut(),
            )
        }) else {
            owner.remove_sensor_token(token);
            return Err(SensorError::Unavailable);
        };
        Ok(MotionSensorQueue {
            manager,
            queue: Some(queue),
            owner,
            token,
            enabled: [None, None],
        })
    }
}
/// One app motion event queue on the dedicated native loop. The app
/// controls feature start/stop and must explicitly close on leaving it.
pub struct MotionSensorQueue<'owner> {
    manager: NonNull<Manager>,
    queue: Option<NonNull<Queue>>,
    owner: &'owner mut NativeLooper,
    token: FdToken,
    enabled: [Option<EnabledSensor>; 2],
}
impl MotionSensorQueue<'_> {
    fn pointer(&self) -> Result<NonNull<Queue>, SensorError> {
        self.queue.ok_or(SensorError::Closed)
    }
    fn index(kind: MotionSensor) -> usize {
        match kind {
            MotionSensor::Accelerometer => 0,
            MotionSensor::Gyroscope => 1,
        }
    }
    pub fn token(&self) -> FdToken {
        self.token
    }
    pub fn poll_once(&mut self, timeout: Duration) -> Result<PollOutcome, LoopError> {
        self.owner.poll_once(timeout)
    }
    fn default_sensor(&self, kind: MotionSensor) -> Result<NonNull<Sensor>, SensorError> {
        self.pointer()?;
        // SAFETY: live app manager, explicitly selected public motion type.
        NonNull::new(
            unsafe { ASensorManager_getDefaultSensor(self.manager.as_ptr(), kind.raw()) }
                .cast_mut(),
        )
        .ok_or(SensorError::Unavailable)
    }

    /// Query the selected sensor's public FIFO metadata without enabling it.
    pub fn capabilities(
        &self,
        kind: MotionSensor,
    ) -> Result<MotionSensorCapabilities, SensorError> {
        let sensor = self.default_sensor(kind)?;
        let minimum = unsafe { ASensor_getMinDelay(sensor.as_ptr()) };
        let capacity = unsafe { ASensor_getFifoMaxEventCount(sensor.as_ptr()) };
        let reserved = unsafe { ASensor_getFifoReservedEventCount(sensor.as_ptr()) };
        if capacity < 0 || reserved < 0 || reserved > capacity {
            return Err(SensorError::InvalidFifo);
        }
        Ok(MotionSensorCapabilities {
            minimum_period: (minimum > 0).then(|| Duration::from_micros(minimum as u64)),
            fifo_capacity: capacity as u32,
            fifo_reserved: reserved as u32,
        })
    }

    /// Observe the selected sensor without enabling it or creating a direct
    /// channel. Advertised support is not permission or sampling evidence.
    pub fn properties(&self, kind: MotionSensor) -> Result<MotionSensorProperties, SensorError> {
        let sensor = self.default_sensor(kind)?.as_ptr();
        const SHARED_MEMORY: i32 = 1;
        const HARDWARE_BUFFER: i32 = 2;
        // SAFETY: all queries use the same borrowed default sensor from
        // our live app manager and the fixed public NDK channel constants.
        Ok(unsafe {
            MotionSensorProperties::from_native(
                ASensor_getResolution(sensor),
                ASensor_getReportingMode(sensor),
                ASensor_isWakeUpSensor(sensor),
                ASensor_getHighestDirectReportRateLevel(sensor),
                ASensor_isDirectChannelTypeSupported(sensor, SHARED_MEMORY),
                ASensor_isDirectChannelTypeSupported(sensor, HARDWARE_BUFFER),
            )
        })
    }

    /// Enable streaming at no more than 200Hz, respecting minimum period.
    pub fn enable(
        &mut self,
        kind: MotionSensor,
        period: Duration,
    ) -> Result<Duration, SensorError> {
        self.enable_with_timing(
            kind,
            MotionSampling {
                period,
                max_report_latency: Duration::ZERO,
            },
        )
        .map(|timing| timing.period)
    }

    /// Explicitly enable app-owned sensor sampling with a requested batching
    /// deadline. Returns the timing sent to Android, never a claim about
    /// hardware FIFO behavior or delivered rate.
    pub fn enable_with_timing(
        &mut self,
        kind: MotionSensor,
        requested: MotionSampling,
    ) -> Result<MotionSampling, SensorError> {
        let queue = self.pointer()?;
        let index = Self::index(kind);
        if self.enabled[index].is_some() {
            return Err(SensorError::AlreadyEnabled);
        }
        let (period, latency) = requested.native()?;
        let sensor = self.default_sensor(kind)?;
        let minimum = unsafe { ASensor_getMinDelay(sensor.as_ptr()) }.max(0);
        let period = period.max(minimum);
        // SAFETY: live app-selected sensor. On older systems there
        // is no public handle query; only match type and timestamp there.
        let handle = get_handle_api().map(|get| unsafe { get(sensor.as_ptr()) });
        // Android SensorEvent timestamps share elapsedRealtimeNanos/BOOTTIME.
        // Read before registering so stale events older than this epoch
        // cannot escape, without suppressing immediate new callbacks.
        let started_nanos = TimerClock::BootTime
            .now()
            .map_err(|error| SensorError::EpochClockUnavailable(error.raw_os_error()))?;
        let started_nanos = i64::try_from(started_nanos.as_nanos())
            .map_err(|_| SensorError::EpochTimestampOverflow)?;
        status("ASensorEventQueue_registerSensor", unsafe {
            ASensorEventQueue_registerSensor(queue.as_ptr(), sensor.as_ptr(), period, latency)
        })?;
        let timing = MotionSampling {
            period: Duration::from_micros(period as u64),
            max_report_latency: Duration::from_micros(latency as u64),
        };
        self.enabled[index] = Some(EnabledSensor {
            sensor,
            epoch: SensorEpoch::new(handle, started_nanos),
            timing,
        });
        Ok(timing)
    }

    /// Update an already-enabled streaming sensor without tearing down its
    /// registration or resetting its timestamp boundary. A batched request
    /// is not silently changed. Returns the normalized period submitted to
    /// Android, not a measurement of the delivered interval.
    pub fn set_streaming_period(
        &mut self,
        kind: MotionSensor,
        requested: Duration,
    ) -> Result<Duration, SensorError> {
        let queue = self.pointer()?;
        let enabled = self.enabled[Self::index(kind)]
            .as_mut()
            .ok_or(SensorError::InactiveSensor)?;
        if !enabled.timing.max_report_latency.is_zero() {
            return Err(SensorError::StreamingOnly);
        }
        let (period, _) = MotionSampling {
            period: requested,
            max_report_latency: Duration::ZERO,
        }
        .native()?;
        // SAFETY: this is the same live sensor selected for this registration.
        let minimum = unsafe { ASensor_getMinDelay(enabled.sensor.as_ptr()) }.max(0);
        let period = period.max(minimum);
        let applied = Duration::from_micros(period as u64);
        if applied == enabled.timing.period {
            return Ok(applied);
        }
        // SAFETY: enabled sensor and original queue, with valid integer units.
        status("ASensorEventQueue_setEventRate", unsafe {
            ASensorEventQueue_setEventRate(queue.as_ptr(), enabled.sensor.as_ptr(), period)
        })?;
        enabled.timing.period = applied;
        Ok(applied)
    }

    pub fn disable(&mut self, kind: MotionSensor) -> Result<bool, SensorError> {
        let queue = self.pointer()?;
        let index = Self::index(kind);
        let Some(enabled) = self.enabled[index].as_ref() else {
            return Ok(false);
        };
        status("ASensorEventQueue_disableSensor", unsafe {
            ASensorEventQueue_disableSensor(queue.as_ptr(), enabled.sensor.as_ptr())
        })?;
        self.enabled[index] = None;
        Ok(true)
    }
    /// Copy at most 32 native events into caller-owned storage, without a
    /// heap allocation. Only enabled app motion events are decoded; other
    /// flags/types are skipped. Timestamps are Android sensor timebase.
    pub fn read_batch(&mut self, out: &mut [MotionSample]) -> Result<SensorBatch, SensorError> {
        self.read_motion_batch(out.len(), |index, sample, _| out[index] = sample)
    }

    /// Read the same bounded queue with Android's signed motion accuracy
    /// status. Reserved union bytes are never inspected.
    pub fn read_batch_with_accuracy(
        &mut self,
        out: &mut [MotionSampleWithAccuracy],
    ) -> Result<SensorBatch, SensorError> {
        self.read_motion_batch(out.len(), |index, sample, raw_accuracy| {
            // SAFETY: the helper calls this synchronously with the status
            // member in a live checked acceleration/gyro vector.
            let accuracy = MotionAccuracy::from_native(unsafe { raw_accuracy.read() });
            out[index] = MotionSampleWithAccuracy { sample, accuracy };
        })
    }

    fn read_motion_batch(
        &mut self,
        capacity: usize,
        mut store: impl FnMut(usize, MotionSample, *const i8),
    ) -> Result<SensorBatch, SensorError> {
        let queue = self.pointer()?;
        let capacity = capacity.min(32);
        if capacity == 0 {
            return Ok(SensorBatch {
                samples: 0,
                skipped: 0,
            });
        }
        let mut events: [MaybeUninit<RawEvent>; 32] = [const { MaybeUninit::uninit() }; 32];
        let returned = unsafe {
            ASensorEventQueue_getEvents(queue.as_ptr(), events.as_mut_ptr().cast(), capacity)
        };
        if returned < 0 {
            return Err(SensorError::Native {
                operation: "ASensorEventQueue_getEvents",
                code: returned as i32,
            });
        }
        let count = usize::try_from(returned).map_err(|_| SensorError::InvalidBatch)?;
        if count > capacity {
            return Err(SensorError::InvalidBatch);
        }
        let mut filled = 0;
        for event in &events[..count] {
            // Read only documented initialized fields, not reserved bytes
            // or unused members of the native union.
            let p = event.as_ptr();
            let version = unsafe { addr_of!((*p).version).read() };
            let raw = unsafe { addr_of!((*p).kind).read() };
            let Some(kind) = MotionSensor::from_raw(raw) else {
                continue;
            };
            if version != core::mem::size_of::<RawEvent>() as i32 {
                continue;
            }
            let Some(enabled) = self.enabled[Self::index(kind)].as_mut() else {
                continue;
            };
            let handle = unsafe { addr_of!((*p).sensor).read() };
            let timestamp = unsafe { addr_of!((*p).timestamp).read() };
            // SAFETY: type identifies a three-float accel/gyro vector.
            let vector = unsafe { addr_of!((*p).data.motion.xyz).cast::<f32>() };
            let xyz = unsafe { [vector.read(), vector.add(1).read(), vector.add(2).read()] };
            if !enabled.epoch.accept(handle, timestamp, xyz) {
                continue;
            }
            let sample = MotionSample {
                sensor: kind,
                timestamp_nanos: timestamp,
                xyz,
            };
            // SAFETY: this event type is documented as the common motion vector.
            let raw_accuracy = unsafe { addr_of!((*p).data.motion.quality) };
            store(filled, sample, raw_accuracy);
            filled += 1;
        }
        Ok(SensorBatch {
            samples: filled,
            skipped: count - filled,
        })
    }
    /// Close queue and disable any enabled motion event. Failed native
    /// destruction keeps the owner/token for explicit retry.
    pub fn close(&mut self) -> Result<(), SensorError> {
        self.release()
    }
    fn release(&mut self) -> Result<(), SensorError> {
        let Some(queue) = self.queue else {
            return Ok(());
        };
        let mut first = None;
        for kind in [MotionSensor::Accelerometer, MotionSensor::Gyroscope] {
            if let Err(error) = self.disable(kind) {
                first.get_or_insert(error);
            }
        }
        let code =
            unsafe { ASensorManager_destroyEventQueue(self.manager.as_ptr(), queue.as_ptr()) };
        status("ASensorManager_destroyEventQueue", code)?;
        self.queue = None;
        self.enabled = [None, None];
        self.owner.remove_sensor_token(self.token);
        if let Some(error) = first {
            Err(error)
        } else {
            Ok(())
        }
    }
}
impl Drop for MotionSensorQueue<'_> {
    fn drop(&mut self) {
        let _ = self.release();
        // Native registration has no callback or app context pointer. A
        // failed destroy must not resolve a later event as another token.
        self.owner.remove_sensor_token(self.token);
    }
}
