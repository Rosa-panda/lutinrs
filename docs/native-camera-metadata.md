# Read-only Android camera metadata ABI

The Rust seam takes a valid `ACameraMetadata` from an app's public NDK
camera characteristics or an app-owned capture callback. It does not
enumerate devices, open a camera, request permission or access image data.
Callback pointers stay in that callback unless the app explicitly requests
a metadata snapshot with `ACameraMetadata_copy`.

Entries are typed borrowed arrays. The NDK's unsigned 8-bit discriminator
chooses bytes, int32, float32, int64, float64 or a pair of signed int32
rational fields. Entry counts are elements, not bytes; the Rust boundary
checks the exact tag, null/length/alignment and addressable slice limits.
Unknown types are refused instead of guessed. The metadata-not-found status
is a missing value, not an empty array. A zero denominator is left as the
native pair; this layer never divides or infers a physical value. Tag
arrays and entry arrays refer to Android storage and borrow the metadata
mutably to prevent invalidation through another view operation. The
metadata source is never freed by a borrow; the owned copy alone calls
`ACameraMetadata_free`. No thread-safety is inferred for metadata objects.

References: [public camera NDK header](https://android.googlesource.com/platform/frameworks/av/+/master/camera/ndk/include/camera/NdkCameraMetadata.h),
[AOSP public implementation](https://android.googlesource.com/platform/frameworks/av/+/648703351fd78c1704fa413c0f375198e36039d1/camera/ndk/NdkCameraMetadata.cpp),
and [AOSP metadata storage implementation](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/camera/ndk/impl/ACameraMetadata.cpp).
The NDK r27c header check covers ABI sizes, field types and functions on
ARM64, ARMv7, x86 and x86-64. Host tests check typed array decoding and
refusal of invalid sizes/address layouts, not camera runtime behavior.


`CameraCharacteristicsSource` owns an NDK manager supporting read-only
characteristics for an opaque camera ID explicitly supplied by the app.
Call `visible_ids()` to obtain one snapshot through the public NDK if the
caller doesn't already have an ID. The owned list and metadata can each
outlive the manager; no monitoring or capture occurs. `stream_catalog` validates every 4-element static tuple before
exposing an exact-size allocation-free iterator. Individual supported
modes are not proof that a combination is accepted by the capture stack.
The NDK prototypes and tag/direction constants are checked on all four
ABIs; tuple parsing is covered by host tests.


The API 35 disposable emulator starts with one software-emulated back
camera and no front camera. Its test controller selects the only public
fixture ID without assuming an ordinal. Rust reads static configuration,
drops the camera manager, copies the metadata, drops the original metadata
and compares the validated stream tuples. It does not grant `CAMERA`, open
a device, connect a webcam or retrieve individual frames. This checks actual
NDK metadata behavior, not physical sensor behavior or session support.
See [emulator camera options](https://developer.android.com/studio/run/emulator-commandline).


`output_timing` distinguishes exact native format/size combinations and
requires an advertised output stream. It validates the NDK four-element
64-bit duration rows and keeps their nanosecond precision. Absent or zero
minimum is unknown; explicitly zero stall is preserved separately from
absent stall information. Conflicting entries for the requested mode are
rejected. These are static per-stream values from the
[NDK metadata tags](https://android.googlesource.com/platform/frameworks/av/+/397435cb3e8fb9955a7691530aacb39187f09604/camera/ndk/include/camera/NdkCameraMetadataTags.h),
not runtime throughput, a recommended capture rate, or proof of a
multi-stream combination.
The software-camera fixture expects at least one advertised output with a
nonzero minimum. It confirms the copied metadata preserves timing for the
same format and dimensions and does not accept the corresponding input mode.

### Read static lens placement and orientation without capture

Read optional lens facing, hardware level, and the sensor's static
clockwise orientation from an app-owned native metadata snapshot.
Unknown facing or hardware-level values remain identifiable; malformed
types, counts or non-right-angle orientations are rejected. This is not
the current display rotation or a per-image rotation.

An optional platform device-state orientation map can be queried using
the exact public state mask already known by the application. There is
no partial/default match and no observation of folding or device posture.
An absent map or absent key returns no dynamic orientation. The fixture
compares placement before and after native metadata ownership changes
on the configured virtual camera; host tests cover the map on bounded
synthetic values, not a physical foldable.

References: [public NDK camera metadata tags](https://developer.android.com/ndk/reference/group/camera).

### Keep camera sensor timestamps in their stated clock domain

`timestamp_source()` distinguishes the native camera-local source from
Android elapsed-realtime (`CLOCK_BOOTTIME`), and keeps missing or unknown
platform values explicit. Do not pass a BOOTTIME value as a MONOTONIC
presentation deadline merely because both use nanoseconds; they differ
across suspend. This metadata does not align clocks, read frames or
measure sensor/audio offsets.

The virtual-camera fixture verifies that a reported domain survives the
native metadata copy. It does not capture, compare physical clocks, or
promise the domain of another camera.

Reference: [NDK camera timestamp source values](https://developer.android.com/ndk/reference/group/camera#acamera_metadata_enum_acamera_sensor_info_timestamp_source).

### Map a resolved sensor angle to a producer buffer rotation

For a known front or back lens, `preview_buffer_rotation` converts the
caller-supplied counter-clockwise display angle and already-resolved
sensor angle to an explicit clockwise quarter-turn. External and
unknown facing or invalid angles produce no guessed transform. Front
mirroring is separate and not implied. Resolve dynamic camera device
state before using a sensor angle on foldables.

`NativeWindow::set_buffer_rotation` submits the public Android API 26+
transform for subsequently queued buffers of an app-owned producer;
identity clears it. It does not rotate CPU bytes, the device display,
or an external app's Surface. The independent ART fixture applies and
clears the transform on a private Surface without presenting or
sampling any pixels; host tests verify the front/back angle arithmetic.

References: [Android camera preview orientation](https://developer.android.com/media/camera/camera2/camera-preview#orientation_calculation)
and [NDK native window buffer transforms](https://developer.android.com/ndk/reference/group/a-native-window#ANativeWindow_setBuffersTransform).


### Auto-exposure target frame-rate ranges

`CameraMetadataRef::ae_rate_ranges` borrows the public NDK static
`ACAMERA_CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES` pairs without allocating.
A missing tag is distinct from malformed data: each pair must be complete,
positive and ordered, and a present empty array is rejected. The catalog
does not synthesize requested modes or open a capture session. These are
advertised AE targets, not achievable rates for arbitrary stream combinations.
Consult native per-output timing before selecting a capture configuration;
even that calculation is not a physical frame-rate measurement.

Sources: [AOSP NDK tag declaration](https://android.googlesource.com/platform/frameworks/av/+/397435cb3e8fb9955a7691530aacb39187f09604/camera/ndk/include/camera/NdkCameraMetadataTags.h),
[Android AE target and stream duration constraints](https://developer.android.com/reference/android/hardware/camera2/CaptureRequest#CONTROL_AE_TARGET_FPS_RANGE).


### Auto-exposure compensation in rational EV units

`ae_compensation` reads the exact native range and rational step for the
selected camera. Missing range metadata differs from Android's explicit
`[0, 0]` unsupported range, which only admits a neutral offset. An adjustable
range must have a valid positive step. `index_for_ev` uses exact integer
arithmetic, chooses the nearest signed request index with midpoint ties
away from zero, and refuses EV values outside the advertised interval
rather than clamping. It does not open the camera, change AE mode, or
predict actual exposure or image brightness.

The [Camera2 contract](https://developer.android.com/reference/android/hardware/camera2/CameraCharacteristics#CONTROL_AE_COMPENSATION_RANGE)
describes the range and unsupported sentinel. A pinned
[NDK metadata header](https://android.googlesource.com/platform/frameworks/av/+/dc4f375d570965775634d90856719b812aee9865/camera/ndk/include/camera/NdkCameraMetadataTags.h)
defines the signed request tag and rational step. The API 35 fixture
compares native metadata against the same virtual camera's SDK result;
host tests separately cover adjustable and malformed cases.

### Output stream count preflight

`CameraMetadataRef::output_capacity` reads the native maximum count tuple
for RAW, non-stalling processed, and stalling processed output streams.
Zero counts are meaningful; missing, negative, short, and oversized tuples
are distinguished. `CameraOutputCounts::check_output_counts` compares a
caller-classified request and returns per-category slack and excess without
allocating. It does not decide whether a stream actually stalls, open a camera,
or certify a combination of formats, resolutions, and physical cameras.

Sources: [NDK tuple order and categories](https://android.googlesource.com/platform/frameworks/av/+/ae5a5f9/include/camera/ndk/NdkCameraMetadataTags.h),
[Android stream output limits](https://developer.android.com/reference/android/hardware/camera2/CameraCharacteristics#REQUEST_MAX_NUM_OUTPUT_PROC_STALLING).


For an advertised AE interval, `assess_target` checks an integer rate
against the slowest known output minimum. If a known timing rules the rate
out, missing timings do not hide it. Otherwise a missing or zero timing
still yields unknown. For integer nominal rates it rounds the period up to
the nearest nanosecond (e.g. 30 FPS may be stored as 33,333,334 ns).
This is an early static check, not evidence that a session can be created
or that stalling outputs can sustain the requested rate.


### Request pipeline and result synchronization

`request_pipeline` reads the advertised maximum pipeline depth (byte) and
control synchronization bound (int32) as separate quantities. `capture_progress`
reads the observed depth and framework sync frame number (int64) from a
caller-supplied app-owned result snapshot. Absent, per-frame control,
unknown, and converging are not interchangeable. Negative sentinels never
turn into large unsigned frame numbers. The API makes no capture requests
and does not infer that a setting took effect from queue depth or wall time.

Source: [AOSP NDK request and synchronization tags](https://android.googlesource.com/platform/frameworks/av/+/master/camera/ndk/include/camera/NdkCameraMetadataTags.h).
The Android fixture checks only static virtual-camera metadata; result-only
values are exercised by host tests, not live camera capture.


### Standard-resolution sensor coordinate bounds

`sensor_arrays()` separates full pixel dimensions, corrected active
bounds, and pre-correction active bounds. Missing tags remain absent.
The native rectangle is `(left, top, width, height)`, not an Android
Java Rect's edge list. Rust validates positive extents, checked edge
arithmetic, full-array containment and nesting when the related tags are
present, then exposes half-open membership and translation into the
same region's zero-based coordinates. Translation is not optical
distortion correction and does not map a raw pixel to a corrected one.

The tag IDs and C types are checked against NDK r27c. See the
[NDK camera metadata reference](https://developer.android.com/ndk/reference/group/camera)
and [AOSP camera characteristic geometry](https://android.googlesource.com/platform/frameworks/base/+/HEAD/core/java/android/hardware/camera2/CameraCharacteristics.java).
The disposable virtual-camera probe copies static native metadata and
verifies advertised geometry and the boundary conversion without
opening the camera or starting a capture session.


### Preflight manual exposure, ISO and frame-duration bounds

`manual_sensor_limits()` reads typed exposure and sensitivity ranges,
maximum frame duration and maximum analog ISO from native static
characteristics. `assess` distinguishes a known out-of-range request
from incomplete static limits. It compares the target frame duration
to its exposure and an optionally known selected-stream duration.
It does not submit requests, adjust camera state, guarantee support for
manual mode or enforce a particular realized sensor setting.

The ABI checks the exact four tag IDs from NDK r27c. The interpretation
comes from the [NDK camera contract](https://developer.android.com/ndk/reference/group/camera)
and [AOSP's sensor metadata definitions](https://android.googlesource.com/platform/system/media/+/master/camera/docs/metadata_definitions.xml).
Unit tests cover independently missing limits and boundary cases; the
virtual-camera fixture checks static values survive metadata ownership
handoff without opening a capture session.


`preflight_manual_sensor` additionally distinguishes a missing or
negative public MANUAL_SENSOR capability, verifies the exact advertised
output stream, and applies any known minimum duration before assessing
the target. Capability values are from the
[Android public request metadata contract](https://developer.android.com/ndk/reference/group/camera#acamera_metadata_enum_acamera_request_available_capabilities).
A positive preflight does not mean a real configured session including
other streams will accept the request. The emulator fixture checks
static reads and a deliberately invalid target without attempting capture.

### Preflight camera zoom without opening a capture session

`CameraMetadataRef::zoom_capabilities` keeps the optional API 30
`CONTROL_ZOOM_RATIO_RANGE`, digital-crop maximum, and cropping type separate.
An explicitly advertised zoom ratio can widen the field of view below 1×.
`plan_centered` prefers that control and reports requests outside its range,
rather than quietly switching controls. When only a digital crop limit is
available, it computes `[left, top, width, height]` relative to the active
array, whose own top-left corner is `(0, 0)` (`ACAMERA_SCALER_CROP_REGION`
uses that coordinate system), so the neutral 1× crop is `[0, 0, w, h]` and
the offset of the active array inside the pixel array is not added. Retained
dimensions are rounded up. Pass the camera's correct
coordinate domain for the chosen distortion-correction mode. A device may
adjust the suggested crop, and a ratio plan is not a freeform crop request.
Nothing is submitted to Camera2, and missing metadata is not invented.

[Android CameraCharacteristics](https://developer.android.com/reference/android/hardware/camera2/CameraCharacteristics#CONTROL_ZOOM_RATIO_RANGE)
and [NDK camera metadata tags](https://android.googlesource.com/platform/frameworks/av/+/refs/tags/android-15.0.0_r1/camera/ndk/include/camera/NdkCameraMetadataTags.h)
describe the two controls. Host tests cover sub-1× zoom, missing/malformed
metadata and odd-sized centered crop; the emulator proof uses static
metadata from the disposable virtual camera, not physical optics.

### Standard-resolution optical intrinsics

`CameraMetadataRef::lens_intrinsics` reads the optional NDK
`ACAMERA_LENS_INTRINSIC_CALIBRATION` tuple: horizontal and vertical
focal lengths, optical center, and skew. Rust requires exactly five
finite values and positive focal lengths; a missing tag is not an
invalid tag. The typed value projects normalized camera coordinates
to continuous, zero-based pre-correction active-array pixels and
inverts the same pinhole matrix. It neither clamps to sensor bounds
nor applies lens distortion, pose, crop, display rotation, or the
maximum-resolution mode. It provides neither depth nor a final
processed-frame coordinate.

The synthetic fixture exercises skew and exact forward/inverse
coordinates. The virtual-device fixture separately observes whether
the app can read native lens calibration and verifies its presence or
absence survives metadata copying. The APK requests no CAMERA permission;
missing metadata is not evidence that the virtual hardware lacks calibration.
If present, the fixture checks that the origin maps to the optical center.
No camera is opened.

Sources: [Android CameraCharacteristics lens intrinsics](https://developer.android.com/reference/android/hardware/camera2/CameraCharacteristics#LENS_INTRINSIC_CALIBRATION),
[public NDK camera tag contract](https://developer.android.com/ndk/reference/group/camera)
and the NDK r27c header's `ACAMERA_LENS_INTRINSIC_CALIBRATION`.

### Static lens pose and optical center

`CameraMetadataRef::lens_pose` copies the independently optional NDK lens
rotation, lens optical center, and pose reference. The quaternion uses the
NDK's [x, y, z, w] order from Android sensor axes to camera-aligned axes.
The optical center is a position in meters relative to the reported origin,
not a transform translation vector. Neither is normalized or applied.

Keep an absent pose reference separate from an explicitly undefined one.
In particular, an undefined origin can accompany a default rotation and
zero center that do not describe measured calibration. Unknown reference
values are preserved. Metadata that the platform withholds remains absent;
the method neither opens a camera nor asks for CAMERA permission.

Sources: [pinned AOSP NDK camera tags](https://android.googlesource.com/platform/frameworks/av/+/1b80a837079e1831d3f8256f4c01b3b9425b561a/camera/ndk/include/camera/NdkCameraMetadataTags.h)
and [Camera2's pose reference contract](https://developer.android.com/reference/android/hardware/camera2/CameraCharacteristics#LENS_POSE_REFERENCE).
This is static metadata, not live calibration or validation of a physical lens.

When rotation and center are available and the reference is explicitly
primary-camera or primary-gyroscope, `sensor_pose_transform` prepares the
normalized matrix once. For a point already expressed in that exact origin
and axes, `reference_to_camera` applies rotation after subtracting the
reported optical center. The inverse transposes the rotation and restores
the center. This is entirely in meters; it neither projects pixels nor
applies distortion. Reference kinds alone do not prove two cameras share
the same exact origin. Automotive, undefined, unknown, and absent origins
are deliberately not accepted. The round trip is tested with synthetic values.

### Legacy lens warp: corrected output to source sample

`CameraMetadataRef::legacy_lens_distortion` reads the Android API 28
`ACAMERA_LENS_DISTORTION` five-coefficient fit, not the deprecated
`LENS_RADIAL_DISTORTION` six-coefficient model. This fit has three radial and two
tangential coefficients in Android's order. It is deliberately separate
from model-specific calibrations: newer cameras can use another actual
lens model, and an available legacy fit is not evidence of that model.

`CameraLegacyBrownConrady::corrected_to_source` computes the normalized
source location for a corrected normalized output sample. It evaluates
the radial polynomial directly and rejects non-finite coordinates or
results. It does not invert the warp, sample pixels, or compensate for
crop, preview rotation, or active-array offsets. It is not a drop-in
copy of OpenCV's five-coefficient array, whose parameter order differs.
The virtual fixture checks an analytic synthetic warp and separately
verifies whether the optional native fit is visible to the permission-free
app after metadata copy, without opening the camera.

References: [Android legacy lens distortion](https://developer.android.com/reference/android/hardware/camera2/CameraCharacteristics#LENS_DISTORTION),
[OpenCV 4.13 calibration parameter ordering](https://docs.opencv.org/4.13.0/d9/d0c/group__calib3d.html),
and the NDK r27c tag `ACAMERA_LENS_DISTORTION`.

### Compose pinhole intrinsics with the pre-correction sensor origin

`CameraSensorArrays::unproject_pre_correction_pixel_center` converts a
full-sensor integer pixel index to its continuous center within the
pre-correction rectangle before applying the inverse pinhole matrix.
Coordinates outside that half-open rectangle are refused. The reverse
`project_pre_correction_sensor` returns full-sensor continuous pixel
coordinates without rounding to an index. Both methods require the
pre-correction region and deliberately ignore the separate corrected
crop. They do not apply distortion, a physical camera pose, preview
rotation, or a processed output buffer transform.

Host tests keep the corrected and pre-correction origins distinct,
exercise nonzero skew, and check rounding at the exclusive edge. The
Android fixture uses synthetic intrinsics with virtual-camera geometry;
it neither claims native calibration availability nor opens a camera.
See the [Android pixel-center and coordinate-origin contract](https://developer.android.com/reference/android/hardware/camera2/CameraCharacteristics#LENS_INTRINSIC_CALIBRATION).

### Check HDR profiles before composing a capture request

`dynamic_range_profiles()` validates Android's native triples without
allocating and distinguishes a missing characteristic from a malformed
map. The standard SDR profile has no explicit row: like Android 15's
framework, the Rust view derives its peers from the advertised 10-bit
profiles. A zero peer bitmap imposes no constraint for an advertised
profile; unknown single-bit profiles remain readable when advertised.
Conflicting or duplicate rows and references to unadvertised peers fail
closed. A profile is always compatible with itself. The extra-latency
field is a metadata hint, not a performance measurement.

Call `check_request` to reject mixed-range requests that violate these
static profile constraints. A fit does not guarantee a size, format,
frame rate, or whole capture session is supported. The implementation
does not open a camera or read any image. Host cases cover synthetic HDR
mixtures; the software-camera fixture only compares what its own
characteristics report before and after copying the metadata.

References: [public NDK camera metadata](https://developer.android.com/ndk/reference/group/camera)
and [AOSP Android 15 DynamicRangeProfiles](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/hardware/camera2/params/DynamicRangeProfiles.java).

### Obtain one app-visible camera ID list

`visible_ids()` calls the NDK camera manager once, then owns the returned
allocation with its matching NDK destructor. The count is checked before
the pointer table is borrowed (at most 256 entries); strings are only
borrowed as opaque C strings and are never logged by the library. A
successful non-null empty list is a valid snapshot. It is not an
availability monitor, a permission request, a physical camera guarantee
or an attempt to open a device. The virtual-camera fixture checks its
independently selected ID remains in the list after destroying the manager.

References: [public NDK manager](https://developer.android.com/ndk/reference/group/camera#acameramanager_getcameraidlist)
and the [pinned AOSP native manager](https://android.googlesource.com/platform/frameworks/av/+/648703351fd78c1704fa413c0f375198e36039d1/camera/ndk/NdkCameraManager.cpp).

### Observe readiness for one selected camera

`subscribe_availability(id)` borrows the app's camera manager and yields
the latest public readiness hint for that exact caller-chosen ID. The
initial state is unknown until Android reports it. Changes are coalesced;
the library neither retains the callback's ID after return nor reveals
which app or policy caused a state change. Readiness isn't permission or
a guarantee that the next open will succeed. No camera is opened.

The native callback has a never-reused opaque registration key. The
registry entry is invalidated before unregister; a queued event can
never dereference a freed Rust object, and a callback already in progress
holds only an independent Arc to inert state. Explicit close reports
platform failure; Drop attempts the same cleanup. The API 35 fixture
checks fresh initial delivery across two subscriptions on a virtual
camera without opening it.

References: [NDK availability callbacks](https://developer.android.com/ndk/reference/group/camera#acameramanager_registeravailabilitycallback)
and [pinned AOSP queuing and unregister semantics](https://android.googlesource.com/platform/frameworks/av/+/648703351fd78c1704fa413c0f375198e36039d1/camera/ndk/impl/ACameraManager.cpp).

### Wake an app-owned Looper without polling the camera

Opt in with `subscribe_availability_with_events`. The selected state is
updated before signaling a private nonblocking eventfd. Duplicate its
FD into an app-owned native Looper and use `take_status_change` on the
original subscription to drain wakeups and read the latest hint. Unrelated
IDs and consecutive identical states do not add notifications. Full
counters are already readable; callbacks never wait for a receiver.
No event channel is created by the original snapshot-only subscription.

The counter can coalesce changes and does not indicate exact callback
counts. Remove the duplicate FD from the Looper before closing the
subscription; eventfd does not signal EOF when a sender is dropped.
The virtual camera fixture verifies an actual readiness wake on a new
Rust worker's [Android NDK Looper](https://developer.android.com/ndk/reference/group/looper)
and detaches it, without opening a camera or measuring hardware latency.

### Static logical multi-camera membership

`CameraCharacteristicsSource::logical_topology` asks the Android 29+
public NDK symbol for one selected camera. An unavailable symbol is
distinct from Android reporting no logical multi-camera. Android retains
the backing ID array only for the static metadata lifetime; Rust validates
the bounded output and owns copies of the opaque IDs before releasing the
metadata. The result is not a list of independently openable cameras,
does not promise simultaneous streaming, and does not open a sensor.

References: [NDK camera metadata header](https://android.googlesource.com/platform/frameworks/av/+/754a4310b132681592fa9ed8d449b9953795056b/camera/ndk/include/camera/NdkCameraMetadata.h#246)
and [AOSP static metadata implementation](https://android.googlesource.com/platform/frameworks/av/+/f2932a0f98939eda48a429e8a29c2c82025e8527/camera/ndk/impl/ACameraMetadata.cpp#481).

### Concurrent camera pair preflight

`Env::camera_pair_advertisement` uses the public API 30
`CameraManager.getConcurrentCameraIds` list. Both requested IDs have to
occur in the same advertised set. It does not combine entries, disclose
unrelated camera IDs or touch either device. This differs from logical
camera membership. It is only a current advertisement: exact streams,
device availability and concurrent use by different apps are separate
concerns. See [Android CameraManager](https://developer.android.com/reference/android/hardware/camera2/CameraManager#getConcurrentCameraIds())
and [Android 15 CameraManager source](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/hardware/camera2/CameraManager.java#L320-L359).

### Mandatory concurrent stream templates

`Env::mandatory_concurrent_camera_streams` queries only the public API 30
`SCALER_MANDATORY_CONCURRENT_STREAM_COMBINATIONS` characteristic of one
selected camera. Null, an empty array, missing service and pre-API 30
remain distinct. The owned Rust snapshot preserves row boundaries,
input/output role, repeated stream slots and each slot's ordered sizes.

`find_listed_output_row` matches the complete output multiset in one
output-only row, assigning each request to a different slot. It does
not combine rows or treat a repeated format as one reusable slot. It
does not start a camera, create a session, or decide that two cameras'
particular configurations are simultaneously supported. Even a smaller
listed size may need a platform session check; no runtime guarantee is
inferred. Missing or unmatched data does not prove lack of support.

See [the concurrent characteristic](https://developer.android.com/reference/android/hardware/camera2/CameraCharacteristics#SCALER_MANDATORY_CONCURRENT_STREAM_COMBINATIONS)
and [Android 15 size-list semantics](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/hardware/camera2/params/MandatoryStreamCombination.java#L240-L253).

### Selected camera readiness and access-priority hints

`subscribe_availability_with_priority_events` opts into the API 29
extended NDK callback and uses the existing private Looper FD.
`take_changes` distinguishes readiness of the selected camera ID from
Android's unscoped access-priority hint. Priority is not app identity,
occupancy, a changed permission, or proof the camera is openable. It
does not update the selected readiness state or try to open a camera.
Both signals can independently coexist in a drained batch. No physical
camera callback is registered. Unregister the matching table before
releasing the manager, and don't read the duplicate polling FD directly.

The NDK API 29 layout leaves six trailing pointer slots reserved. API 30
uses two of those for optional physical callbacks without growing the
structure. The bridge leaves both fields and all remaining reserved
entries null. See [original Android NDK extension ABI](https://android.googlesource.com/platform/frameworks/av/+/1210f45ea764f0d186e55a19c068283a4ff6cfac%5E1..1210f45ea764f0d186e55a19c068283a4ff6cfac/)
and [NDK r27 header](https://android.googlesource.com/toolchain/prebuilts/ndk-darwin/r27/+/refs/heads/androidx-room-release/toolchains/llvm/prebuilt/darwin-x86_64/sysroot/usr/include/camera/NdkCameraManager.h#333).

### Preflight AE, AWB and AF metering regions

`CameraMetadataRef::metering_limits` reads the three independent NDK
capacities in AE, AWB, AF order. An absent tag is not a zero limit.
`CameraMeteringLimits::encode_regions` validates the selected control's
count, the declared zero-based coordinate space, every half-open
rectangle, and its weight before writing any request words to caller
storage. It writes `[left, top, right, bottom, weight]` for each region.
Choose the applicable active array for the request's distortion/zoom
and pixel mode; this layer does not convert view coordinates, silently
clip rectangles, modify requests, or open a camera. An empty list is
not a reset command.

The disposable fixture compares independently mapped public Camera2
counts with NDK metadata, verifies the permitted edge or rejected zero
capacity, and checks the copied metadata again. No capture is performed.

References: [AOSP NDK metering tag layout](https://android.googlesource.com/platform/frameworks/av/+/46d5355af96d582b81d6fae0ff1d3ceb745863f5/camera/ndk/include/camera/NdkCameraMetadataTags.h)
and [Camera2 synthetic maxima mapping](https://android.googlesource.com/platform/frameworks/base/+/8da2e133e4bd25881529b1d3b6534e578ef6502a/core/java/android/hardware/camera2/impl/CameraMetadataNative.java).

### Automatic exposure and white balance locks

`auto_lock_capabilities` copies the two documented native availability
bytes and preserves missing versus explicit false. When a caller
requests a lock or unlock explicitly, the conservative planner requires
affirmative advertised support for that control. Omitted controls leave
their request entries untouched. The plan has up to two exact one-byte
entries and does not open a camera or apply a request. A camera session
still has to choose compatible AE/AWB modes and observe its results;
this preflight never proves convergence or a physical lock.

Host tests cover invalid tag types/values, no-partial-output refusals
and exact request tags. The API 35 test compares the same virtual
camera's availability to Camera2 without capture, then checks request
bytes for supported controls. No physical camera or permission was used.
See [NDK camera metadata](https://developer.android.com/ndk/reference/group/camera),
[AE lock](https://developer.android.com/reference/android/hardware/camera2/CaptureRequest#CONTROL_AE_LOCK)
and [AWB lock](https://developer.android.com/reference/android/hardware/camera2/CaptureRequest#CONTROL_AWB_LOCK).

### Video and optical stabilization

`CameraMetadataValues` lists are copied into two bounded mode catalogs:
electronic/video and optical. Unknown byte values are retained as
metadata, not guessed into supported controls. The request planner
checks each explicit mode against its exact list and refuses an
explicit optical choice with preview stabilization because preview can
override OIS. Other explicitly advertised modes are not proof that
their combination or a given stream will stabilize frames. No camera
session is created or request applied by this preflight.

On API 35 the same virtual camera is queried through Camera2 and NDK;
ordered mode bytes and optional absence match, and supported OFF
entries are checked. The conflict and unsupported paths also have
host tests. No capture or physical stabilization is tested.
See [Camera2 video stabilization](https://developer.android.com/reference/android/hardware/camera2/CaptureRequest#CONTROL_VIDEO_STABILIZATION_MODE)
and the [NDK optical stabilization contract](https://developer.android.com/ndk/reference/group/camera).
