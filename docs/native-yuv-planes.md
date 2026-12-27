# Zero-copy YUV 4:2:0 plane views

`Yuv420View` exposes cropped, read-only Y, Cb and Cr without flattening
interleaved chroma. Each plane has independent row and sample strides.
Chroma positions derive from the absolute luma coordinate, preserving the
phase of an odd crop origin. A row contains only active samples: padding,
interleaved neighbors, and nonexistent padding after the last row are not
read. Checked arithmetic validates the largest accessed offset before a
view is built. Native backing storage is represented with
`MaybeUninit<u8>` so forming a view makes no claim that padding bytes were
initialized. The unsafe JNI-free NDK boundary requires initialized active
samples, a live CPU-readable acquired image, and already-resolved producer
synchronization. It owns neither the image nor its reader and must not be
used across their destruction, reuse or mutation.

Native projection accepts YUV_420_888 and YV12 with three logical NDK
planes, unstrided luma and matching chroma strides. A reader requesting
YUV_420_888 may expose the backing YV12 format. Read the logical Y/Cb/Cr
planes, not assumed offsets in the physical layout. Vendor-private formats
are rejected even if the reader reports three planes. Android may return crop
dimensions from its width/height methods while the planes still address the
backing-frame origin. The NDK plane lengths and checked single-sample
footprint remain the hard bounds. A short plane or incompatible crop fails
closed; no color range, matrix, orientation, or sensor latency is inferred.

See the [public AImage NDK header](https://android.googlesource.com/platform/frameworks/av/+/master/media/ndk/include/media/NdkImage.h),
[AOSP image implementation](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/ndk/NdkImage.cpp)
and [AOSP image reader crop handling](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/ndk/NdkImageReader.cpp).
Host tests use synthetic data and the ABI header comparisons do not
substitute for Android YUV runtime acceptance. No camera or image source
is opened by this API.


The disposable Android fixture decodes bundled synthetic AVC into an
app-owned CPU-readable image reader. It compares near, odd-offset and
far-edge values against independent NDK plane data and stride lookup, and
rejects reads outside the visible crop. This uses no camera. Host tests
exercise odd crop origins and actual uninitialized padding independently.


`AppYuvReader` owns the NDK reader and a distinct retained producer-window
reference. Its split borrow gives one app-owned decoder the producer while
the one consumer acquires synchronously, retaining the reader and preventing
a second acquired frame across all image and plane borrows. Drop returns the
image slot exactly once. Old pending frames may be discarded explicitly
using acquire-latest; there is no automatic capture or polling. The
synthetic AVC CI test verifies the reader's safe acquisition, timestamp,
borrowed samples and frame teardown without a physical camera.


The acquired slot can report `AImage_getDataSpace` (API 34+) independently
of requesting CPU samples. An unavailable API, an explicit unknown tag,
and a tag with unspecified components are distinct. The exact tag survives
classification, including future fields and opaque legacy/special values.
Color standards, transfer functions and ranges follow
[the native dataspace header](https://android.googlesource.com/platform/frameworks/native/+/master/libs/nativewindow/include/android/data_space.h).
No default transform or inferred YUV-to-RGB conversion is applied.
The API 34+ smoke gate reads the exact reported tag before and after
sampling the synthetic decoded image. This checks runtime availability and
metadata stability, not that the decoder supplies a specific color tag.


The slot also exposes a borrowed `AHardwareBuffer` with no extra reference.
It does not promise that GPU import is available, does not retain the
buffer beyond the image, and does not register a buffer-removal listener.
For native integrations that track device work, the unsafe
`release_after` method consumes the frame and one native sync fd. The
caller must establish that work for this exact frame is covered by the
release fence; Android receives the image slot and descriptor only once.
No fence matching or hardware timing is inferred. See the
[public NDK media API](https://developer.android.com/ndk/reference/group/media)
and [AOSP queue fence handoff](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/ndk/NdkImageReader.cpp).
The fixture checks the borrowed handle but does not import or sample it.
When the preceding GPU fixture obtains a real native sync-file and proves
it is already signaled, the synthetic YUV path hands that completed fence
back with its slot. No accesses remain pending on this frame. This tests
the native ownership handoff, not GPU sampling or waiting on an unsignaled
dependency for a camera frame. When the native extension is unavailable,
normal synchronous slot release is still exercised.
A release fence whose fd is zero is not forwarded: some AOSP branches
interpret only strictly positive release descriptors as real fences.
Failure returns both the image and the fence unchanged, so the caller
can obtain a fresh descriptor or otherwise establish completion.


`NativeSyncFence::merge` composes two caller-owned native dependencies
into a newly owned sync descriptor via
[libsync](https://developer.android.com/ndk/reference/group/sync).
Neither input is consumed and Rust does not wait in the merge call.
The fixture uses two actual EGL fences, observes combined readiness through
the Looper, checks the originals remain signaled, and uses the completed
merged descriptor to verify the synthetic YUV slot release.


The Android cross-compile acceptance also checks the ownership boundary
with the actual target rlib: one producer and one consumer can be borrowed
together, but a second acquired frame, dropping a frame before its plane,
or closing a reader with a live slot must fail for the expected Rust
borrow-checker error. These tests never open a camera or allocate a device
resource.

## Explicit full-range SDR input

For 8-bit planes known to hold full-range BT.601 or BT.709 samples, pass
`YuvRgbaMatrix::Bt601Full` or `Bt709Full` to the existing caller-buffer
conversion. Full-range neutral luma uses the full zero-to-255 interval,
rather than treating levels 16 and 235 as black and white. The packed
output geometry, caller memory, and crop/padding rules are unchanged.

For metadata from this exact decoded frame, `CodecVideoColor::explicit_sdr_matrix`
selects only an explicit supported standard, SDR transfer and full/limited
range. The previous limited-only helpers still reject full-range
metadata. Neither the matrix nor a full-range flag applies transfer-function
conversion, HDR tone mapping, or infers color from the layout.

Reference: the full-range equations in
[pinned libyuv row conversion source](https://chromium.googlesource.com/libyuv/libyuv/+/d445250d8b5804acba20f10e20463289993715a1/source/row_common.cc).
The emulator test uses synthetic pixels, not camera or codec calibration.

## P010 ten-bit input

Explicit full-range input can select `Bt601Full`, `Bt709Full` or
`Bt2020NonConstantFull` on `P010RgbaMatrix`; full-range luma is 0–1023
and neutral chroma is 512. The source samples remain the upper ten bits
of the little-endian words. Input range is never inferred from chroma
packing, a hardware format, or transfer metadata. No gamut conversion,
linearization, or HDR tone mapping is applied.

The full-range code interval follows the
[ITU-R 10-bit digital representation](https://www.itu.int/dms_pubrec/itu-r/rec/bt/R-REC-BT.2100-2-201807-S%21%21PDF-E.pdf#page=12)
while the numerical matrix remains an explicit caller selection. The
API 35 proof here is synthetic sample math and packed destination words,
not physical camera or codec output.

`P010View` reads app-owned initialized bytes for a full even-sized P010
allocation: luma and a separate, Cb-first interleaved chroma view with
independent strides. It reads little-endian words, uses the upper ten bits,
and preserves chroma phase on odd crop origins. Its fixed-point conversion
writes R10G10B10A2 words directly, preserving an opaque ten-bit numerical
path without an eight-bit intermediate. BT.601, BT.709, and BT.2020
non-constant-luminance limited-range are explicit caller choices, not
inferred from metadata. This API does not implement HDR transfer decoding,
tonemapping, or color adaptation. It does not currently lock a native P010
buffer or assert that Android decoded a P010 frame.

The layout follows [Android ImageFormat P010](https://developer.android.com/reference/android/graphics/ImageFormat#YCBCR_P010)
and [Android's native hardware-buffer formats](https://developer.android.com/ndk/reference/group/a-hardware-buffer).
[libyuv's P010 implementation notes](https://chromium.googlesource.com/libyuv/libyuv/+/32ccd53bb36421bb1e47b1cfa362b9fa6825e82a%5E%21/)
independently confirm the MSB alignment and plane order. The implementation
uses an independently derived fixed-point matrix and tests it against a
floating-point reference with chromatic odd-origin crops.

The separate Android-only `P010HardwareBuffer` owns a private, CPU-only
NDK allocation; on supporting devices, `AHardwareBuffer_lockPlanes`
maps it with a thread-confined exclusive guard. The bridge checks the
returned row and sample strides and the Cb/Cr ordering. It accesses only
visible words, never padding. It does not read any pixel before a
complete successful upload, represent the backing storage with Rust
slices, or infer an external fence from this CPU-only ownership. A failed
unlock poisons the allocation, and forgetting a read guard cannot start
another native lock. The native owner cleans it up on drop.

The binding follows the [AOSP native plane mapping](https://android.googlesource.com/platform/frameworks/native/+/776399cd109d54ed2ac9dfff71a18fbf2a37f5b9/libs/nativewindow/AHardwareBuffer.cpp)
and [Android CTS P010 planar-lock checks](https://android.googlesource.com/platform/cts/+/master/tests/tests/nativehardware/jni/AHardwareBufferTest.cpp).
The disposable smoke uses only generated samples. It distinguishes an
unsupported exact CPU allocation from successful native mapping; the
synthetic conversion still runs independently.
A live `P010HardwareRead` can feed the same fixed-point matrix directly
from the mapped native planes into caller-owned RGB10A2 words, with no
temporary frame or RGB8 conversion. Its fixture checks an odd-origin crop
against the same codes in an independently laid out Rust buffer, and checks
that output padding remains unchanged.

Both a checked P010 byte view and a successfully mapped P010 hardware
read lock can target `HardwareWrite` directly. The destination must be
an exactly sized, exclusively CPU-locked `PixelFormat::Rgba1010102`
allocation; its Android format is `AHARDWAREBUFFER_FORMAT_R10G10B10A2_UNORM`.
The sink writes the four little-endian bytes of each visible pixel, without
initializing or reading row padding, requiring aligned Rust words, or
allocating any intermediate RGB frame. Output channel order agrees with
[the NDK hardware buffer header](https://android.googlesource.com/platform/frameworks/native/+/17a9c62a2e14faabcd54387241c0c1b3e4896441/libs/nativewindow/AHardwareBuffer.cpp)
and [Android's native bitmap format mapping](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-mainline-media-release/libs/hwui/HardwareBitmapUploader.cpp).
The fixture only claims successful native output if the exact destination
allocation is reported as supported and its active bytes round-trip.

`AppYuvReader::new_p010` requests the P010 hardware format and explicit
dataspace through the API 34 native reader constructor. It only configures
an app-owned reader; it does not start a producer. Once a completed slot is
acquired, `view_p010` validates its actual format and each plane's reported
length, then borrows active ten-bit samples until slot release. It never
treats an eight-bit slot as P010 and does not infer a YUV matrix from the
queue's dataspace. A P010 frame source is not verified by creating an
empty reader.

References: [public NDK media header](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/ndk/include/media/NdkImageReader.h),
[Android 15 native format validation](https://android.googlesource.com/platform/frameworks/av/+/refs/tags/android-security-15.0.0_r8/media/ndk/NdkImageReader.cpp),
and [AOSP P010 plane sizing](https://android.googlesource.com/platform/frameworks/av/+/master/media/ndk/NdkImage.cpp).

The ART integration fixture uses the public Android `ImageWriter` only
as a disposable producer of generated ten-bit values. Rust owns the
consumer and verifies timestamp, exact active words, out-of-bounds
rejection, packed output and slot release. The library itself needs no
Java writer, camera, display capture or network.

`DecodedRgbaF16::write_packed_rgba10` is an explicit Rust numeric
projection of already decoded native half-float channels, independent
of whether Android can decode the source directly as packed RGB10.
It rounds the exact binary16 value to the nearest even unsigned
code, clamps each channel, maps NaNs to zero, and leaves row padding
untouched. It does not re-associate alpha, change transfer functions,
or perform HDR tone mapping. No decoder silently calls this method.
See [Android's native bitmap format enums](https://android.googlesource.com/platform/frameworks/native/+/master/include/android/bitmap.h)
and [Khronos packed format reference](https://registry.khronos.org/VulkanSC/specs/latest-ratified/pdf/vkspec.pdf#page=1506).
The host checks every half-float bit pattern; the emulator fixture uses
the app's existing generated PNG, not a real image stream.

A caller with an exact, exclusively CPU-locked `PixelFormat::Rgba1010102`
destination may use `DecodedRgbaF16::write_hardware_rgba10` instead of
creating a temporary packed frame. It validates the geometry and mapped
output span before writing only active bytes; the app still owns the
color interpretation and completion fence. Android maps the matching
packed format to native bitmap storage in
[HardwareBitmapUploader](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-mainline-media-release/libs/hwui/HardwareBitmapUploader.cpp).
The runtime smoke compares a native buffer readback to separately
projected words, without activating a display or GPU consumer.

`NativeF16ImageDecoder::decode_hardware` can write the first frame
directly into an exact-size `PixelFormat::RgbaF16` CPU lock on an app-owned
Android hardware buffer. It checks native allocation format, visible
stride, alignment and output budget before the platform call and returns
its original color and alpha metadata. This never projects to RGB10 or
RGBA8 implicitly. The optional runtime smoke compares active binary16
bits with a separate decode of its own generated PNG16. The matching
[Android native allocation ABI](https://android.googlesource.com/platform/frameworks/native/+/17a9c62a2e14faabcd54387241c0c1b3e4896441/libs/nativewindow/include/android/hardware_buffer.h)
can still be refused by the platform for the requested dimensions and usage.
