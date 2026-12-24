# App-owned direct hardware-buffer CPU reads

`HardwareBufferUsage::CpuReadWrite` requests the NDK's CPU read/write
usage at allocation. A write-only allocation is refused before a read
lock. The read guard exposes only initialized rows of a single-layer
packed image, not native stride padding. Each lock is balanced with one
native unlock; a native unlock failure prevents reusing the Rust owner.

A caller can explicitly use `try_lock_read_after` to query an existing
sync-file without waiting. Pending returns no lock, and failed or unknown
status returns an error. After a successful fence status, the native
lock may still incur platform work. The caller must ensure that all bytes
are initialized, that every writer for this exact allocation is covered
by the dependency, and that no native access overlaps the CPU read. The
library does not infer such pairing, wait on arbitrary fences, import
external buffers, or read another app's output.

References: [Android public hardware buffer ABI](https://developer.android.com/ndk/reference/group/a-hardware-buffer)
and [AOSP lock implementation](https://android.googlesource.com/platform/frameworks/native/+/5549004ed039df3f9efc5bc7d203fa68806266c8/libs/nativewindow/AHardwareBuffer.cpp).
The native fixture writes a small deterministic image and checks exact
visible rows across an unlocked/relocked app allocation. It also checks
the ordinary ready-fence branch where a real completed test fence exists.
It does not claim a GPU producer or an unsignaled/deadline test.


An optional stricter lock uses `AHardwareBuffer_lockAndGetInfo` on systems
that expose API 29's symbol. Rust compares the actual CPU mapping's
reported byte stride and pixel size before exposing even one byte. A
successful lock that reports inconsistent geometry is immediately
unlocked. It does not silently fall back to interpreting unknown geometry.
The fixture verifies the same exact generated rows if the mapper reports
a matching byte layout. It reports the missing symbol or the documented
unsupported mapper result separately, without claiming measured geometry
on those systems.


`allocation_support` queries Android's optional API 29 allocator capability
using the same checked description as allocation, including exact dimensions,
format and usage flags. Distinguish no API, rejected combination and supported
combination. A supported result does not reserve memory or guarantee a later
allocation or native texture import. CPU read/write plus GPU sampling/render
combinations can be requested explicitly; their synchronization still belongs
to the caller. The fixture only queries and then allocates its own common
CPU-readable RGBA combination.

### Own Java hardware-buffer descriptor handoff (API 26+)

`Env::retain_app_hardware_buffer` accepts only the app-supplied JNI
HardwareBuffer type. The public NDK conversion returns a **borrowed**
native pointer. Rust acquires a reference while Java keeps the original
open, and releases only its own reference on Drop. The returned owner
exposes descriptor metadata but not the pointer, a CPU lock, pixels,
or GPU import. A descriptor stride is not a mapped byte layout.
Callers must serialize the handoff against Java close.

References: [NDK hardware buffer JNI ownership](https://developer.android.com/ndk/reference/group/a-hardware-buffer#ahardwarebuffer_fromhardwarebuffer)
and [AOSP hardware-buffer JNI implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-mainline-mediaprovider-release/native/android/hardware_buffer_jni.cpp).
The isolated ART fixture rejects a wrong JNI type, retains its own
synthetic buffer from Java, closes the Java owner, then reads the
original descriptor from Rust and releases the native ref. It does
not map the buffer or capture anything.

### Compare allocation identity without mapping pixels

On API 31+, `AHardwareBuffer_getId` gives comparable identity for the
Rust allocation, a retained app Java HardwareBuffer, and a borrowed native
reader buffer while its frame stays live. `allocation_id()` returns `None`
when the symbol is unavailable. The typed ID is an equality token, not an
owning handle: it does not pin a buffer, identify a frame, imply producer
completion, or authorize access. Keep the original ownership/fence rules.
No raw identifier is exported or logged by these wrappers.

The ART fixture compares two retained views of one allocation, a separate
same-size native allocation, the retained view after the original Java
owner closes, and the original Rust allocation with a new native view of
its Java export. It does not map or inspect pixels.

References: [Android NDK hardware buffers](https://developer.android.com/ndk/reference/group/a-hardware-buffer)
and [AOSP native implementation](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/libs/nativewindow/AHardwareBuffer.cpp).

### Invalidate app GPU import caches when a YUV reader retires a buffer

`YuvConsumer::attach_buffer_removals` registers the public API 26 native
listener before feeding an app-owned producer. The callback reads only
the allocation identity before Android releases its temporary reference,
then signals a pollable bounded inbox. No Rust application callback runs
on the Android listener thread. Drain the inbox on the application's
graphics owner. An ID allows targeted eviction; overflow, a contended
inbox, a missing pre-31 identity, or listener closure requires invalidating
the whole cache for this reader. Teardown still needs the app's usual
graphics completion fences before reclaiming any import.

The synthetic AVC fixture observes the original slot's eviction after the
app's decoder disconnects, and verifies explicit unregister wakes/invalidates
the stream. It handles only the disposable decoder's app-owned reader and
does not capture anything.

References: [NDK BufferRemovedListener](https://developer.android.com/ndk/reference/struct/a-image-reader-buffer-removed-listener)
and [AOSP NDK ImageReader](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/ndk/NdkImageReader.cpp).

### Acquire a YUV slot without waiting inside ImageReader

On API 26+, `YuvConsumer::try_next_async` returns an optional
`PendingYuvFrame`. It exposes the producer sync-file as a borrow for
polling, not the image, hardware-buffer handle, or pixel planes. Only
`try_into_ready` can return an `AppYuvFrame`, and then only if no fence
was needed or the actual native fence reports success. A pending fence,
producer error, or query failure returns the original pending owner.

Dropping an unpromoted slot forwards its own producer fence as the release
dependency; it does not mark that producer successful. The native
implementation treats descriptor zero as no release fence. On the rare
fd-zero path, Rust atomically moves the dependency to a reserved positive
descriptor before exposing the guard. If the platform cannot provide a
usable dependency because of a descriptor-capacity or resource failure,
the reader fails closed instead of recycling the unprotected slot.
AOSP can legitimately call `dup(-1)` for a no-fence producer. On successful
image acquisition this sends `-1` with `EBADF` and must be treated as the
documented no-fence result, not as a failure of a live descriptor. Its outstanding slot remains with the reader until
teardown. The existing synchronous API remains available, and async FIFO
acquisition does not silently discard earlier images.

The app-owned synthetic AVC check verifies empty-queue acquisition,
promotion of the decoded image, pixel contents, and normal reader
eviction. It separately logs whether the simulator actually supplied a
producer fence; the no-fence case is not evidence of a real fence wait.
A separate cancellation phase discards three actual decoded images without
promotion on a dedicated reader that allows two outstanding image leases,
without asserting a count of physical allocations. The fixture logs how many of those
images actually carried producer fences, rather than inferring that every
discard exercised fence forwarding.

References: [NDK image-reader ABI](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/ndk/include/media/NdkImageReader.h)
[AOSP reader acquire/release implementation](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/ndk/NdkImageReader.cpp),
and [AOSP Fence::dup](https://android.googlesource.com/platform/frameworks/native/+/65a1504/libs/ui/Fence.cpp).

The independent API 34+ ART producer probe also uses public SDK EGL and
ImageWriter calls to place an actual offscreen EGL sync-file on one
private YUV image. It requires Rust to receive an actual producer FD,
then validates known image bytes only after promotion. This is a
synchronization correctness fixture, not a throughput measurement. No
hidden Java sync-fence FD constructor or accessor is used.

References: [SDK EGL fence duplication](https://developer.android.com/reference/android/opengl/EGLExt)
and [SDK Image.setFence](https://developer.android.com/reference/android/media/Image#setFence(android.hardware.SyncFence)).

A separate Linux child-process regression forces a private local socket to
occupy descriptor 0, then checks that the reserved positive descriptor
still carries the same data and is close-on-exec. It never alters the
test runner's standard input, and it tests descriptor ownership rather
than claiming a device-generated graphics fence on descriptor 0.

The packed allocation owner records its successful native lock, not only the
temporary Rust guard. Forgetting a guard does not permit reacquisition or use
of the allocation through the library's checked GPU/JNI handoffs. The
allocation releases that remaining lock before its reference on drop.

### Write only a packed-buffer rectangle

`HardwareBuffer::lock_write_region` passes a checked nonempty
`PixelRect` to `AHardwareBuffer_lock`. The Rust guard exposes only
rectangle-relative visible row bytes, as `MaybeUninit`; it offers
neither row padding nor a full-buffer address. The caller must still
have exclusive CPU/GPU access to the *whole allocation* while writing,
and completed synchronization for prior readers and writers. The
guard uses the same synchronous or owned-fence unlock path as a full
write. This is not a cross-app import, partial concurrency contract, or
claim that the platform does less cache work.

The API 35 fixture verifies out-of-bounds refusal without an outstanding
lock, exact in-rectangle rows, and matching sentinel pixels outside the
rectangle after native unlock/relock. See
[NDK AHardwareBuffer_lock](https://developer.android.com/ndk/reference/group/a-hardware-buffer#ahardwarebuffer_lock)
and [pinned AOSP lock bridge](https://android.googlesource.com/platform/frameworks/native/%2B/5549004ed039df3f9efc5bc7d203fa68806266c8/libs/nativewindow/AHardwareBuffer.cpp).

The nonblocking fence check `try_lock_write_region_after` pairs the
scoped write with a borrowed app-owned release fence. A pending fence
does not enter the CPU lock; a failed or unknown fence is not accepted.
The caller must still establish that the fence covers the entire same
allocation. The API 35 EGL test reads a private buffer, obtains a real
completion fence, writes a rectangle with that fence, then reimports and
samples one point inside and one outside. This checks the synchronization
and data path, not GPU/CPU throughput or contention.

A region guard can also `write_strided` from a borrowed producer buffer
whose first byte is the top-left of the patch. The stride is in bytes.
The whole source extent is checked up front, so a later truncated row
does not partially paint earlier rows. Source and destination row
padding are not copied. The last row only requires its visible bytes.
The API 35 CPU fixture compares distinct source rows, a sentinel outside
the destination region, and rejection before writing any row of a
truncated source. It does not claim a measured speedup.

An app can also read just the bytes it initialized through
`HardwareBuffer::lock_read_region`. Only rectangle-relative rows escape
the guard; unlike a full read, the caller does not promise initialization
of other pixels. The platform still receives a normal read lock, so no
regional native mapping or cache savings are assumed. The optional
`copy_to_strided` operation checks the full output extent before copying
visible rows and leaves any destination padding intact. The API 35
fixture writes only one rectangle in a fresh private allocation, then
reads that exact rectangle and verifies unchanged padding and an entirely
untouched short destination.

`try_lock_read_region_after` additionally checks a borrowed synchronization
fence before mapping. A pending or failed fence does not permit access;
its association with the same allocation is the caller's responsibility.
The API 35 EGL fixture clears one scissored rectangle on a fresh app-owned
render target, obtains the GPU fence for that allocation, then confirms
the region on CPU without reading pixels outside the GPU write. This
does not validate physical GPU performance or any external surface.
