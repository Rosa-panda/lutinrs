//! Direct NDK app motion sensor event queue with explicit foreground
//! lifecycle and bounded native batch reads. No ambient tracking.
#[path = "proximity_sensor.rs"]
mod proximity;
pub use proximity::{AmbientLightSensorQueue, AmbientTemperatureSensorQueue, HumiditySensorQueue, MagneticFieldSensorQueue, PressureSensorQueue, ProximitySensorQueue};

use super::sensor_types::{motion_metadata_source, SensorEpoch};
use super::{
    FdToken, LatestMotionBatch, LoopError, MotionAccuracy, MotionSample, MotionSampleWithAccuracy, MotionSampling,
    MotionSensor, MotionSensorCapabilities, MotionSensorProperties, NativeLooper, PollOutcome, SensorBatch, SensorError,
    SharedMemory, SharedMemoryError, TimerClock,
};
use core::{
    ffi::{c_char, c_void},
    marker::PhantomData,
    mem::MaybeUninit,
    num::NonZeroI32,
    ptr::{self, addr_of, NonNull},
    time::Duration,
};
use std::{ffi::CString, os::fd::AsRawFd, rc::Rc, sync::OnceLock};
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
    scalar: f32,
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
    fn ASensorManager_getDefaultSensorEx(manager: *mut Manager, kind: i32, wake_up: bool)
        -> *const Sensor;
    fn ASensorManager_createSharedMemoryDirectChannel(
        manager: *mut Manager, fd: i32, size: usize,
    ) -> i32;
    fn ASensorManager_destroyDirectChannel(manager: *mut Manager, channel: i32);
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
    fn ASensorEventQueue_enableSensor(queue: *mut Queue, sensor: *const Sensor) -> i32;
    fn ASensorEventQueue_disableSensor(queue: *mut Queue, sensor: *const Sensor) -> i32;
    fn ASensorEventQueue_setEventRate(
        queue: *mut Queue,
        sensor: *const Sensor,
        period_us: i32,
    ) -> i32;
    fn ASensorEventQueue_getEvents(queue: *mut Queue, events: *mut RawEvent, count: usize)
        -> isize;
    fn ASensorEventQueue_hasEvents(queue: *mut Queue) -> i32;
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

fn sensor_capabilities(sensor: NonNull<Sensor>) -> Result<MotionSensorCapabilities, SensorError> {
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

fn sensor_properties(sensor: NonNull<Sensor>) -> MotionSensorProperties {
    let sensor = sensor.as_ptr();
    // SAFETY: all queries use the same borrowed sensor from
    // our live app manager and the fixed public NDK channel constants.
    unsafe {
        MotionSensorProperties::from_native(
            ASensor_getResolution(sensor),
            ASensor_getReportingMode(sensor),
            ASensor_isWakeUpSensor(sensor),
            ASensor_getHighestDirectReportRateLevel(sensor),
            ASensor_isDirectChannelTypeSupported(sensor, DIRECT_SHARED_MEMORY),
            ASensor_isDirectChannelTypeSupported(sensor, DIRECT_HARDWARE_BUFFER),
        )
    }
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
const DIRECT_SHARED_MEMORY: i32 = 1;
const DIRECT_HARDWARE_BUFFER: i32 = 2;
const MAX_DIRECT_RECORDS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DirectMotionChannelError {
    InvalidCapacity,
    ManagerUnavailable,
    SensorUnavailable,
    Memory(SharedMemoryError),
    Native(i32),
    InvalidNativeChannel,
}
impl core::fmt::Display for DirectMotionChannelError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidCapacity => f.write_str("Pass a direct channel record capacity from 1 to 4096"),
            Self::ManagerUnavailable => f.write_str("Android returned no sensor manager for this app; call from the app's own process"),
            Self::SensorUnavailable => f.write_str("This device has no default sensor of this kind; run without it"),
            Self::Memory(error) => core::fmt::Display::fmt(error, f),
            Self::Native(code) => write!(f, "Creating the direct sensor channel failed with code {code}; this sensor does not support direct channels, so use a sensor queue"),
            Self::InvalidNativeChannel => f.write_str("Android returned channel ID 0; use a sensor queue instead"),
        }
    }
}
impl std::error::Error for DirectMotionChannelError {}

/// Unconfigured public sensor direct-channel ownership. Allocating this
/// resource does not start sampling or expose the concurrently writable ring.
/// The app cannot retrieve its native ID, file descriptor, or mapped memory.
pub struct DirectMotionChannel {
    manager: NonNull<Manager>,
    channel: NonZeroI32,
    memory: SharedMemory,
    _thread: PhantomData<Rc<()>>,
}
impl DirectMotionChannel {
    pub fn record_capacity(&self) -> usize {
        self.memory.size() / core::mem::size_of::<RawEvent>()
    }

    pub fn close(self) {
        drop(self);
    }
}
impl Drop for DirectMotionChannel {
    fn drop(&mut self) {
        // SAFETY: the system owns the app manager and the Rust owner holds
        // exactly one successful channel. Keep shared memory open until after
        // destroy; the Rust-owned fd is closed separately by field Drop.
        unsafe { ASensorManager_destroyDirectChannel(self.manager.as_ptr(), self.channel.get()) };
    }
}

/// This app's Android sensor manager (`ASensorManager`), from
/// [`raw::Env::sensor_manager`](crate::raw::Env::sensor_manager). Check a
/// sensor with `preflight` or `*_properties`, then open its queue with the
/// matching `open_*` method (accelerometer and gyroscope share `open`). Each
/// queue has its own sample type, so a reading cannot be mixed up with
/// another sensor's. Create the queue on its native Looper thread.
#[doc(alias = "AppMotionSensors")]
#[doc(alias = "ASensorManager")]
pub struct SensorManager {
    package: CString,
}
/// Renamed to [`SensorManager`].
#[deprecated(note = "renamed to native::SensorManager")]
pub type AppMotionSensors = SensorManager;
/// Select the platform default or an exact wake-up class for a motion sensor.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MotionSensorSelection {
    #[default]
    PlatformDefault,
    WakeUp,
    NonWakeUp,
}

/// The read-only preflight selection alias.
pub use MotionSensorSelection as MotionProbeSelection;

fn select_motion_sensor(
    manager: NonNull<Manager>, kind: MotionSensor, selection: MotionSensorSelection,
) -> Option<NonNull<Sensor>> {
    // SAFETY: live process-owned manager, standard motion type and an exact
    // NDK getter. The returned sensor is borrowed from the same manager.
    let raw = unsafe {
        match selection {
            MotionSensorSelection::PlatformDefault =>
                ASensorManager_getDefaultSensor(manager.as_ptr(), kind.raw()),
            MotionSensorSelection::WakeUp =>
                ASensorManager_getDefaultSensorEx(manager.as_ptr(), kind.raw(), true),
            MotionSensorSelection::NonWakeUp =>
                ASensorManager_getDefaultSensorEx(manager.as_ptr(), kind.raw(), false),
        }
    };
    NonNull::new(raw.cast_mut())
}

/// Owned snapshot of one app-visible sensor's advertised properties.
/// It contains no raw pointers, identifiers, sample data or active handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionSensorPreflight {
    pub capabilities: MotionSensorCapabilities,
    pub properties: MotionSensorProperties,
}

impl SensorManager {
    /// Probe a motion sensor without opening a Looper, queue or direct
    /// channel. None means no sensor matches that type and wake class.
    /// The snapshot does not prove permission, measured rate or delivery.
    pub fn preflight(
        &self, kind: MotionSensor, selection: MotionSensorSelection,
    ) -> Result<Option<MotionSensorPreflight>, SensorError> {
        let manager = self.app_manager()?;
        let Some(sensor) = select_motion_sensor(manager, kind, selection) else { return Ok(None) };
        Ok(Some(MotionSensorPreflight {
            capabilities: sensor_capabilities(sensor)?,
            properties: sensor_properties(sensor),
        }))
    }

    pub(crate) fn own_package(package: String) -> Result<Self, SensorError> {
        Ok(Self {
            package: CString::new(package).map_err(|_| SensorError::InvalidPackage)?,
        })
    }
    /// Allocate an app-owned, inactive shared-memory channel if the
    /// selected motion sensor advertises this transport. Returns None when
    /// it does not. An existing app permission is never expanded by this
    /// method, and neither configuration nor sampling is performed.
    pub fn open_inactive_direct_channel(
        &self, kind: MotionSensor, record_capacity: usize,
    ) -> Result<Option<DirectMotionChannel>, DirectMotionChannelError> {
        use DirectMotionChannelError as Error;
        if !(1..=MAX_DIRECT_RECORDS).contains(&record_capacity) {
            return Err(Error::InvalidCapacity);
        }
        let bytes = record_capacity.checked_mul(core::mem::size_of::<RawEvent>())
            .ok_or(Error::InvalidCapacity)?;
        // SAFETY: package was derived from our own Android context, not caller
        // input; manager and default sensor are process-owned platform objects.
        let manager = NonNull::new(unsafe { ASensorManager_getInstanceForPackage(self.package.as_ptr()) })
            .ok_or(Error::ManagerUnavailable)?;
        let sensor = unsafe { ASensorManager_getDefaultSensor(manager.as_ptr(), kind.raw()) };
        if sensor.is_null() {
            return Err(Error::SensorUnavailable);
        }
        if !unsafe { ASensor_isDirectChannelTypeSupported(sensor, DIRECT_SHARED_MEMORY) } {
            return Ok(None);
        }
        let memory = SharedMemory::create(c"lutinrs-motion-direct", bytes).map_err(Error::Memory)?;
        // SAFETY: fd is borrowed by NDK and kept open by this owner; capacity
        // is exactly the checked native ASensorEvent record allocation.
        let channel = unsafe {
            ASensorManager_createSharedMemoryDirectChannel(
                manager.as_ptr(), memory.as_fd().as_raw_fd(), bytes,
            )
        };
        if channel < 0 {
            return Err(Error::Native(channel));
        }
        let channel = NonZeroI32::new(channel).ok_or(Error::InvalidNativeChannel)?;
        Ok(Some(DirectMotionChannel { manager, channel, memory, _thread: PhantomData }))
    }

    /// Open an empty motion queue; explicit enable remains separate.
    pub fn open<'owner>(
        &self,
        owner: &'owner mut NativeLooper,
    ) -> Result<MotionSensorQueue<'owner>, SensorError> {
        let (manager, queue, token) = self.open_raw_queue(owner)?;
        Ok(MotionSensorQueue {
            manager,
            queue: Some(queue),
            owner,
            token,
            enabled: [None, None],
        })
    }

    fn app_manager(&self) -> Result<NonNull<Manager>, SensorError> {
        // SAFETY: package came from the app's Context; the manager is
        // process-owned Android state and is never freed by this crate.
        NonNull::new(unsafe { ASensorManager_getInstanceForPackage(self.package.as_ptr()) })
            .ok_or(SensorError::Unavailable)
    }

    fn open_raw_queue(
        &self,
        owner: &mut NativeLooper,
    ) -> Result<(NonNull<Manager>, NonNull<Queue>, FdToken), SensorError> {
        let manager = self.app_manager()?;
        let token = owner.add_sensor_token().map_err(|_| SensorError::TokenExhausted)?;
        let Some(queue) = NonNull::new(unsafe {
            ASensorManager_createEventQueue(
                manager.as_ptr(), owner.raw_for_input(), token.ident, None, ptr::null_mut(),
            )
        }) else {
            owner.remove_sensor_token(token);
            return Err(SensorError::Unavailable);
        };
        Ok((manager, queue, token))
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
    fn sensor_for_metadata(&self, kind: MotionSensor) -> Result<NonNull<Sensor>, SensorError> {
        self.pointer()?;
        let registered = self.enabled[Self::index(kind)].as_ref().map(|entry| entry.sensor);
        motion_metadata_source(registered, || {
            select_motion_sensor(self.manager, kind, MotionSensorSelection::PlatformDefault)
        }).ok_or(SensorError::Unavailable)
    }

    /// Query FIFO metadata for the active registration, or the platform
    /// default of this type if idle. This never changes the registration.
    pub fn capabilities(
        &self,
        kind: MotionSensor,
    ) -> Result<MotionSensorCapabilities, SensorError> {
        sensor_capabilities(self.sensor_for_metadata(kind)?)
    }

    /// Observe the active sensor, or the platform default while idle,
    /// without enabling it or creating a direct channel. Advertised support
    /// is not permission or sampling evidence.
    pub fn properties(&self, kind: MotionSensor) -> Result<MotionSensorProperties, SensorError> {
        Ok(sensor_properties(self.sensor_for_metadata(kind)?))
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
        self.enable_with_selection(kind, MotionSensorSelection::PlatformDefault, requested)
    }

    /// Register one exact wake class with no fallback. The explicit modes
    /// require Android's public sensor identity getter; the
    /// default path and timing/ownership rules are unchanged. This does
    /// not promise hardware wake behavior or delivered frequency.
    pub fn enable_with_selection(
        &mut self, kind: MotionSensor, selection: MotionSensorSelection, requested: MotionSampling,
    ) -> Result<MotionSampling, SensorError> {
        let queue = self.pointer()?;
        let index = Self::index(kind);
        if self.enabled[index].is_some() {
            return Err(SensorError::AlreadyEnabled);
        }
        let (period, latency) = requested.native()?;
        let handle_api = get_handle_api();
        if selection != MotionSensorSelection::PlatformDefault && handle_api.is_none() {
            return Err(SensorError::DeviceUnsupported { requires: "ASensor_getHandle (Android 9, API 28)" });
        }
        let sensor = select_motion_sensor(self.manager, kind, selection)
            .ok_or(SensorError::Unavailable)?;
        let minimum = unsafe { ASensor_getMinDelay(sensor.as_ptr()) }.max(0);
        let period = period.max(minimum);
        // SAFETY: exact identity of the same app-selected sensor being registered.
        // The legacy default path may still filter by type and time on pre-29.
        let handle = handle_api.map(|get| unsafe { get(sensor.as_ptr()) });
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

    /// Consume one read of at most 32 native records, retaining only the
    /// latest accepted value per kind in that batch. Zero requests no
    /// records, and additional samples may be left pending. Use read_batch
    /// for workloads that require every sample in order.
    pub fn read_latest_batch(&mut self, max_native_records: usize) -> Result<LatestMotionBatch, SensorError> {
        let mut latest = LatestMotionBatch::default();
        let batch = self.read_motion_batch(max_native_records, |_, sample, raw_accuracy| {
            // SAFETY: synchronously borrowed from a checked native motion vector.
            let accuracy = MotionAccuracy::from_native(unsafe { raw_accuracy.read() });
            latest.accept(MotionSampleWithAccuracy { sample, accuracy });
        })?;
        latest.skipped = batch.skipped;
        Ok(latest)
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
