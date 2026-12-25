# Android native motion registration boundaries

The app-owned NDK queue captures Android boot time before each successful
motion registration. This matches
[Android's sensor timestamp timebase](https://developer.android.com/reference/android/hardware/SensorEvent).
When a feature stops and starts again, the Rust queue does not expose
events whose sensor timestamp predates its new registration boundary.
Samples that move backwards in a sensor's own time order or contain a
nonfinite axis are skipped. Equal timestamps are permitted.

On API 29+ the public
[NDK sensor handle](https://developer.android.com/ndk/reference/group/sensor)
is used only to check that a same-type event belongs to the selected
sensor. On older versions the check falls back to type and timestamp.
No device name or handle is exposed, saved or logged. Time filtering
does not prove there is no delayed Android event; it protects the app
from consuming an old sample as a current one.

Host tests cover artificial old events, mismatched handles, reversals
and epoch replacement. The disposable Android emulator acceptance
explicitly restarts its own virtual accelerometer and checks that new
reported timestamps meet the recorded boot-time boundary. No physical
motion, continuous background observation or hardware FIFO claim.


For a live streaming registration the app can update the requested
period through public `ASensorEventQueue_setEventRate` without disabling
the sensor. This preserves the current epoch and does not alter a batched
registration by accident. An unchanged normalized period makes no native
rate-update call. Rejections preserve the previous requested period.
The emulator tests the ordinary update and delivery afterward, not
sensor cadence or power savings.


When the app needs measurement quality as well as the vector,
`read_batch_with_accuracy` decodes the documented signed
[NDK vector status byte](https://developer.android.com/ndk/reference/struct/a-sensor-vector).
Unknown values remain lossless. Neither the reserved fields, the
sensor name nor the driver-local identity are exposed. The simpler
`read_batch` remains available without an accuracy field; both use
the same bounded, heap-free decoder.

### Static properties and direct-channel readiness

`MotionSensorQueue::properties` reads the public nonidentifying
resolution, reporting mode, wake-up flag, and advertised direct-rate and
transport support on the same selected app sensor, before activating
sampling. It does not return sensor names or handles. Reported resolution is
separate from per-sample status; nominal direct-rate categories are not
measured cadence. Each transport support bit remains separate from
Android's rate report. This API does not allocate a shared memory channel,
increase the sampling rate, wake the device, or infer permissions.

See [NDK sensor declarations](https://developer.android.com/ndk/reference/group/sensor)
and [AOSP native getters](https://android.googlesource.com/platform/frameworks/base/+/main/native/android/sensor.cpp).
The API35 test checks that Android reports a continuous virtual
accelerometer before registering the existing synthetic sample queue.

### Inactive direct-channel ownership

`AppMotionSensors::open_inactive_direct_channel` asks the selected app
sensor whether it advertises the shared-memory transport, then allocates
a bounded native event-record region and (if supported) obtains an inactive
direct channel. Using the [NDK ownership contract](https://developer.android.com/ndk/reference/group/sensor)
and [AOSP channel fd handling](https://android.googlesource.com/platform/frameworks/base/+/main/native/android/sensor.cpp),
the Rust owner destroys the channel first and closes its own shared-memory
fd afterward. No descriptor or raw channel ID is exported. Neither
sampling configuration, a shared-memory reader, nor a high sampling rate
is implied. The virtual fixture distinguishes a created channel from
unavailable transport or native refusal.

### Read only the last value in a bounded motion batch

`read_latest_batch` is for update loops that do not need every sample.
One native read consumes at most 32 records and retains each enabled
kind's last valid timestamp, value and accuracy. Replaced readings
count as coalesced; invalid or stale records count as skipped. Zero is
a no-op. The call neither caches older readings nor implies the two
sensor values are simultaneous. Use the full batch for integration
and other work that relies on every sample. See
[the Android sensor queue ABI](https://developer.android.com/ndk/reference/group/sensor#asensoreventqueue_getevents).

### Calibrated magnetic field without mixing motion events

`AppMotionSensors::open_magnetic_field` creates a separate app-owned Looper
queue. Query default properties without registering, then explicitly submit
a continuous timing request and disable it when the foreground feature
ends. Up to 32 events can be read per call into caller storage. Results
contain signed device-axis components in microtesla and the platform
accuracy status; they are not a compass heading or raw uncalibrated values.
Events from another registration, decreasing timestamps and nonfinite
values are rejected. Sample requests are not physical cadence guarantees.

The public [Android 15 NDK sensor header](https://android.googlesource.com/platform/frameworks/native/+/refs/tags/android-security-15.0.0_r10/include/android/sensor.h)
defines the magnetic `ASensorVector`; ABI checks use the installed NDK for
all four Android targets. The [emulator console](https://developer.android.com/studio/run/emulator-console#sensor)
supplies ordered synthetic vectors. This does not test phone hardware,
calibration, accuracy in the field or physical sampling timing.
