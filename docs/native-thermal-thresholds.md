# Native thermal-threshold snapshots

The Rust monitor can copy the public Android 15/API 35 thermal headroom
thresholds while holding the process manager. On API 35 Android owns a
cached array; Rust does not retain the pointer or free it. The runtime
API level comes from public Bionic, not the application's target SDK.
Android 16 and later may return caller-owned arrays, so this manager-
borrowed implementation does not call the function there.

The result distinguishes unavailable API, changed ownership contract,
unsupported device and a validated sparse snapshot. The Android 15
[framework service](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android15-release/services/core/java/com/android/server/power/ThermalManagerService.java)
uses NaN for absent entries; the Android 15
[native implementation](https://android.googlesource.com/platform/frameworks/base/+/a1ac2cc6dc324413c6201f74b3ed345a21494fb9/native/android/thermal.cpp)
copies each slot. The native parser skips these NaNs, reports unavailable
if all levels are absent, and does not relax validation of present values
or of the public Rust constructor. No threshold is
guessed for an omitted condition. Present values must be finite,
nonnegative, nondecreasing with status, and respect Android's severe
anchor at 1.0. The highest known threshold reached is an interpretation
of an estimate, not a measured temperature, CPU adjustment, guaranteed
prediction or permission to schedule background polling.

References: [Android NDK thermal contract](https://developer.android.com/ndk/reference/group/thermal)
and the [device API level header](https://android.googlesource.com/platform/bionic/+/refs/heads/main/libc/include/android/api-level.h).
The host fixture checks the sparse model. On API 35 the disposable emulator
checks either a real copied threshold report or explicit device refusal;
a refusal is not proof of thermal sensor thresholds.

## Optional readiness without a polling thread

`NativeThermalMonitor::open_with_notifications()` pairs the usual read-only
snapshot with an app-owned nonblocking [eventfd](https://man7.org/linux/man-pages/man2/eventfd.2.html).
Register a cloned poll descriptor for read readiness on your worker, but
drain only with `ThermalNotifications::try_take_latest()`. The channel
coalesces hints: it is not an ordered log of every intermediate thermal
level. A concurrent change can generate another hint with the same
snapshot. The ordinary observer and threshold APIs are unchanged.

The first close also wakes the worker; no Java dispatch, automatic workload
controls, or periodic sampling are added. A signalling error is latched and
the ordinary read-only snapshot remains available. The Linux test covers
coalescing and duplicate suppression with synthetic updates. The Android
fixture checks real Looper wake-up and drain on monitor close, not a
hardware-induced thermal transition or a battery/performance improvement.

A dedicated worker without a Looper may instead use
`wait_latest_cancellable` with a finite budget and its separate app-owned
cancellation counter. If both counters are ready, cancellation leaves
both untouched. After draining cancellation explicitly, a worker can
consume the pending snapshot, including a terminal closed snapshot.

An isolated API 35 fixture follows the [CTS thermal override/reset](https://android.googlesource.com/platform/cts/+/master/common/device-side/util-axt/src/com/android/compatibility/common/util/ThermalUtils.java)
pattern and [Android 15 listener dispatch](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/services/core/java/com/android/server/power/ThermalManagerService.java#L207-L252).
The CI script sends two synchronized synthetic framework statuses, then
resets the override on exit. The app is read-only; it requires both statuses
to reach the same native Looper in order and at distinct generations. This
checks service/Binder delivery only, not physical heating or efficiency.
