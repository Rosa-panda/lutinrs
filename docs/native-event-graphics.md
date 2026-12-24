# Direct NDK event loop and graphics buffers

These modules expose low-level Rust ownership boundaries, not a UI
framework. They use only public Android NDK ABI and app-owned resources.

## Native event loop

Create a dedicated native worker before enclosing an ALooper. The
constructor refuses an existing thread Looper; it cannot steal events
from NativeActivity or the Java main Looper. The owner is thread-confined.
The registration takes an OwnedFd, installs no C callback or arbitrary
data pointer, and returns a loop-qualified monotonically increasing token.
An event is accepted only when both the token and native fd match the
still-registered descriptor. No token reuse, including when the OS
reuses descriptor numbers. Removal gives ownership back to the caller;
on native removal failure the descriptor is kept alive instead of
closing underneath a registration.

The poll-once timeout is explicit, with a structured readiness bitmask.
A cross-thread wake handle owns a shared native reference and separately
publishes a wake generation because ALooper's native result may be a
ready descriptor or timeout even when woken. Dropping the owner stops
accepting wakes and removes owned registrations; the NDK's thread
association still ends at thread exit.

[Public ALooper contract](https://developer.android.com/ndk/reference/group/looper),
[ndk-rs looper implementation](https://github.com/rust-mobile/ndk/blob/ndk-0.9.0/ndk/src/looper.rs)
and [AOSP Looper](https://github.com/aosp-mirror/platform_system_core/blob/android-15.0.0_r1/libutils/Looper.cpp)
inform the design. Compile-only header comparison across four ABIs
checks poll and event constants, signatures and callback type. The
disposable Android fixture uses a local Unix socketpair and an isolated
worker, observes readiness, returns the owned descriptor, verifies a
stale token and actual cross-thread wake. No network probe or real service.

## Native window producer

ANativeWindow is the producer end of the app's own Surface image queue.
The library can retain a supplied live native window or acquire one
from the app's Java Surface through JNI. These are independent owned
native references; callers must serialize GPU/CPU producers and follow
app Surface lifecycle. The native handle is intentionally available
as a borrowed pointer for EGL/Vulkan interop, not arbitrary ownership
transfer. CPU lock has a unique mutable guard. A checked BufferLayout
distinguishes width, stride in pixels, bytes per row and supported
packed pixel formats. Row memory is MaybeUninit, because the platform
does not promise initialized previous contents. The safe row-copy helper
writes initialized application data without reading or exposing padding.
Posting is explicit and fallible; Drop balances the lock, poison prevents
reusing an uncertain producer after failure. No screen capture or reads
from other windows.

### Fill the required RGBA8888 redraw without a source tile

On an exclusive lock, `WindowBuffer::fill_rgba8888_redraw` initializes
the platform-returned redraw rectangle, or the complete visible frame
on a full lock. It does not allocate a source tile, read old pixels,
touch row padding, or post the buffer. Alpha is copied as supplied;
it is not premultiplied for you. Other formats are refused before writing.
`fill_rgba8888_region` applies a second color to a rectangle within that
redraw. It refuses coordinates outside the buffer or its active dirty
rectangle; it does not initialize the rest of the buffer by itself.

Use the actual dirty bounds, not just the requested region. The
[NDK lock contract](https://developer.android.com/ndk/reference/group/a-native-window#anativewindow_lock)
allows Android to expand it. An offscreen app-owned ImageReader checks
the resulting rectangle and neighboring pixels, not screen presentation.

### Copy the required CPU redraw area directly

Pass a full visible frame with a byte stride to
`WindowBuffer::write_redraw_from_frame`. It validates the complete source
footprint before writing, then copies only the bounds returned by
[ANativeWindow_lock](https://developer.android.com/ndk/reference/group/a-native-window#anativewindow_lock)
without repacking a smaller rectangle. A full lock or a platform-expanded
first redraw writes all visible pixels. Padding on either side is not
copied. See the pinned [AOSP Surface lock/copyback implementation](https://android.googlesource.com/platform/frameworks/native/+/716acde0fa2cd40a587ac88657c1ab48697e4a48/libs/gui/Surface.cpp)
for why the accepted region can differ from the request. The Android
fixture uses a disposable app-owned ImageReader and checks every visible
pixel of the initial and updated RGBA frames; it does not read the screen.

### Read the modes for this Activity's display

`Env::app_display_modes` reads [Display.getSupportedModes](https://developer.android.com/reference/android/view/Display#getSupportedModes())
through direct JNI. It resolves the exact getters once per call, keeps
one element reference live at a time, and returns owned rows in the
platform order. The 256-mode limit bounds bridge work; failure never
returns a partial catalog. Mode IDs, physical geometry and refresh are
reported as provided by Android; the catalog is not an inventory of
connected screens, an active-mode snapshot, or a promise that the system
will switch modes. [Android 15 source](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r5/core/java/android/view/Display.java)
separates the supported array from the active mode. The foreground
emulator Activity compares the Rust catalog with the same SDK query
without requesting a mode or changing the refresh rate.

On API 31+, each mode separately exposes the
[advertised seamless refresh alternatives](https://developer.android.com/reference/android/view/Display.Mode#getAlternativeRefreshRates()).
An empty array is distinct from an unavailable API, and listing a
rate does not mean Android will switch to it. Rust copies the JNI
float-array region into bounded caller storage without pinning Java
elements. The Android fixture compares the advertised arrays against the
SDK and separately checks a nonempty in-process float array, including
signed zero and short-destination refusal.

## Hardware buffer

AHardwareBuffer allocates an independent app-owned single-layer packed
image with the public CPU/GPU usage flags. Rust verifies the negotiated
format, dimensions, stride and requested flags. Native acquire/release
is the lifetime mechanism. Its borrowed pointer is an explicit future
EGL/Vulkan import seam; other GPU/CPU access must be externally
synchronized before locking. CPU writable rows share the checked layout
contract. Unlock can complete synchronously or return an OwnedFd sync
fence; caller must wait or hand it to a native GPU synchronization
mechanism before reuse. No protected-content, cross-process import,
screen capture or other-app access API.

[ANativeWindow reference](https://developer.android.com/ndk/reference/group/a-native-window),
[AHardwareBuffer reference](https://developer.android.com/ndk/reference/group/a-hardware-buffer)
and mature [ndk-rs window](https://github.com/rust-mobile/ndk/blob/ndk-0.9.0/ndk/src/native_window.rs) /
[hardware-buffer code](https://github.com/rust-mobile/ndk/blob/ndk-0.9.0/ndk/src/hardware_buffer.rs)
are the API comparisons. Header layout assertions cover native buffer
and descriptor field offsets, size, usage bits and function signatures
for the four Android ABIs. Host tests check visible-row bounds and
overflow; Android fixture renders a synthetic app-owned producer
buffer and allocates/writes/unlocks its own small graphics allocation.
No GPU performance claim or actual GPU import is asserted yet.

## Native app input queue

A borrowed app-owned AInputEvent view checks type before accessing key
or motion properties. Motion action/index decoding, multiple pointers,
coordinates, pressure and historical event batches use the NDK accessors
without allocation. The view is lifetime-bound and does not log input,
inject events, or inspect other apps. Native Activity queue registration
can attach to a dedicated NativeLooper using a fresh token; the guard
detaches on drop. Queue ownership stays with the app lifecycle. For every
successfully acquired event, Android gets exactly one finish result,
unless the OS pre-dispatches it and takes responsibility back. The
application must not consume a queue already managed by another framework.

[NDK input contract](https://developer.android.com/ndk/reference/group/input),
[ndk-rs event](https://github.com/rust-mobile/ndk/blob/ndk-0.9.0/ndk/src/event.rs)
and [input queue reference implementation](https://github.com/rust-mobile/ndk/blob/ndk-0.9.0/ndk/src/input_queue.rs)
inform exact event lifetime and pre-dispatch semantics. NDK header
checks cover the complete used event/queue signatures; host tests check
action/index decoding. Actual input queue integration remains a separate
native lifecycle acceptance exercise, not system-wide input monitoring.

Window and hardware-buffer write guards also accept a checked complete packed image. A tight stride is transferred with one contiguous copy, while a padded stride touches only visible rows. Host tests compare both layouts and guard padding; no device throughput gain is inferred.

## App-owned native timers

`NativeTimer` binds [Bionic timerfd](https://android.googlesource.com/platform/bionic/+/46cce4899/libc/include/sys/timerfd.h)
for relative one-shot and explicit periodic app deadlines. It uses a
nonblocking close-on-exec descriptor, validates native-width seconds, and
reports the kernel's coalesced expiration count without app-side tick
allocation. Register a duplicate for Looper readiness; consume the count
from the timer owner, not from the duplicate. Disarm clears the old
schedule, and Drop disarms even when the Looper still holds a duplicate.
Monotonic excludes suspend, while BootTime counts it; neither clock wakes
the device. `TimerDeadline` tags an absolute elapsed timestamp with its clock
domain. `arm_at` rejects mismatches and schedules the kernel deadline
directly, rather than recalculating a delay after app work. This is not a
realtime alarm or a scheduling-performance claim. The disposable emulator
validates relative and absolute wake, drain, period interval and disarm
without starting a persistent timer.

## App motion-axis projection

Borrowed `MotionEvent::axes_into` projects current or historical touch,
stylus, scroll, relative-motion or controller axis values into caller-provided
storage. All bounds are checked before any output write. It preserves the
pointer ID, timestamp, tool type and event-level source/button bits, without
allocating a vector or extending the event lifetime. Android can report zero
for unreported axes, so this is not hardware-capability detection. This API
only reads input events already delivered to this app.

The independent emulator fixture attaches its own NativeActivity input queue
to its main Looper, finishes only its own events, validates three motion
axes against the standard pointer view, checks an invalid index leaves
output untouched, and requires synthetic down/up in the same instance. It
does not record coordinates or install an input service.

### Observe native display cadence (API 30+)

Use `NativeRefreshSubscription` on an ART-attached thread with an Android Looper to
receive the current native vsync period and later changes. After the app
dispatches Looper events, `latest` reads the most recent period and
`try_take_change` consumes one coalesced update. This does not request any
display change and the period is not the application's measured frame rate.

One active registration per thread is supported. The JNI environment is a
lifetime witness; the Rust subscription only calls public NDK functions.
[AOSP registration](https://android.googlesource.com/platform/frameworks/native/+/refs/tags/android-security-15.0.0_r8/libs/gui/Choreographer.cpp)
can otherwise attach a native worker internally. Callbacks only copy a
number into a thread-local mailbox; they never run application code.
Drop invalidates the old token before unregistering the exact callback.
The disposable emulator fixture subscribes, receives the initial period,
unregisters and repeats without changing the display mode. The
[NDK registration contract](https://developer.android.com/ndk/reference/group/choreographer#AChoreographer_registerRefreshRateCallback)
defines callback delivery and removal.

### Coalesce native worker notifications

`NativeEventCounter` creates one app-owned nonblocking
[Bionic eventfd](https://android.googlesource.com/platform/bionic/+/e0848bbf/libc/include/sys/eventfd.h).
Register its duplicate with a `NativeLooper`. Worker-owned
`NativeEventSender` values add positive counts; the owner drains their
total in one read. There is no payload queue or Java callback. A full
counter returns explicit backpressure without dropping any previously
added count. The kernel reserves the all-ones value. Dropping the senders
does not signal EOF; arrange shutdown separately.

A worker that owns its wait rather than a Looper can call
`wait_take_cancellable`. It observes two private FDs in one poll
and performs one coalescing kernel read for an accepted batch.
When both are ready in the same observation it returns cancellation
without draining either FD. Resume by explicitly draining the cancel
signal; cancellation arriving after the observation is not a rollback.
See the [Linux eventfd contract](https://man7.org/linux/man-pages/man2/eventfd.2.html)
and [Bionic read implementation](https://android.googlesource.com/platform/bionic/+/4d233147a032374f91a56ad3dda6594cc7c8f2d7/libc/bionic/eventfd.cpp).
The Android fixture checks two cancelled calls, exact retained work
and cancellation counts, and an empty zero-timeout wait.

Host Linux tests use the actual eventfd for concurrent counters, exact
drain and saturation. The disposable Android fixture checks Looper
readiness for two Rust workers totaling seven notifications and a
second empty read. These are correctness checks, not a throughput claim.

A worker can also pass up to eight distinct counters to
`NativeEventCounter::wait_any_cancellable`. A stack-bounded native poll
returns input-position bits for all ready counters in that observation.
Nothing is drained, including on cancellation; the caller chooses which
counts to consume. Aliased inputs and a cancellation FD reused as work
are rejected. The [Android common kernel eventfd implementation](https://android.googlesource.com/kernel/common/+/refs/heads/android15-6.6-2025-10/fs/eventfd.c)
describes readiness based on a nonempty counter. The emulator validates
distinct simultaneous counts and repeated unconsumed observations, not
fairness or wake latency.

### App-owned directory notifications

`NativeDirectoryWatch` watches a caller-opened directory using public
[Bionic inotify](https://android.googlesource.com/platform/bionic/+/c13fb75/libc/include/sys/inotify.h).
Register its duplicate with your Looper and read batches into reusable
scratch storage. The original open descriptor is resolved through the
app's own procfd entry, so changing a path or symlink cannot redirect the
watch to another inode. Names are borrowed without UTF-8 conversion and
rename cookies allow correlation. Watch overflow explicitly requires a
rescan; a move, deletion, unmount or unregistration is reported separately.
It is not recursive and does not scan, modify, or log watched entries.

Host tests cover malformed records, overflow, byte-preserving names and
real local close-after-write. The Android fixture watches only a freshly
created disposable cache directory and checks a matched rename cookie
through the native Looper before removing its own files.

### Stream and atomically publish an app file

`AtomicAppFile` takes an already-open, app-controlled local directory
and one relative entry name. It streams into a new private staging file,
syncs the file, publishes it with directory-relative `renameat`, then
syncs the directory. An existing reader sees the same old inode while new
readers open the replacement. Dropping an uncommitted writer removes its
own staging entry. A process crash can leave a staging file, and a failure
syncing the directory after publication is explicitly reported as
published, not rolled back.

Use this only for local storage controlled by the app. Concurrent writes
to the same entry are last-writer-wins; use application coordination if
you need to prevent that. Tests check reader visibility, staging abort
and successful sync calls on disposable files, not power-loss recovery.
References: [Bionic fcntl](https://android.googlesource.com/platform/bionic/+/3623d80675e5321b92c2d88a7b7ec6bd998d81d5/libc/include/fcntl.h)
and [POSIX rename](https://pubs.opengroup.org/onlinepubs/9799919799/functions/rename.html).

#### Stage a complete file generation by reflink when supported

`AtomicAppFile::begin_app_generation` takes an already-open immutable
app file and a byte budget. On Linux/GNU it requests a bounded
[copy-on-write clone](https://www.man7.org/linux/man-pages/man2/FICLONE.2const.html).
Unsupported and cross-mount requests select a fresh file for the exact
native byte copy. The Android app sandbox can refuse the clone ioctl
even in private app storage; Android selects native copying directly
without attempting that ioctl. Permission, space and other errors from
the selected path fail without publication.
The result identifies the path actually used; neither the source cursor
nor the published name changes before commit. Keep the source stable
during the operation: the non-clone path does not take a concurrent
snapshot. Appending to the private result does not alter the source.

#### Reload after an atomic save

Watch the **directory**, not a previously opened target inode. For a file
written by `AtomicAppFile`, reload when a directory event has the target
entry name and `DirectoryChangeFlags::MOVED_TO`. Reopen the target instead
of rereading an old descriptor. Ignore temporary stage close/delete
events: an aborted write has no move-in event for the destination. Do not
require a matching move-out cookie in the same batch, and do not assume
one notification per save if you only need the latest version.

On `RescanRequired`, reread the current target state; on
`DirectoryChanged`, first re-establish the watch on the intended
directory. A move-in event proves the name became visible, not that the
writer's directory sync finished. Keep `PublishedButUnsynced` distinct
from a failure to publish. The disposable Android fixture exercises an
abort and a successful reload through the native Looper.


### Native work versus elapsed time

`measure_native_work` pairs a monotonic elapsed measurement with Bionic's
calling-thread CPU clock around one synchronous Rust operation. It can help
separate time spent executing from time not spent on that thread, but the
difference is not exclusively I/O or scheduler time. It neither profiles other
threads nor starts a recording; scope work is not delayed on a measurement
error and its return value is always preserved. Nest it inside an app-local
native trace section when both a timeline marker and a local quantitative
sample are useful. See [Bionic clock APIs](https://android.googlesource.com/platform/bionic/+/refs/heads/main/libc/include/time.h).


### Kernel file ranges into private staging

`AtomicAppFile::begin_from_range` copies exactly a validated range of a stable,
app-owned regular file into a new private staging inode via Bionic
[`sendfile64`](https://android.googlesource.com/platform/bionic/+/f45bc14d5497c30bd43e22d025e3b88812b2baa4/libc/include/sys/sendfile.h).
The [Bionic test](https://android.googlesource.com/platform/bionic/+/23bfed2a1/tests/sys_sendfile_test.cpp)
also uses an explicit 64-bit source offset; the
[Linux contract](https://www.man7.org/linux/man-pages/man2/sendfile.2.html) defines
short progress, EOF and the per-call limit. Rust supplies an offset pointer so the
source cursor is unchanged. It retries interruption, rejects premature EOF,
and drops the private inode on any copy failure, including unsupported source
filesystems. There is no automatic buffered fallback and no user-space payload
roundtrip. Filesystem implementations may still copy internally. Use a worker
thread and keep the source range stable; the method does not snapshot a writer.
Commit remains explicit, with the existing sync and rename semantics.

### Rearm readiness without losing descriptor ownership

A dedicated `NativeLooper` can switch an owned descriptor's interest
between read, write and both. `rearm` retires the previous token and
registers the same descriptor under a new token; the transition is not
atomic. On remove failure Rust retains ownership for recovery without
promising Android's internal registration state. If fresh registration
fails after removal, the error returns an owned descriptor. An old token
or a token from another loop cannot rearm a descriptor.

The [public ALooper add/remove contract](https://developer.android.com/ndk/reference/group/looper)
and [AOSP event sequence handling](https://android.googlesource.com/platform/system/core/+/refs/heads/main/libutils/Looper.cpp)
inform the split. The emulator uses a disposable app socketpair with
readable bytes already queued, switches to write-only readiness, switches
back, and verifies the original bytes and absence of retired token lookup.

### Independently owned app MotionEvent copies (API 31+)

`Env::copy_app_motion_event` accepts only a Java MotionEvent already
held by this app and copies it through the public NDK. Its Rust view is
borrowed from the owned copy; Android releases the copy exactly once via
`AInputEvent_release`. The Java original can be recycled after the copy
returns. This is not a queue event: there is no queue dispatch, global
input access, or event injection.

See the [NDK input copy/release contract](https://developer.android.com/ndk/reference/group/input#amotionevent_fromjava)
and [pinned AOSP copy implementation](https://android.googlesource.com/platform/frameworks/base/+/547209805008e837bfdfd2ef43bab7aa2459819c/native/android/input.cpp).
The ART fixture locally constructs a synthetic movement and history,
without dispatch, and checks positions and nanosecond timestamps after
the Java original has been recycled.

### App-owned Java Surface ownership handoff

The API26 import checks that its own JNI reference is an Android Surface
before asking the NDK for an independently acquired native window. The
reverse call creates a local Java Surface which holds its own producer
reference. The Java recipient still calls Surface.release(); a JNI local
reference deletion is not a producer release. Keeping the consumer alive and
coordinating producer access remain app responsibilities. The handoff
does not submit a frame, display anything, or import another app's Surface.

References: [public NDK native-window JNI header](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/android13-mainline-media-swcodec-release/include/android/native_window_jni.h)
and [pinned AOSP implementation](https://android.googlesource.com/platform/frameworks/base/+/76679ead10446fada83de455d976e1ea93b6c5a3/native/android/native_window_jni.cpp).
The ART test round-trips an app-private reader's producer, rejects a wrong
JNI type, and checks the original Rust owner after Java releases its Surface.

### Keep the Java SurfaceTexture consumer alive (API 28+)

`Env::open_app_surface_texture` obtains a strong Java local reference
before opening the native ASurfaceTexture and acquiring its producer.
Rust drops the acquired producer first, then the native wrapper, then
the Java local ref. The app must not explicitly release its Java consumer
or introduce a competing producer during the borrow. The Rust guard
does not attach to an EGL context, acquire a consumer frame, or release
the original Java object.

The [NDK SurfaceTexture contract](https://developer.android.com/ndk/reference/group/surface-texture)
requires retaining the Java reference separately. See also
[Android's native SurfaceTexture tests](https://android.googlesource.com/platform/cts/+/refs/heads/main/tests/tests/graphics/jni/android_graphics_cts_ASurfaceTextureTest.cpp).
The isolated ART test uses a detached app-owned texture, checks the
producer's reported dimensions, and proves that Java can still create
a valid Surface after the Rust guard drops. It never renders or reads
a frame.

The Android-target lifetime fixture also checks that a copied motion event
cannot be released before its borrowed view, and that a producer borrowed
from a SurfaceTexture's wrapper cannot outlive that wrapper. Shared memory
is similarly tested for drop-order protection of the borrowed mapping.
These compile checks complement rather than replace the real ART fixture.

### Select a platform timeline against an app rendering budget

On API 33+, `NativeFrameBudgetTicket::request` accepts an absolute
`CLOCK_MONOTONIC` deadline floor, such as the app's estimated completion
time. In the native callback Rust picks the earliest predicted
presentation among Android's candidates that meet that floor, using the
platform-preferred timeline on a tie. The result is explicitly waiting,
no feasible timeline, or a single-use target; the callback copies only the
selected values and does not retain Android memory or allocate a list.
The original preferred-timeline fast path still reads just one candidate.
The cost estimate comes from the app, not a device-performance claim.

The own-surface fixture first submits an impossible floor, observes an
explicit no-target result, then requests a live monotonic floor and tags
its private SurfaceControl transaction with the selected target. Target,
transaction completion, and actual presentation remain distinct.

References: [NDK Choreographer API](https://developer.android.com/ndk/reference/group/choreographer)
and [AOSP Choreographer contract](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/include/android/choreographer.h).

### Wait on an owned graphics fence without guessing its terminal status

`NativeSyncFence::wait_for_signal` waits on one app-owned native fence
descriptor with a monotonic CPU-side time bound. A zero duration checks
without sleeping; a nonzero budget belongs on a worker, never on the
Android UI or audio callback. Interrupted syscalls recalculate the time
remaining. The Android kernel can make a failed fence readable. The Rust
bridge therefore asks libsync for the terminal status after readiness,
rather than treating a readable descriptor as successful rendering.
Timeout reports `Pending`, not a failed or reusable graphics allocation.

The existing own-GPU fixture verifies this path on real simulator
sync-file descriptors after the Looper observes readiness. Host tests
check timeout and interruption accounting, not actual GPU execution.

References: [public Android libsync](https://developer.android.com/ndk/reference/group/sync)
and [Android common kernel sync-file polling](https://android.googlesource.com/kernel/common/+/b18aa09ef8e78438227d33ab5e938145332e0e03/drivers/dma-buf/sync_file.c).

### Correlate boot-time camera values with monotonic deadlines

`NativeClockCorrelation` brackets two actual `CLOCK_BOOTTIME` readings with
`CLOCK_MONOTONIC` and intersects their plausible offsets. The returned
monotonic interval carries uncertainty instead of presenting an exact offset.
Wide or inconsistent read windows fail explicitly. The observation is valid
only for timestamps collected within the same no-suspend epoch; take a
fresh sample after resume. This is particularly relevant when camera
metadata advertises BOOTTIME but a Surface or audio scheduler uses
MONOTONIC. Use `camera_to_monotonic` to require a declared BOOTTIME
camera source; it rejects camera-local, unknown and missing sources.
`monotonic_to_boot` offers the inverse bound for an app audio timestamp.
Neither method changes a clock, measures physical latency or assigns an
assumed clock domain to a timestamp.

References: [Android elapsed-clock definitions](https://developer.android.com/reference/android/os/SystemClock).


### Producer color tags on a native window

The app-owned `NativeWindow` exposes typed producer color tags and separate
producer and consumer-default queries. The API-28 producer functions and
API-34 consumer getter are resolved from their public `libnativewindow`
provider, with a clear unavailable result when absent. RGB queue checks
reuse the same native calls while preserving their full-frame and drained
queue requirements. Tags describe future queued pixels; they do not convert
the pixels or certify a display gamut. Unknown and vendor-reported readback
values remain exact.

Sources: [public native window dataspace ABI](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/libs/nativewindow/include/android/native_window.h),
[AOSP implementation](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/libs/nativewindow/ANativeWindow.cpp).
The disposable codec fixture applies and clears a tag before generating its
own pixels; the RGBA queue fixture independently verifies image metadata.


### Bracket combined CPU use across app workers

`ProcessCpuSample::now` brackets a current-process Bionic CPU read with
two monotonic reads. A delayed timestamp outside the caller's maximum
sampling interval fails explicitly. The difference of two disjoint samples
gives process CPU time and lower/upper elapsed-time bounds. Equivalent
fully busy cores can exceed one; there is no utilization estimate for a
zero lower elapsed bound. This is not a timing report for a particular
Android performance-hint session or a measurement of another process.

The clock ID is from NDK r27c. Compare [Bionic's own process CPU clock](https://android.googlesource.com/platform/bionic/+/master/libc/bionic/clock.cpp)
and the [Linux clock contract](https://man7.org/linux/man-pages/man3/clock_gettime.3.html).
The Android smoke path includes another private Rust worker and checks
that the process total and elapsed bracket include that actual work,
without drawing any emulator performance conclusions.


`ProcessResourceUsage::snapshot` separately reads current-process
`getrusage(RUSAGE_SELF)` user/kernel CPU, faults, scheduler switches and
the lifetime peak RSS converted from Linux KiB. Deltas reject counter
regression; peak RSS is not a delta or a measurement of live memory.
These counters include all app process threads and are not per-task
attribution. No process/thread selector or scheduling change is exposed.
See [Linux resource accounting](https://man7.org/linux/man-pages/man2/getrusage.2.html)
and [Bionic's syscall declaration](https://android.googlesource.com/platform/bionic/+/master/libc/SYSCALLS.TXT).


### Scope a performance-hint session to live app workers

`with_current_hint_worker` gives an app thread a token usable only
inside that synchronous scope. Nested scoped Rust threads can share a
token without exposing or importing a raw thread ID. `AppHintWorkerGroup`
validates a small nonempty distinct set and holds their scope lifetimes
through native session teardown. All NDK reports remain advisory and
must describe completed application work; no CPU control is exposed.

The [public ADPF createSession contract](https://developer.android.com/ndk/reference/group/a-performance-hint#aperformancehint_createsession)
requires all IDs to belong to the process's own thread group. See the
[AOSP NDK header](https://android.googlesource.com/platform/frameworks/native/+/master/include/android/performance_hint.h).
The emulator fixture proves duplicate rejection and attempts a live
two-thread session. If the emulator refuses to create one, that is
reported explicitly rather than counted as a working device hint.


On API 34, `replace_workers` can move the *same* native session to
a new set of scoped app workers. The new lifetime is assigned only
after `APerformanceHint_setThreads` succeeds. An error closes the
consumed group so a caller cannot keep reporting against uncertain
ownership. No numeric IDs or unsupported foreign worker handles enter
the API. The fixture distinguishes a real replacement from an
unavailable group/API; creating or replacing a hint is not a CPU
frequency or throughput claim.

`tools/validation/check-native-worker-lifetimes.sh` compiles a normal
consumer for the Android Rust target, then verifies the compiler rejects
escape of a worker token, a worker-group session, and a sealed mapping's
borrowed bytes. This checks the actual exposed Rust types rather than
assuming that a lifetime marker creates the intended boundary.

`MotionEvent::axes_batch_into` projects multiple caller-selected current or
historical samples for one pointer in a single bounded call. The caller
provides a flat sample-major axis slice and one native nanosecond timestamp
per sample. Pointer/tool/source/button information is read once. The event
mask fields do not imply a historical button sample. Invalid lengths,
pointer indices or history indices leave both outputs unchanged. The
[NDK input API](https://developer.android.com/ndk/reference/group/input#amotionevent_gethistoricalaxisvalue)
defines the axis and timestamp primitives. The disposable fixture only
reads its own constructed Java event after recycling the original.

`axes_for_pointers_into` also projects several selected pointers in one
pass. Values are sample-major, then caller-selected pointer, then axis;
times are common to all pointers in a sample. The fixture verifies two
distinct pointer IDs supplied in reversed order and exact current and
history coordinates, using only its own constructed motion event.

### Scoped CPU eligibility on a dedicated app worker

`current_worker_cpu_mask` reads the caller's effective kernel affinity.
`with_narrowed_worker_affinity` accepts only a subset of that allowance,
runs synchronous Rust work only after exact readback, and separately
reports whether the previous mask could be restored and verified. The
kernel may intersect the requested mask with a changed Android cpuset.
The bridge never selects a different thread ID and does not set priority,
CPU frequency or scheduler policy. Unwind cleanup is best-effort; use a
dedicated application worker rather than main/UI or platform-managed threads.

See [Bionic Android 15 sched.h](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/sched.h),
[Linux sched_setaffinity(2)](https://man7.org/linux/man-pages/man2/sched_setaffinity.2.html)
and [Linux v6.12 scheduler implementation](https://github.com/torvalds/linux/blob/v6.12/kernel/sched/core.c).
A bounded 1024-bit native-word buffer uses the size-aware API. NDK C
checks verify the prototypes and word representation separately. Do not
infer a processor-performance benefit from an affinity test.

`WorkerResourceUsage` samples `getrusage(RUSAGE_THREAD)` on the calling
worker, distinct from the existing process-wide account. It returns
CPU-time, fault and switch deltas only for the same Rust thread identity,
rejecting two unrelated workers or counter underflow. Per-process peak
RSS is deliberately excluded. The Android fixture takes measurements
before and inside a scoped affinity operation on that same worker, with
no inferred speedup. See [getrusage(2) caller selectors](https://man7.org/linux/man-pages/man2/getrusage.2.html),
[Bionic Android 15 resource ABI](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/sys/resource.h)
and [Linux v6.12 native accounting](https://github.com/torvalds/linux/blob/v6.12/kernel/sys.c).

### Cancel waiting without cancelling GPU work

`NativeSyncFence::wait_cancellable` polls an app-owned sync file alongside
a dedicated `NativeEventCounter`. It returns timeout, cancellation, or the
observed native status independently. If both descriptors are ready in
one poll, cancellation wins without draining the event counter. The fence
remains owned by the caller. Cancelling a worker wait is not completion
evidence, does not cancel GPU commands, and does not permit buffer reuse.
After clearing the counter the caller may wait on the same fence again.
Native readiness still requires checking aggregate status with libsync.

The API 35 fixture creates a real sync file from a private EGL worker's
GPU commands. A completed fence and pre-signalled cancellation counter
are then ready together. Cancellation wins and does not consume the
counter; clearing it allows observing the same fence's successful status.
No throughput, timing, or presentation claim is made.

Sources: [Linux 6.12 dma-buf synchronization](https://www.kernel.org/doc/html/v6.12/driver-api/dma-buf.html),
[Android 15 libsync poll/status](https://github.com/aosp-mirror/platform_system_core/blob/android-15.0.0_r1/libsync/sync.c#L124-L151),
and [Linux eventfd readiness](https://man7.org/linux/man-pages/man2/eventfd.2.html).

### Keep periodic worker deadlines aligned after delayed delivery

`PhaseAlignedTimer` locks an app-owned timerfd to an absolute anchor
and interval in a native elapsed-clock domain. A single counter read
returns the number of expirations, the latest due tick and the next
scheduled tick. This lets an app do one refresh after coalescing rather
than replaying every missed refresh. It never rearms relative to when
the app happened to handle the event. It does not force a renderer to
drop updates, wake a suspended device, or make a deadline hit guarantee.
A duplicated FD is for readiness only: there must be one counter reader.

The API 35 fixture chooses a past anchor on a private worker to produce
multiple expirations and checks the timestamps remain exact multiples of
the original interval after the NDK Looper wakes. The result is not a
jitter, power, or throughput measurement.

Sources: [timerfd expiration counts](https://man7.org/linux/man-pages/man2/timerfd_create.2.html),
[Linux stable 6.12.27 timerfd scheduling](https://kernel.googlesource.com/pub/scm/linux/kernel/git/stable/linux-stable.git/+/refs/tags/v6.12.27/fs/timerfd.c)
and [Tokio 1.48 skip policy comparison](https://docs.rs/tokio/1.48.0/tokio/time/enum.MissedTickBehavior.html#variant.Skip).

A worker can also wait for a phase-aligned batch with a dedicated
`NativeEventCounter`. If both FDs are ready in one poll, cancelling
this wait consumes neither pending ticks nor the event count. Draining
the app's counter and waiting again retains the original cadence.
Stopping the timer itself is separate and clears its unread count.
Timeout, cancellation and an already stopped timer are distinguishable.
An event arriving after readiness has been admitted does not recall
a batch already read. The app owns clearing its event counter.

The Android fixture independently observes timer readability on the
private Looper, signals cancellation, then confirms the same timer still
delivers its pending batch on the original phase after the app drains
the event counter. See [poll(2)](https://man7.org/linux/man-pages/man2/poll.2.html)
and [eventfd(2)](https://man7.org/linux/man-pages/man2/eventfd.2.html).

### Distinguish changed clock epochs from inconclusive overlap

`NativeClockCorrelation::offset_change_since` compares two app
observations from the same boot. Disjoint forward offset ranges bound a
definite increase; wholly backwards ranges are not a valid ordered
pair. Overlapping ranges merely allow the same offset and are not proof
that the device did not suspend. Use a fresh correlation for timestamps
from a new epoch, and do not apply either observation to arbitrary
timestamps from another boot. The method issues no new clock calls.

Host arithmetic tests exercise non-overlap and boundary equality. The
Android fixture compares chronological real private clock observations
without forcing device suspend or making a physical clock claim.

Sources: [Linux elapsed clock semantics](https://man7.org/linux/man-pages/man3/clock_gettime.3.html)
and [Linux 6.12 timekeeping](https://www.kernel.org/doc/html/v6.12/core-api/timekeeping.html).

### Delayed frame notification

`NativeDelayedFrameTicket::request(delay_millis)` posts one timestamp-only
notification on the current native Looper's Choreographer (Android API 29+).
It does not reserve the immediate frame or timeline lane. There is no
public NDK cancellation call: dropping the ticket discards its Rust
observation, but the delayed lane cannot be reused until the OS delivers
the discarded callback. Keep delays short if the same thread must reschedule
frequently. No Rust application data is given to the platform callback, and
nothing reposts automatically. See
[the NDK delayed callback contract](https://developer.android.com/ndk/reference/group/choreographer#achoreographer_postframecallbackdelayed64).
The timestamp is not a presentation receipt.

A CPU producer that renders only a tile can use
`WindowBuffer::write_redraw_from_tile` to avoid retaining a complete
source frame. Its tile rectangle must equal the actual bounds reported
by Android; the pixel bytes and stride start at that rectangle's upper
left. A precomputed smaller request is rejected if Android expands it.
A full lock still requires the full visible window. Bounds and strided
capacity are checked before touching the buffer, and padding is left
untouched. The API 35 fixture compares the tiled update's visible pixels
and first-frame expansion on an app-owned surface, not screen capture
or GPU throughput. See [the NDK dirty-bounds contract](https://developer.android.com/ndk/reference/group/a-native-window#anativewindow_lock).

### Configure swap pacing for the current EGL window

`window_swap_interval_bounds` reads the selected EGLConfig's advertised
limits. `request_window_swap_interval` accepts only values in that range
and checks the current thread still has this exact draw window. It is not
valid for an off-screen pbuffer. The wrapper rejects unsupported values
instead of asking the driver to silently clamp them. It reports EGL
submission, not compositor cadence, physical VSync, or reduced latency.
The bridge does not adjust the application's default interval.

References: [EGL 1.5, buffer posting](https://registry.khronos.org/EGL/specs/eglspec.1.5.pdf#page=88)
and [Glutin 0.32.3 EGL interval implementation](https://github.com/rust-windowing/glutin/blob/v0.32.3/glutin/src/api/egl/surface.rs).
The [Android EGL platform dispatch](https://github.com/LineageOS/android_frameworks_native/blob/8cb588192b3d0d8c0498d562a4a6f56283f1caf9/opengl/libs/EGL/egl_platform_entries.cpp)
is another reason not to treat success as measured timing.

### Wait for any app-owned native completion fence

`NativeSyncFence::wait_any_cancellable` waits on at most eight original
descriptors and returns the lowest ready index in the observed poll,
not the fence that completed earliest in absolute time. Use it when an
app can reclaim one ready resource without waiting for the entire group.
Only the selected terminal status is queried; a signaled fence and an
errored fence are not interchangeable. Cancellation wins in the same
poll and remains available to its owner. No fence is cloned, merged,
or consumed.

See the [Linux sync-file polling implementation](https://github.com/torvalds/linux/blob/v6.6/drivers/dma-buf/sync_file.c#L191)
and [Android libsync wait](https://android.googlesource.com/platform/system/core/+/master/libsync/sync.c).
The API 35 fixture checks cancellation and deterministic selection with
actual app EGL fences; the host mask test checks non-first readiness.

### Validate imported app sync files without duplicating them

`NativeSyncFence::adopt` consumes a caller-owned close-on-exec descriptor
and returns the same owner plus one native status snapshot. An error
returns the unchanged owner through `SyncFenceAdoptionError::into_parts`.
This is useful at Android graphics interop boundaries where another app
component produced the fence. The adapter does not add close-on-exec
after the fact, wait, or infer which buffer a synchronization file protects.

The API 35 fixture imports a terminal app EGL fence and rejects a local
ordinary descriptor, verifying descriptor identity on both paths.
Sources: [Linux sync-file UAPI and driver](https://github.com/torvalds/linux/blob/v6.6/drivers/dma-buf/sync_file.c)
and [Bionic fcntl](https://android.googlesource.com/platform/bionic/+/3623d80675e5321b92c2d88a7b7ec6bd998d81d5/libc/include/fcntl.h).

### Hide or show the app's existing child layer without re-uploading it

`AppSurfaceLayer::request_visibility` submits a property-only transaction
on the same owner thread. It does not create a buffer, transfer a fence,
or consume a previous release receipt. It rejects showing an empty
layer and refuses changes while a buffer transaction is pending. A
subsequent buffer submission shows the layer as before. Success is not
evidence that a particular frame became visible on a real display.
The API 35 fixture hides and shows its own completed child and later
verifies that the original allocation still follows the normal release
and reuse route.

See Android's [SurfaceControl NDK transaction contracts](https://developer.android.com/ndk/reference/group/native-activity)
and the [Android SurfaceComposerClient layer visibility implementation](https://github.com/LineageOS/android_frameworks_native/blob/lineage-22.1/libs/gui/SurfaceComposerClient.cpp).

When a Looper owns the descriptor, `NativeSyncFence::status_of` can check
its `BorrowedFd` without cloning, waiting, or claiming ownership. This
uses the same [Linux sync-file status path](https://github.com/torvalds/linux/blob/v6.6/drivers/dma-buf/sync_file.c)
as the owned wrapper. The API 35 fixture moves the original EGL merge
result into its private Looper, checks that exact fd in place, then
recovers the same numeric descriptor on deregistration. Readiness is
still not a guarantee of successful terminal status.
